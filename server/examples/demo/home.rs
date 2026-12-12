//! Home view data (WP-B, mock mode only; `DEMO_HOME=off` skips it): a year of received mail in
//! Done threads 9_800_000+ (weekday rhythm, office hours, busy weeks, holidays, daily noise) so the heat map, the
//! report and the arrival chart are full; `action_hours` for the last 28 days (Done / deleted /
//! spam) and `rule_runs` for the last 14 days (the WP-A log, seeded here). Fake `*.example`
//! senders; `notifications@github.com` stays real for the brand avatar.

use email_server::db::threads::{NewMessage, upsert_message};
use email_server::db::{Container, Db, now_unix};
use rusqlite::params;

const SENDERS: [(&str, &str, &str, u32); 14] = [
    (
        "GitHub",
        "notifications@github.com",
        "Build passed on main",
        30,
    ),
    (
        "Ledgerly Billing",
        "billing@ledgerly.example",
        "Your receipt",
        9,
    ),
    (
        "Harbor Weekly",
        "digest@harbor.example",
        "Harbor weekly digest",
        8,
    ),
    (
        "Maya Example",
        "maya@studio.example",
        "Re: Sketches for the spring launch",
        7,
    ),
    (
        "Parcel Post",
        "track@parcel.example",
        "Your parcel is on its way",
        6,
    ),
    (
        "Northbank",
        "alerts@northbank.example",
        "Card payment notice",
        6,
    ),
    (
        "Tomás Example",
        "tomas@client.example",
        "Re: Contract timeline",
        5,
    ),
    (
        "Linden Calendar",
        "calendar@linden.example",
        "Accepted: Planning sync",
        5,
    ),
    (
        "Fieldnotes",
        "hello@fieldnotes.example",
        "Fieldnotes: three short reads",
        4,
    ),
    ("Ana Example", "ana@team.example", "Notes from Thursday", 4),
    (
        "Grove Status",
        "status@grove.example",
        "Scheduled maintenance",
        3,
    ),
    (
        "Oskar Example",
        "oskar@family.example",
        "Photos from the weekend",
        2,
    ),
    (
        "Kite Travel",
        "trips@kite.example",
        "Your booking is confirmed",
        2,
    ),
    (
        "Civic Utilities",
        "noreply@civic.example",
        "Your monthly statement",
        1,
    ),
];

const RULES: [(i64, &str, &str, usize); 6] = [
    (
        9101,
        "GitHub CI to Feed",
        r#"[{"type":"move","container":"feed"},"mark_read"]"#,
        0,
    ),
    (
        9102,
        "Receipts",
        r#"[{"type":"add_label","label":"Receipts"},"done"]"#,
        1,
    ),
    (
        9103,
        "Newsletters to Feed",
        r#"[{"type":"move","container":"feed"}]"#,
        2,
    ),
    (
        9104,
        "Parcels",
        r#"[{"type":"add_label","label":"Shipping"}]"#,
        4,
    ),
    (
        9105,
        "Bank alerts",
        r#"[{"type":"add_label","label":"Finance"},"done"]"#,
        5,
    ),
    (9106, "Calendar replies", r#"["done","mark_read"]"#, 7),
];

/// Small deterministic generator (no rand dependency in the example).
struct Lcg(u64);
impl Lcg {
    fn next(&mut self) -> u32 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) as u32
    }
    fn below(&mut self, n: u32) -> u32 {
        self.next() % n.max(1)
    }
}

/// Mail on a day `ago` days back with weekday `wd` (0 = Monday): Monday peak, quiet weekends,
/// a mild monthly swing, two holidays, a few launch weeks and day-to-day noise (some days empty).
fn day_volume(r: &mut Lcg, ago: i64, wd: i64) -> u32 {
    const WD: [f64; 7] = [1.2, 1.05, 1.0, 0.95, 0.8, 0.25, 0.18];
    let season = 1.0 + 0.12 * ((ago as f64) / 15.0).sin();
    let busy = if (40..45).contains(&ago) || (150..153).contains(&ago) || (300..304).contains(&ago)
    {
        1.8
    } else {
        1.0
    };
    // Summer holiday (two weeks) and a long weekend.
    let quiet = if (180..194).contains(&ago) {
        0.12
    } else if (95..99).contains(&ago) {
        0.3
    } else {
        1.0
    };
    let noise = 0.55 + f64::from(r.below(100)) / 100.0; // 0.55 .. 1.54
    let v = 15.0 * WD[wd as usize] * season * busy * quiet * noise;
    // About one weekend day in four without any mail.
    if wd >= 5 && r.below(4) == 0 {
        return 0;
    }
    v.round().max(0.0) as u32
}

/// Hour of day weighted to office hours.
fn hour(r: &mut Lcg) -> i64 {
    const W: [u32; 24] = [
        1, 1, 1, 1, 1, 2, 4, 8, 14, 18, 17, 14, 9, 11, 15, 16, 14, 11, 8, 6, 5, 4, 3, 2,
    ];
    let total: u32 = W.iter().sum();
    let mut k = r.below(total);
    for (h, w) in W.iter().enumerate() {
        if k < *w {
            return h as i64;
        }
        k -= w;
    }
    12
}

fn pick(r: &mut Lcg) -> usize {
    let total: u32 = SENDERS.iter().map(|s| s.3).sum();
    let mut k = r.below(total);
    for (i, s) in SENDERS.iter().enumerate() {
        if k < s.3 {
            return i;
        }
        k -= s.3;
    }
    0
}

pub fn seed(db: &Db) -> anyhow::Result<()> {
    if std::env::var("DEMO_HOME").is_ok_and(|v| v == "off" || v == "0") {
        return Ok(());
    }
    db.with_conn(|c| {
        let now = now_unix();
        let today = now.div_euclid(86_400);
        let mut r = Lcg(0x5eed_4011);
        c.execute_batch("BEGIN")?;
        let tx = c;
        let mut id: i64 = 9_810_000;
        // Newest message per (sender, month) thread, to keep the Done list short.
        let mut runs: Vec<(i64, usize, i64)> = Vec::new(); // (at, sender, thread)
        for ago in (0..371).rev() {
            let day = today - ago;
            let wd = (day + 3).rem_euclid(7);
            let n = if ago == 0 { day_volume(&mut r, ago, wd) * (now.rem_euclid(86_400) as u32) / 86_400 } else { day_volume(&mut r, ago, wd) };
            for _ in 0..n {
                let s = pick(&mut r);
                let at = day * 86_400 + hour(&mut r) * 3600 + i64::from(r.below(3600));
                if at > now {
                    continue;
                }
                let thread = 9_800_000 + (ago / 30) * 100 + s as i64;
                let (name, addr, subject, _) = SENDERS[s];
                id += 1;
                let m = NewMessage {
                    gm_msgid: id,
                    gm_thrid: thread,
                    imap_uid: id as u32,
                    message_id_header: format!("<home{id}@demo.example>"),
                    from_addr: addr.into(),
                    from_name: name.into(),
                    to_addrs: vec!["me@example.com".into()],
                    subject: subject.into(),
                    body_text: "History mail for the Home view demo.".into(),
                    received_at: at,
                    is_read: true,
                    ..Default::default()
                };
                upsert_message(tx, &m, Container::Done)?;
                if ago < 14 {
                    runs.push((at, s, thread));
                }
            }
        }
        // Rule log (WP-A writes it in production): each rule fires on its sender's mail.
        for (at, s, thread) in &runs {
            for (rid, name, actions, sender) in RULES {
                if sender == *s {
                    let (_, addr, subject, _) = SENDERS[*s];
                    tx.execute(
                        "INSERT INTO rule_runs (at, rule_id, rule_name, source, gm_thrid, from_addr, subject, actions)
                         VALUES (?1, ?2, ?3, 'ingest', ?4, ?5, ?6, ?7)",
                        params![at + 1, rid, name, thread, addr, subject, actions],
                    )?;
                }
            }
        }
        // Two "apply to existing mail" runs yesterday.
        for k in 0..2 {
            tx.execute(
                "INSERT INTO rule_runs (at, rule_id, rule_name, source, gm_thrid, from_addr, subject, actions)
                 VALUES (?1, 9102, 'Receipts', 'apply', ?2, 'billing@ledgerly.example', 'Your receipt', ?3)",
                params![now - 86_400 - k * 900, 9_800_001 + k * 100, RULES[1].2],
            )?;
        }
        // What I did: per hour over 28 days, mostly in the morning and after lunch.
        let h0 = now.div_euclid(3600);
        for h in h0 - 28 * 24..=h0 {
            let hod = h.rem_euclid(24);
            if !(7..=21).contains(&hod) {
                continue;
            }
            let w = if (8..=10).contains(&hod) || (13..=15).contains(&hod) { 5 } else { 2 };
            for (kind, scale) in [("archived", 2u32), ("deleted", 1), ("spam", 0)] {
                let n = if scale == 0 { u32::from(r.below(40) == 0) } else { r.below(w * scale) };
                if n > 0 {
                    tx.execute(
                        "INSERT INTO action_hours (hour, kind, n) VALUES (?1, ?2, ?3)
                         ON CONFLICT(hour, kind) DO UPDATE SET n = n + excluded.n",
                        params![h, kind, n],
                    )?;
                }
            }
        }
        tx.execute_batch("COMMIT")?;
        Ok(())
    })?;
    Ok(())
}
