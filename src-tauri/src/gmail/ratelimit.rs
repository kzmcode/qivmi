//! Token bucket limiting Gmail quota units per minute.
use std::time::Duration;

use tokio::sync::Mutex;
use tokio::time::Instant;

/// Default self-imposed limit (Gmail per-user limit is 6,000 units/min at the time of writing).
/// This is the ceiling; the effective rate drops when Google still reports the quota as exceeded.
pub const UNITS_PER_MINUTE: u32 = 5_000;

/// Burst size in seconds of refill. Google counts quota over sliding windows, so a bucket that
/// starts full at a minute's worth would allow ~2x the limit in the first minute.
const BURST_SECS: f64 = 3.0;
/// Lowest effective rate as a fraction of the ceiling.
const MIN_FRACTION: f64 = 0.2;
/// After this long without a quota error, the rate steps back up by `RECOVER_FACTOR`.
const RECOVER_AFTER: Duration = Duration::from_secs(120);
const RECOVER_FACTOR: f64 = 1.25;

struct Bucket {
    /// May go negative: callers that reserved future capacity.
    tokens: f64,
    last: Instant,
    /// Current refill rate (units/sec), between `min_per_sec` and `max_per_sec`.
    per_sec: f64,
    /// Last quota error or rate increase.
    calm_since: Instant,
}

pub struct RateLimiter {
    capacity: f64,
    max_per_sec: f64,
    min_per_sec: f64,
    bucket: Mutex<Bucket>,
}

impl RateLimiter {
    pub fn new(units_per_minute: u32) -> Self {
        let per_sec = units_per_minute.max(1) as f64 / 60.0;
        let cap = (per_sec * BURST_SECS).max(1.0);
        let now = Instant::now();
        RateLimiter {
            capacity: cap,
            max_per_sec: per_sec,
            min_per_sec: per_sec * MIN_FRACTION,
            bucket: Mutex::new(Bucket { tokens: cap, last: now, per_sec, calm_since: now }),
        }
    }

    /// Stop all callers for at least `d` (after Google reported the quota as exceeded) and halve
    /// the rate, since our own count evidently runs ahead of Google's.
    pub async fn pause(&self, d: Duration) {
        let mut b = self.bucket.lock().await;
        let now = Instant::now();
        // Several in-flight requests can fail together; count them as one error.
        if now >= b.calm_since {
            b.per_sec = (b.per_sec / 2.0).max(self.min_per_sec);
            log::info!("gmail rate limit lowered to {:.0} units/min", b.per_sec * 60.0);
        }
        b.calm_since = now + d;
        let floor = -d.as_secs_f64() * b.per_sec;
        if b.tokens > floor {
            b.tokens = floor;
        }
        b.last = now;
    }

    /// Current effective rate in units per minute.
    #[cfg(test)]
    async fn units_per_minute(&self) -> f64 {
        self.bucket.lock().await.per_sec * 60.0
    }

    /// Wait until `units` quota units are available, then consume them.
    pub async fn acquire(&self, units: u32) {
        // Requests larger than capacity are clamped so they can still proceed.
        let need = (units as f64).min(self.capacity);
        let wait = {
            let mut b = self.bucket.lock().await;
            let now = Instant::now();
            if b.per_sec < self.max_per_sec && now >= b.calm_since + RECOVER_AFTER {
                b.per_sec = (b.per_sec * RECOVER_FACTOR).min(self.max_per_sec);
                b.calm_since = now;
            }
            let elapsed = now.saturating_duration_since(b.last).as_secs_f64();
            b.tokens = (b.tokens + elapsed * b.per_sec).min(self.capacity);
            b.last = now;
            // Reserve immediately (tokens may go negative); the caller sleeps out the deficit.
            b.tokens -= need;
            if b.tokens >= 0.0 {
                Duration::ZERO
            } else {
                Duration::from_secs_f64(-b.tokens / b.per_sec)
            }
        };
        if !wait.is_zero() {
            tokio::time::sleep(wait).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn burst_then_waits() {
        let rl = RateLimiter::new(600); // 10 units/sec, burst 30
        let t0 = Instant::now();
        rl.acquire(30).await;
        assert!(t0.elapsed() < Duration::from_millis(10));
        rl.acquire(20).await; // needs 2 s
        let e = t0.elapsed();
        assert!(e >= Duration::from_millis(1990) && e < Duration::from_millis(2100), "{e:?}");
    }

    #[tokio::test(start_paused = true)]
    async fn refills_over_time() {
        let rl = RateLimiter::new(600);
        rl.acquire(30).await;
        tokio::time::sleep(Duration::from_secs(30)).await;
        let t0 = Instant::now();
        rl.acquire(30).await; // refill is capped at the burst size
        assert!(t0.elapsed() < Duration::from_millis(10));
    }

    #[tokio::test(start_paused = true)]
    async fn first_minute_stays_under_limit() {
        let rl = RateLimiter::new(UNITS_PER_MINUTE);
        let t0 = Instant::now();
        let mut used = 0;
        while t0.elapsed() < Duration::from_secs(60) {
            rl.acquire(250).await;
            used += 250;
        }
        // The last acquire may complete right at the 60 s mark.
        assert!(used <= UNITS_PER_MINUTE + 500, "{used}");
    }

    #[tokio::test(start_paused = true)]
    async fn pause_blocks_callers() {
        let rl = RateLimiter::new(600);
        rl.pause(Duration::from_secs(60)).await;
        let t0 = Instant::now();
        rl.acquire(10).await;
        assert!(t0.elapsed() >= Duration::from_secs(60));
    }

    #[tokio::test(start_paused = true)]
    async fn quota_errors_lower_rate_then_recover() {
        let rl = RateLimiter::new(6000);
        rl.pause(Duration::from_secs(60)).await;
        rl.pause(Duration::from_secs(60)).await; // same burst of failures: counted once
        assert_eq!(rl.units_per_minute().await.round(), 3000.0);
        tokio::time::sleep(Duration::from_secs(61)).await;
        rl.pause(Duration::from_secs(60)).await;
        assert_eq!(rl.units_per_minute().await.round(), 1500.0);
        for _ in 0..5 {
            rl.pause(Duration::from_secs(0)).await;
        }
        assert_eq!(rl.units_per_minute().await.round(), 1200.0); // floor
        tokio::time::sleep(Duration::from_secs(121)).await;
        rl.acquire(1).await;
        assert_eq!(rl.units_per_minute().await.round(), 1500.0);
    }
}
