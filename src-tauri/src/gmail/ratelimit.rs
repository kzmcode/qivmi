//! Token bucket limiting Gmail quota units per minute.
use std::time::Duration;

use tokio::sync::Mutex;
use tokio::time::Instant;

/// Default self-imposed limit (Gmail per-user limit is 6,000 units/min at the time of writing).
pub const UNITS_PER_MINUTE: u32 = 5_000;

struct Bucket {
    /// May go negative: callers that reserved future capacity.
    tokens: f64,
    last: Instant,
}

pub struct RateLimiter {
    capacity: f64,
    per_sec: f64,
    bucket: Mutex<Bucket>,
}

impl RateLimiter {
    pub fn new(units_per_minute: u32) -> Self {
        let cap = units_per_minute.max(1) as f64;
        RateLimiter { capacity: cap, per_sec: cap / 60.0, bucket: Mutex::new(Bucket { tokens: cap, last: Instant::now() }) }
    }

    /// Wait until `units` quota units are available, then consume them.
    pub async fn acquire(&self, units: u32) {
        // Requests larger than capacity are clamped so they can still proceed.
        let need = (units as f64).min(self.capacity);
        let wait = {
            let mut b = self.bucket.lock().await;
            let now = Instant::now();
            let elapsed = now.duration_since(b.last).as_secs_f64();
            b.tokens = (b.tokens + elapsed * self.per_sec).min(self.capacity);
            b.last = now;
            // Reserve immediately (tokens may go negative); the caller sleeps out the deficit.
            b.tokens -= need;
            if b.tokens >= 0.0 {
                Duration::ZERO
            } else {
                Duration::from_secs_f64(-b.tokens / self.per_sec)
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
        let rl = RateLimiter::new(600); // 10 units/sec
        let t0 = Instant::now();
        rl.acquire(600).await;
        assert!(t0.elapsed() < Duration::from_millis(10));
        rl.acquire(50).await; // needs 5 s
        let e = t0.elapsed();
        assert!(e >= Duration::from_millis(4990) && e < Duration::from_millis(5100), "{e:?}");
    }

    #[tokio::test(start_paused = true)]
    async fn refills_over_time() {
        let rl = RateLimiter::new(60); // 1/sec
        rl.acquire(60).await;
        tokio::time::sleep(Duration::from_secs(30)).await;
        let t0 = Instant::now();
        rl.acquire(30).await;
        assert!(t0.elapsed() < Duration::from_millis(10));
    }
}
