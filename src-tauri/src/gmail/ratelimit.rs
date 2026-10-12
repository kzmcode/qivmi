//! Token bucket limiting Gmail quota units per minute.

/// Default self-imposed limit (Gmail per-user limit is 6,000 units/min at the time of writing).
pub const UNITS_PER_MINUTE: u32 = 5_000;

pub struct RateLimiter {
    // implementation detail
}

impl RateLimiter {
    pub fn new(units_per_minute: u32) -> Self {
        let _ = units_per_minute;
        todo!()
    }

    /// Wait until `units` quota units are available, then consume them.
    pub async fn acquire(&self, units: u32) {
        let _ = units;
        todo!()
    }
}
