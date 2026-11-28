use std::collections::HashMap;
use std::hash::Hash;
use std::net::IpAddr;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

pub const WINDOW: Duration = Duration::from_secs(60);

struct Window {
    started: Instant,
    count: u32,
}

struct Entries<K> {
    windows: HashMap<K, Window>,
    last_prune: Instant,
}

pub struct RateLimiter<K = IpAddr> {
    limit: u32,
    window: Duration,
    entries: Mutex<Entries<K>>,
    normalize: fn(K) -> K,
}

impl RateLimiter<IpAddr> {
    pub fn new(limit: u32, window: Duration) -> Self {
        Self::with_key(limit, window, |ip| ip.to_canonical())
    }

    pub fn for_accounts(&self) -> RateLimiter<String> {
        RateLimiter::with_key(self.limit, self.window, std::convert::identity)
    }
}

impl<K: Eq + Hash> RateLimiter<K> {
    fn with_key(limit: u32, window: Duration, normalize: fn(K) -> K) -> Self {
        Self {
            normalize,
            limit,
            window,
            entries: Mutex::new(Entries {
                windows: HashMap::new(),
                last_prune: Instant::now(),
            }),
        }
    }

    pub fn check(&self, key: K) -> Result<(), u64> {
        self.check_at(key, Instant::now())
    }

    pub fn check_at(&self, key: K, now: Instant) -> Result<(), u64> {
        let key = (self.normalize)(key);
        let mut entries = self.entries.lock().unwrap_or_else(PoisonError::into_inner);

        if now.saturating_duration_since(entries.last_prune) >= self.window {
            let window = self.window;
            entries
                .windows
                .retain(|_, entry| now.saturating_duration_since(entry.started) < window);
            entries.last_prune = now;
        }

        let entry = entries.windows.entry(key).or_insert(Window {
            started: now,
            count: 0,
        });
        if now.saturating_duration_since(entry.started) >= self.window {
            entry.started = now;
            entry.count = 0;
        }
        if entry.count >= self.limit {
            let remaining = self
                .window
                .saturating_sub(now.saturating_duration_since(entry.started));
            let seconds = remaining.as_secs() + u64::from(remaining.subsec_nanos() > 0);
            return Err(seconds.max(1));
        }
        entry.count += 1;
        Ok(())
    }

    pub fn tracked(&self) -> usize {
        self.entries
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .windows
            .len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(text: &str) -> IpAddr {
        text.parse().unwrap()
    }

    #[test]
    fn allows_up_to_limit_then_blocks() {
        let limiter = RateLimiter::new(3, WINDOW);
        let now = Instant::now();
        for _ in 0..3 {
            assert!(limiter.check_at(ip("10.0.0.1"), now).is_ok());
        }
        assert!(limiter.check_at(ip("10.0.0.1"), now).is_err());
    }

    #[test]
    fn clients_are_counted_separately() {
        let limiter = RateLimiter::new(1, WINDOW);
        let now = Instant::now();
        assert!(limiter.check_at(ip("10.0.0.1"), now).is_ok());
        assert!(limiter.check_at(ip("10.0.0.2"), now).is_ok());
        assert!(limiter.check_at(ip("10.0.0.1"), now).is_err());
    }

    #[test]
    fn window_resets_after_it_elapses() {
        let limiter = RateLimiter::new(1, WINDOW);
        let start = Instant::now();
        assert!(limiter.check_at(ip("10.0.0.1"), start).is_ok());
        assert!(limiter.check_at(ip("10.0.0.1"), start).is_err());
        let later = start + WINDOW;
        assert!(limiter.check_at(ip("10.0.0.1"), later).is_ok());
    }

    #[test]
    fn retry_after_counts_down() {
        let limiter = RateLimiter::new(1, WINDOW);
        let start = Instant::now();
        limiter.check_at(ip("10.0.0.1"), start).unwrap();
        let first = limiter.check_at(ip("10.0.0.1"), start).unwrap_err();
        assert_eq!(first, 60);
        let later = start + Duration::from_secs(45);
        let second = limiter.check_at(ip("10.0.0.1"), later).unwrap_err();
        assert_eq!(second, 15);
    }

    #[test]
    fn stale_entries_are_pruned() {
        let limiter = RateLimiter::new(5, WINDOW);
        let start = Instant::now();
        for last in 1..=20 {
            limiter
                .check_at(ip(&format!("10.0.0.{last}")), start)
                .unwrap();
        }
        assert_eq!(limiter.tracked(), 20);
        let later = start + WINDOW + Duration::from_secs(1);
        limiter.check_at(ip("10.9.9.9"), later).unwrap();
        assert_eq!(limiter.tracked(), 1);
    }

    #[test]
    fn ipv6_addresses_are_counted_separately() {
        let limiter = RateLimiter::new(1, WINDOW);
        let now = Instant::now();
        assert!(limiter.check_at(ip("2001:db8:0:1::1"), now).is_ok());
        assert!(limiter.check_at(ip("2001:db8:0:1::ffff"), now).is_ok());
        assert!(limiter.check_at(ip("2001:db8:0:1::1"), now).is_err());
    }

    #[test]
    fn mapped_ipv4_matches_plain_ipv4() {
        let limiter = RateLimiter::new(1, WINDOW);
        let now = Instant::now();
        assert!(limiter.check_at(ip("10.0.0.1"), now).is_ok());
        assert!(limiter.check_at(ip("::ffff:10.0.0.1"), now).is_err());
    }
}
