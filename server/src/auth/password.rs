//! Password (round 3, A5, D11): argon2id m=19 MiB, t=2, p=1, PHC string in
//! `auth_kv.password_hash`. Hashing runs on the blocking pool behind a global semaphore of
//! one, so at most one argon2 buffer (19 MiB) exists at a time on the 256 MB VM.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock};

use argon2::{Algorithm, Argon2, Params, PasswordHash, PasswordHasher, PasswordVerifier, Version};
use ring::rand::{SecureRandom, SystemRandom};
use tokio::sync::Semaphore;

/// Shortest accepted password, in characters (not bytes).
pub const MIN_CHARS: usize = 14;
/// Longest accepted password, in characters.
pub const MAX_CHARS: usize = 256;
/// argon2 memory cost in KiB.
pub const M_COST: u32 = 19_456;
pub const T_COST: u32 = 2;
pub const P_COST: u32 = 1;

/// One argon2 job at a time, process-wide.
static GATE: LazyLock<Arc<Semaphore>> = LazyLock::new(|| Arc::new(Semaphore::new(1)));

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Policy {
    Short,
    Long,
}

impl Policy {
    /// Flash code for `?err=`.
    pub fn code(self) -> &'static str {
        match self {
            Policy::Short => "short",
            Policy::Long => "long",
        }
    }
}

/// Length rule: [`MIN_CHARS`]..=[`MAX_CHARS`] characters.
pub fn check_policy(pw: &str) -> Result<(), Policy> {
    let n = pw.chars().count();
    if n < MIN_CHARS {
        Err(Policy::Short)
    } else if n > MAX_CHARS {
        Err(Policy::Long)
    } else {
        Ok(())
    }
}

fn argon() -> Argon2<'static> {
    // Constant, valid parameters: `Params::new` cannot fail for them.
    let params = Params::new(M_COST, T_COST, P_COST, None).expect("argon2 params");
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
}

/// Jobs running right now, and the most ever seen at once (tests assert it stays 1).
static IN_FLIGHT: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

/// Most argon2 jobs ever seen running at once in this process.
pub fn peak_in_flight() -> usize {
    PEAK.load(Ordering::SeqCst)
}

/// Run `f` on the blocking pool while holding the global argon2 permit. The permit moves
/// into the blocking job, so a caller dropped mid-hash does not free it early.
pub async fn run_gated<F, R>(f: F) -> Option<R>
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    let permit = Arc::clone(&GATE).acquire_owned().await.ok()?;
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        let n = IN_FLIGHT.fetch_add(1, Ordering::SeqCst) + 1;
        PEAK.fetch_max(n, Ordering::SeqCst);
        let r = f();
        IN_FLIGHT.fetch_sub(1, Ordering::SeqCst);
        r
    })
    .await
    .ok()
}

/// PHC string of `pw` with a fresh 16-byte salt. `None` when the policy refuses the
/// password or hashing fails.
pub async fn hash(pw: String) -> Option<String> {
    check_policy(&pw).ok()?;
    run_gated(move || {
        let mut salt = [0u8; 16];
        SystemRandom::new().fill(&mut salt).ok()?;
        argon()
            .hash_password_with_salt(pw.as_bytes(), &salt)
            .ok()
            .map(|h| h.to_string())
    })
    .await
    .flatten()
}

/// Whether `pw` matches the stored PHC string. Over-long input is refused before hashing.
pub async fn verify(pw: String, phc: String) -> bool {
    if pw.chars().count() > MAX_CHARS {
        return false;
    }
    run_gated(move || {
        PasswordHash::new(&phc)
            .ok()
            .is_some_and(|h| argon().verify_password(pw.as_bytes(), &h).is_ok())
    })
    .await
    .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn policy_counts_chars() {
        assert_eq!(check_policy("short"), Err(Policy::Short));
        assert_eq!(check_policy(&"a".repeat(13)), Err(Policy::Short));
        assert_eq!(check_policy(&"a".repeat(14)), Ok(()));
        // 14 two-byte chars = 28 bytes, still 14 chars.
        assert_eq!(check_policy(&"ä".repeat(13)), Err(Policy::Short));
        assert_eq!(check_policy(&"a".repeat(256)), Ok(()));
        assert_eq!(check_policy(&"a".repeat(257)), Err(Policy::Long));
    }

    #[tokio::test]
    async fn round_trip_and_wrong_password() {
        let h = hash("correct horse battery".into()).await.unwrap();
        assert!(h.starts_with("$argon2id$v=19$m=19456,t=2,p=1$"), "{h}");
        assert!(verify("correct horse battery".into(), h.clone()).await);
        assert!(!verify("correct horse batterY".into(), h.clone()).await);
        assert!(!verify("x".repeat(300), h).await);
        assert!(!verify("anything at all".into(), "not a phc".into()).await);
    }

    #[tokio::test]
    async fn short_password_refused() {
        assert_eq!(hash("too short".into()).await, None);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn gate_serialises_jobs() {
        let active = Arc::new(AtomicUsize::new(0));
        let peak = Arc::new(AtomicUsize::new(0));
        let job = |a: Arc<AtomicUsize>, p: Arc<AtomicUsize>| {
            run_gated(move || {
                let now = a.fetch_add(1, Ordering::SeqCst) + 1;
                p.fetch_max(now, Ordering::SeqCst);
                std::thread::sleep(std::time::Duration::from_millis(50));
                a.fetch_sub(1, Ordering::SeqCst);
            })
        };
        let (x, y, z) = tokio::join!(
            tokio::spawn(job(active.clone(), peak.clone())),
            tokio::spawn(job(active.clone(), peak.clone())),
            tokio::spawn(job(active.clone(), peak.clone())),
        );
        assert!(x.unwrap().is_some() && y.unwrap().is_some() && z.unwrap().is_some());
        assert_eq!(peak.load(Ordering::SeqCst), 1);
    }

    /// A caller dropped mid-hash (client gone) must not free the permit while the
    /// blocking job still runs.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn dropped_caller_keeps_the_permit_until_the_job_ends() {
        let active = Arc::new(AtomicUsize::new(0));
        let peak = Arc::new(AtomicUsize::new(0));
        let started = Arc::new(tokio::sync::Notify::new());
        let job =
            |a: Arc<AtomicUsize>, p: Arc<AtomicUsize>, s: Option<Arc<tokio::sync::Notify>>| {
                run_gated(move || {
                    let now = a.fetch_add(1, Ordering::SeqCst) + 1;
                    p.fetch_max(now, Ordering::SeqCst);
                    if let Some(s) = s {
                        s.notify_one();
                    }
                    std::thread::sleep(std::time::Duration::from_millis(200));
                    a.fetch_sub(1, Ordering::SeqCst);
                })
            };
        let first = tokio::spawn(job(active.clone(), peak.clone(), Some(started.clone())));
        started.notified().await;
        first.abort();
        let _ = first.await;
        assert!(job(active.clone(), peak.clone(), None).await.is_some());
        assert_eq!(peak.load(Ordering::SeqCst), 1);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn concurrent_verifies_do_not_overlap() {
        let h = hash("correct horse battery".into()).await.unwrap();
        let (a, b, c) = tokio::join!(
            tokio::spawn(verify("correct horse battery".into(), h.clone())),
            tokio::spawn(verify("wrong horse battery!".into(), h.clone())),
            tokio::spawn(verify("correct horse battery".into(), h)),
        );
        assert!(a.unwrap() && !b.unwrap() && c.unwrap());
        assert_eq!(peak_in_flight(), 1);
    }
}
