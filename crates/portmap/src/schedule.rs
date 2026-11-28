//! When to renew a lease and when to retry, as plain functions of time.

use std::time::Duration;

use crate::Lease;

/// Shortest wait between two requests to a router.
pub const MIN_DELAY: Duration = Duration::from_secs(1);
/// How often a permanent mapping is re-asserted, in case the router
/// restarted and forgot it.
pub const PERMANENT_RECHECK: Duration = Duration::from_secs(15 * 60);
/// Longest wait between retries of a failed renewal.
pub const MAX_RETRY: Duration = Duration::from_secs(60);
/// How often to ask again after a mapping was lost.
pub const REMAP_AFTER_LOSS: Duration = Duration::from_secs(30);

/// How long after the lease was granted to renew it: at half-life, as
/// RFC 6886 suggests, so one or two failed renewals still leave time.
pub fn renew_after(lease: Lease) -> Duration {
    match lease {
        Lease::Finite(lease) => (lease / 2).max(MIN_DELAY),
        Lease::Permanent => PERMANENT_RECHECK,
    }
}

/// How long to wait before retrying a renewal that failed `failures`
/// times, `age` after the lease was granted: 5 s, doubling up to a minute,
/// but never past half the time the lease has left.
pub fn retry_after(lease: Lease, age: Duration, failures: u32) -> Duration {
    let backoff = Duration::from_secs(5)
        .saturating_mul(1u32 << failures.saturating_sub(1).min(8))
        .min(MAX_RETRY);
    match lease {
        Lease::Finite(lease) => {
            let left = lease.saturating_sub(age);
            backoff.min(left / 2).max(MIN_DELAY)
        }
        Lease::Permanent => backoff,
    }
}

/// Whether a lease granted `age` ago has run out.
pub fn expired(lease: Lease, age: Duration) -> bool {
    match lease {
        Lease::Finite(lease) => age >= lease,
        Lease::Permanent => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOUR: Duration = Duration::from_secs(3600);

    #[test]
    fn renews_at_half_life() {
        assert_eq!(renew_after(Lease::Finite(HOUR)), Duration::from_secs(1800));
        assert_eq!(renew_after(Lease::Finite(Duration::from_secs(120))), Duration::from_secs(60));
        assert_eq!(renew_after(Lease::Finite(Duration::from_millis(500))), MIN_DELAY);
        assert_eq!(renew_after(Lease::Permanent), PERMANENT_RECHECK);
    }

    #[test]
    fn retries_back_off_but_stay_inside_the_lease() {
        let lease = Lease::Finite(HOUR);
        let half = Duration::from_secs(1800);
        assert_eq!(retry_after(lease, half, 1), Duration::from_secs(5));
        assert_eq!(retry_after(lease, half, 2), Duration::from_secs(10));
        assert_eq!(retry_after(lease, half, 3), Duration::from_secs(20));
        assert_eq!(retry_after(lease, half, 10), MAX_RETRY);
        assert_eq!(retry_after(lease, half, 1000), MAX_RETRY, "no overflow");
        // Twenty seconds left: retry within ten.
        let late = HOUR - Duration::from_secs(20);
        assert_eq!(retry_after(lease, late, 10), Duration::from_secs(10));
        // Nothing left: still not a busy loop.
        assert_eq!(retry_after(lease, HOUR * 2, 1), MIN_DELAY);
        assert_eq!(retry_after(Lease::Permanent, HOUR, 4), Duration::from_secs(40));
    }

    #[test]
    fn expiry() {
        let lease = Lease::Finite(Duration::from_secs(120));
        assert!(!expired(lease, Duration::from_secs(119)));
        assert!(expired(lease, Duration::from_secs(120)));
        assert!(!expired(Lease::Permanent, HOUR * 1000));
    }
}
