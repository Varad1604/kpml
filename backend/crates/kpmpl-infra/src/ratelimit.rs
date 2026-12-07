//! Login throttling keyed by client IP and username.

use governor::{DefaultKeyedRateLimiter, Quota, RateLimiter};
use std::num::NonZeroU32;
use std::sync::Arc;

#[derive(Clone)]
pub struct LoginLimiter {
    per_ip: Arc<DefaultKeyedRateLimiter<String>>,
    per_user: Arc<DefaultKeyedRateLimiter<String>>,
}

impl Default for LoginLimiter {
    /// Allow a shared plant connection to serve multiple users while limiting each username.
    fn default() -> Self {
        Self::new(NonZeroU32::MIN.saturating_add(29), NonZeroU32::MIN.saturating_add(4))
    }
}

impl LoginLimiter {
    pub fn new(ip_per_min: NonZeroU32, user_per_min: NonZeroU32) -> Self {
        Self {
            per_ip: Arc::new(RateLimiter::keyed(Quota::per_minute(ip_per_min))),
            per_user: Arc::new(RateLimiter::keyed(Quota::per_minute(user_per_min))),
        }
    }

    /// True when the attempt may proceed.
    pub fn check(&self, ip: &str, username: &str) -> bool {
        self.per_user.check_key(&username.trim().to_lowercase()).is_ok()
            && self.per_ip.check_key(&ip.to_string()).is_ok()
    }

    /// Drop idle keys; called from a periodic background task.
    pub fn retain_recent(&self) {
        self.per_ip.retain_recent();
        self.per_user.retain_recent();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_after_quota() {
        let l = LoginLimiter::new(NonZeroU32::MIN.saturating_add(2), NonZeroU32::MIN.saturating_add(99));
        assert!(l.check("1.2.3.4", "a"));
        assert!(l.check("1.2.3.4", "b"));
        assert!(l.check("1.2.3.4", "c"));
        assert!(!l.check("1.2.3.4", "d"));
        assert!(l.check("5.6.7.8", "d"));
    }
}
