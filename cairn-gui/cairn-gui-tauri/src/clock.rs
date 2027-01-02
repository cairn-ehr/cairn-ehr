//! The window's own clock: both of the machine's clocks, read together.
//!
//! It answers how long something has been, never what time it is. What time a thing happened is the
//! NODE's to say (`recorded_at`): a workstation's clock may be wrong by hours.
use std::time::{Duration, Instant, SystemTime};

/// How far the two clocks may drift apart and still be believed ([`Now::since`]): enough for a
/// clock being slowly corrected, far less than a sleep.
const CLOCKS_AGREE: Duration = Duration::from_secs(5);

/// One reading of BOTH clocks, taken together.
///
/// Two clocks, because neither alone bounds an unattended workstation honestly:
///
/// - `Instant` is monotonic and immune to a clock step, but on macOS (and every other
///   `CLOCK_UPTIME_RAW`-backed platform) it does **not advance while the machine sleeps**.
///   A laptop closed at 17:00 and opened at 08:00 has an `Instant` that barely moved — and
///   a lid-closed laptop in a ward corridor is exactly the scenario the signer key's idle
///   timeout is for (`crate::state`, `IDLE_TIMEOUT`).
/// - `SystemTime` counts that sleep, but can be stepped by NTP or by hand.
///
/// It has two users, and each takes the safe side of a disagreement:
///
/// - **The held signing key** (`crate::state`): expiry is the OR of the two, and a wall clock
///   that has gone BACKWARDS expires the key rather than extending it. The bias is deliberate
///   and one-directional: this pair can make a key re-lock earlier than `IDLE_TIMEOUT`, and can
///   never make it fail to re-lock. An early re-lock costs one passphrase entry; a missed one
///   costs a signed medication chart.
/// - **The move sheet's openings** (`crate::openings`, [`Now::since`]): where the two clocks
///   disagree, how long ago something was is not said at all, and the sheet ticks nothing for
///   it. A guess could tick an earlier visit's entries.
#[derive(Debug, Clone, Copy)]
pub struct Now {
    pub(crate) monotonic: Instant,
    pub(crate) wall: SystemTime,
}

impl Now {
    /// Read both clocks. The only constructor outside tests: sampling them together is what
    /// makes comparing them to a stored pair meaningful.
    pub fn read() -> Self {
        Self {
            monotonic: Instant::now(),
            wall: SystemTime::now(),
        }
    }

    /// How long it is from `earlier` to this reading, when the two clocks agree to within
    /// [`CLOCKS_AGREE`]. `None` when they do not: the machine slept in between, or its clock was
    /// set, and how long it really was cannot be said.
    pub fn since(self, earlier: Now) -> Option<Duration> {
        let steady = self.monotonic.checked_duration_since(earlier.monotonic)?;
        let wall = self.wall.duration_since(earlier.wall).ok()?;
        (steady.abs_diff(wall) <= CLOCKS_AGREE).then_some(steady)
    }

    /// This reading, advanced on both clocks — the normal passage of time, for tests that
    /// need to cross a 15-minute boundary without waiting 15 minutes.
    #[cfg(test)]
    pub(crate) fn plus(self, elapsed: Duration) -> Self {
        Self {
            monotonic: self.monotonic + elapsed,
            wall: self.wall + elapsed,
        }
    }

    /// This reading with the WALL clock alone advanced: what a machine that slept looks
    /// like, since the monotonic clock does not count suspended time.
    #[cfg(test)]
    pub(crate) fn slept(self, elapsed: Duration) -> Self {
        Self {
            monotonic: self.monotonic,
            wall: self.wall + elapsed,
        }
    }

    /// This reading with the wall clock stepped BACKWARDS — NTP correcting a bad RTC, or a
    /// hand-set clock.
    #[cfg(test)]
    pub(crate) fn wall_stepped_back(self, by: Duration) -> Self {
        Self {
            monotonic: self.monotonic,
            wall: self.wall - by,
        }
    }
}
