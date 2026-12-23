//! Limits per grant (plan D11): token buckets in memory, a calendar-day (UTC) cap where the
//! plan has one, and the strike counter that suspends a grant. Pure: the clock is passed in
//! (unix seconds). The database day counters (`agent_day`) are WP-C's; these reset at restart.

use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;

/// What a call costs. Callers take [`Class::Any`] for every call plus its own class.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Class {
    Any,
    Search,
    Body,
    Draft,
    Organize,
    SendRequest,
}

impl Class {
    /// (limit, window seconds, day cap).
    pub fn limit(self) -> (u32, i64, Option<u32>) {
        match self {
            Class::Any => (60, 60, None),
            Class::Search => (30, 60, None),
            Class::Body => (100, 3600, Some(500)),
            Class::Draft => (20, 3600, None),
            Class::Organize => (120, 3600, None),
            Class::SendRequest => (10, 3600, Some(30)),
        }
    }
}

/// Pending send requests per grant (checked by WP-C against the database).
pub const SEND_PENDING_MAX: u32 = 10;
/// Refused calls within [`STRIKE_WINDOW`] that suspend a grant.
pub const STRIKE_MAX: usize = 20;
pub const STRIKE_WINDOW: i64 = 600;

const DAY: i64 = 86_400;

struct Bucket {
    tokens: f64,
    at: i64,
    day: i64,
    used: u32,
}

#[derive(Default)]
pub struct Buckets {
    map: Mutex<HashMap<(String, Class), Bucket>>,
}

impl Buckets {
    pub fn new() -> Buckets {
        Buckets::default()
    }

    /// One unit of `class` for `grant`, or `Err(retry_after_seconds)` (>= 1) and nothing taken.
    pub fn take(&self, grant: &str, class: Class, now: i64) -> Result<(), u64> {
        let (cap, window, day_cap) = class.limit();
        let mut map = self.map.lock().unwrap_or_else(|e| e.into_inner());
        let b = map.entry((grant.to_string(), class)).or_insert(Bucket {
            tokens: f64::from(cap),
            at: now,
            day: now.div_euclid(DAY),
            used: 0,
        });
        let rate = f64::from(cap) / window as f64;
        if now > b.at {
            b.tokens = (b.tokens + (now - b.at) as f64 * rate).min(f64::from(cap));
            b.at = now;
        }
        let day = now.div_euclid(DAY);
        if day != b.day {
            b.day = day;
            b.used = 0;
        }
        if let Some(d) = day_cap
            && b.used >= d
        {
            return Err(((day + 1) * DAY - now).max(1) as u64);
        }
        if b.tokens < 1.0 {
            let wait = ((1.0 - b.tokens) / rate).ceil() as u64;
            return Err(wait.max(1));
        }
        b.tokens -= 1.0;
        b.used += 1;
        Ok(())
    }

    /// Drop all buckets of a grant (revoked).
    pub fn forget(&self, grant: &str) {
        let mut map = self.map.lock().unwrap_or_else(|e| e.into_inner());
        map.retain(|(g, _), _| g != grant);
    }
}

#[derive(Default)]
pub struct Strikes {
    map: Mutex<HashMap<String, VecDeque<i64>>>,
}

impl Strikes {
    pub fn new() -> Strikes {
        Strikes::default()
    }

    /// Record a refused call; `true` = the grant reached [`STRIKE_MAX`] in [`STRIKE_WINDOW`]
    /// and must be suspended.
    pub fn record(&self, grant: &str, now: i64) -> bool {
        let mut map = self.map.lock().unwrap_or_else(|e| e.into_inner());
        let q = map.entry(grant.to_string()).or_default();
        q.push_back(now);
        while q.front().is_some_and(|t| *t <= now - STRIKE_WINDOW) {
            q.pop_front();
        }
        q.len() >= STRIKE_MAX
    }

    /// Forget a grant's strikes (owner resumed it).
    pub fn clear(&self, grant: &str) {
        let mut map = self.map.lock().unwrap_or_else(|e| e.into_inner());
        map.remove(grant);
    }
}
