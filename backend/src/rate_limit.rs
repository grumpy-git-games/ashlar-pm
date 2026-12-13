use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

pub const DEFAULT_INTAKE_MAX_REQUESTS: usize = 30;
pub const DEFAULT_INTAKE_WINDOW_SECS: u64 = 60;

pub const DEFAULT_LOGIN_IP_MAX_REQUESTS: usize = 15;
pub const DEFAULT_LOGIN_EMAIL_MAX_REQUESTS: usize = 10;
pub const DEFAULT_REGISTER_IP_MAX_REQUESTS: usize = 10;
pub const DEFAULT_AUTH_SHORT_WINDOW_SECS: u64 = 300;

pub const DEFAULT_FORGOT_PASSWORD_IP_MAX_REQUESTS: usize = 5;
pub const DEFAULT_FORGOT_PASSWORD_EMAIL_MAX_REQUESTS: usize = 5;
pub const DEFAULT_RESET_PASSWORD_IP_MAX_REQUESTS: usize = 10;
pub const DEFAULT_AUTH_LONG_WINDOW_SECS: u64 = 900;

#[derive(Clone, Debug)]
pub struct IntakeRateLimiter {
    max_requests: usize,
    window: Duration,
    buckets: Arc<Mutex<HashMap<String, VecDeque<Instant>>>>,
}

impl Default for IntakeRateLimiter {
    fn default() -> Self {
        Self::new(
            DEFAULT_INTAKE_MAX_REQUESTS,
            Duration::from_secs(DEFAULT_INTAKE_WINDOW_SECS),
        )
    }
}

impl IntakeRateLimiter {
    pub fn new(max_requests: usize, window: Duration) -> Self {
        Self {
            max_requests,
            window,
            buckets: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    /// Checks and records one request against the sliding window for `key`.
    /// Returns `true` if allowed, `false` if rate limit is exceeded.
    pub fn check_and_record(&self, key: &str) -> bool {
        self.check_and_record_at(key, Instant::now())
    }

    fn check_and_record_at(&self, key: &str, now: Instant) -> bool {
        let mut guard = self.buckets.lock().unwrap_or_else(|e| e.into_inner());

        // Periodically prune stale buckets if the map grows large.
        if guard.len() > 2048 {
            let window = self.window;
            guard.retain(|_, q| {
                while let Some(&front) = q.front() {
                    if now.saturating_duration_since(front) >= window {
                        q.pop_front();
                    } else {
                        break;
                    }
                }
                !q.is_empty()
            });
        }

        let queue = guard.entry(key.to_string()).or_default();
        while let Some(&front) = queue.front() {
            if now.saturating_duration_since(front) >= self.window {
                queue.pop_front();
            } else {
                break;
            }
        }

        if queue.len() >= self.max_requests {
            return false;
        }

        queue.push_back(now);
        true
    }
}

#[derive(Clone, Debug)]
pub struct AuthRateLimiters {
    pub login_ip: IntakeRateLimiter,
    pub login_email: IntakeRateLimiter,
    pub register_ip: IntakeRateLimiter,
    pub forgot_password_ip: IntakeRateLimiter,
    pub forgot_password_email: IntakeRateLimiter,
    pub reset_password_ip: IntakeRateLimiter,
}

impl Default for AuthRateLimiters {
    fn default() -> Self {
        let short_window = Duration::from_secs(DEFAULT_AUTH_SHORT_WINDOW_SECS);
        let long_window = Duration::from_secs(DEFAULT_AUTH_LONG_WINDOW_SECS);
        Self {
            login_ip: IntakeRateLimiter::new(DEFAULT_LOGIN_IP_MAX_REQUESTS, short_window),
            login_email: IntakeRateLimiter::new(DEFAULT_LOGIN_EMAIL_MAX_REQUESTS, short_window),
            register_ip: IntakeRateLimiter::new(DEFAULT_REGISTER_IP_MAX_REQUESTS, short_window),
            forgot_password_ip: IntakeRateLimiter::new(
                DEFAULT_FORGOT_PASSWORD_IP_MAX_REQUESTS,
                long_window,
            ),
            forgot_password_email: IntakeRateLimiter::new(
                DEFAULT_FORGOT_PASSWORD_EMAIL_MAX_REQUESTS,
                long_window,
            ),
            reset_password_ip: IntakeRateLimiter::new(
                DEFAULT_RESET_PASSWORD_IP_MAX_REQUESTS,
                long_window,
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enforces_limit_and_recovers_after_window() {
        let limiter = IntakeRateLimiter::new(2, Duration::from_secs(10));
        let t0 = Instant::now();

        assert!(limiter.check_and_record_at("ip:1.2.3.4", t0));
        assert!(limiter.check_and_record_at("ip:1.2.3.4", t0 + Duration::from_secs(1)));
        assert!(!limiter.check_and_record_at("ip:1.2.3.4", t0 + Duration::from_secs(2)));
        // Different key is unaffected
        assert!(limiter.check_and_record_at("ip:5.6.7.8", t0 + Duration::from_secs(2)));
        // Once first timestamp expires, slot reopens
        assert!(limiter.check_and_record_at("ip:1.2.3.4", t0 + Duration::from_secs(10)));
    }
}
