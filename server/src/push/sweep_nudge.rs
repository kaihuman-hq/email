//! Daily Sweep nudge (zero plan F7): once per local day at / after the pref `sweep_at`, when the
//! Sweep has at least [`MIN_BATCHES`] batches, a Web Push note and an APNs alert whose tap opens
//! `#sweep` / `kmail://sweep`. The last day sent is kept in `app_kv` `sweep_nudge_day`.

use std::time::Duration;

use super::{apns, store};
use crate::db::now_unix;
use crate::web::AppState;

pub const MIN_BATCHES: usize = 3;
const KEY: &str = "sweep_nudge_day";
const EVERY: Duration = Duration::from_secs(60);

/// `"HH:MM"` as minutes after local midnight (`None` for "off" or garbage).
pub fn parse_at(s: &str) -> Option<i64> {
    let (h, m) = s.split_once(':')?;
    let (h, m) = (h.parse::<i64>().ok()?, m.parse::<i64>().ok()?);
    ((0..24).contains(&h) && (0..60).contains(&m)).then_some(h * 60 + m)
}

/// Local epoch day for `now` (UTC seconds) with `tzo` = `Date.getTimezoneOffset()` minutes.
pub fn local_day(now: i64, tzo: i64) -> i64 {
    (now - tzo * 60).div_euclid(86_400)
}

/// Is the nudge due: set, the local time has reached it and none was sent this local day?
pub fn due(now: i64, sweep_at: &str, tzo: i64, last_sent_day: Option<i64>) -> bool {
    let Some(at) = parse_at(sweep_at) else {
        return false;
    };
    let local = now - tzo * 60;
    let minute = local.rem_euclid(86_400) / 60;
    minute >= at && last_sent_day != Some(local.div_euclid(86_400))
}

/// Notification text for `batches` batches taking `est_seconds`.
pub fn text(batches: usize, est_seconds: i64) -> String {
    let min = ((est_seconds + 59) / 60).max(1);
    format!("Sweep: {batches} batches, about {min} min")
}

async fn check(state: &AppState, phones: Option<&apns::Apns>) {
    let now = now_unix();
    let me = crate::web::routes::my_addrs(state);
    let r = state
        .db
        .call(move |c| {
            let p = crate::db::prefs::load(c)?;
            let last = store::kv_get(c, KEY)?.and_then(|v| v.parse::<i64>().ok());
            if !due(now, &p.sweep_at, p.tzo, last) {
                return Ok(None);
            }
            let day = local_day(now, p.tzo);
            let sweep = crate::zero::sweep::batches(c, now, &me)?;
            if sweep.batches.len() < MIN_BATCHES {
                return Ok(None);
            }
            // Mark first: a push failure must not repeat the nudge every minute.
            store::kv_set(c, KEY, &day.to_string())?;
            let t = text(sweep.batches.len(), sweep.est_seconds);
            store::add_note(c, now, None, &t, "Tap to start.")?;
            Ok(Some(t))
        })
        .await;
    let t = match r {
        Ok(Some(t)) => t,
        Ok(None) => return,
        Err(e) => {
            tracing::warn!(error = %e, "sweep nudge check failed");
            return;
        }
    };
    let (_, errors) = super::push_all(state).await;
    for e in errors {
        tracing::warn!(error = %e, "sweep nudge: web push failed");
    }
    if let Some(a) = phones {
        for r in apns::push_alert(state, a, &t, "Tap to start.", "kmail://sweep", None).await {
            if let Some(e) = &r.error {
                tracing::warn!(error = %e, "sweep nudge: apns failed");
            }
        }
    }
}

/// Check every minute, forever (spawned by `run_dispatcher`).
pub async fn run(state: AppState, phones: Option<apns::Apns>) {
    loop {
        check(&state, phones.as_ref()).await;
        tokio::time::sleep(EVERY).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const D: i64 = 86_400;

    #[test]
    fn parses_times() {
        assert_eq!(parse_at("08:30"), Some(510));
        assert_eq!(parse_at("off"), None);
        assert_eq!(parse_at("24:00"), None);
    }

    #[test]
    fn due_once_per_local_day() {
        let day0 = 20_000 * D;
        // UTC, 08:00: before 09:00 not due, at 09:00 due, after a send same day not.
        assert!(!due(day0 + 8 * 3600, "09:00", 0, None));
        assert!(due(day0 + 9 * 3600, "09:00", 0, None));
        assert!(due(day0 + 23 * 3600, "09:00", 0, Some(20_000 - 1)));
        assert!(!due(day0 + 23 * 3600, "09:00", 0, Some(20_000)));
        assert!(!due(day0 + 23 * 3600, "off", 0, None));
    }

    #[test]
    fn local_time_uses_the_offset() {
        let day0 = 20_000 * D;
        // Berlin winter: tzo = -60, 09:00 local = 08:00 UTC.
        assert!(!due(day0 + 7 * 3600 + 59 * 60, "09:00", -60, None));
        assert!(due(day0 + 8 * 3600, "09:00", -60, None));
        // New York: tzo = 300, 09:00 local = 14:00 UTC.
        assert!(!due(day0 + 13 * 3600, "09:00", 300, None));
        assert!(due(day0 + 14 * 3600, "09:00", 300, None));
    }

    #[test]
    fn half_hour_zone_and_day_rollover() {
        let day0 = 20_000 * D;
        // India: tzo = -330. 06:30 UTC = 12:00 local.
        assert!(!due(day0 + 6 * 3600 + 29 * 60, "12:00", -330, None));
        assert!(due(day0 + 6 * 3600 + 30 * 60, "12:00", -330, None));
        // 20:00 UTC in India is already the next local day: a send "yesterday" no longer blocks.
        let now = day0 + 20 * 3600;
        assert_eq!(local_day(now, -330), 20_001);
        assert!(due(now, "01:00", -330, Some(20_000)));
        assert!(!due(now, "01:00", -330, Some(20_001)));
        // West of UTC: 01:00 UTC is still the previous local day.
        assert_eq!(local_day(day0 + 3600, 300), 19_999);
    }

    #[test]
    fn text_rounds_minutes_up() {
        assert_eq!(text(6, 90), "Sweep: 6 batches, about 2 min");
        assert_eq!(text(3, 10), "Sweep: 3 batches, about 1 min");
    }
}
