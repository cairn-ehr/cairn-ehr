//! One byte-tier slice, asked of the swarm source by source (#538).
//!
//! `do_blobd` fetches each missing slice of a blob by asking the peers in turn until one
//! returns bytes that verify against the content address. That loop used to treat every
//! failure alike (`Err(_) => continue`), which threw away the distinction slice 2b drew
//! in `TransportError` on purpose:
//!
//! - `Exchange` — the link failed. Retrying may help.
//! - `Unsupported` — this source can never answer this request. No retry will help, so
//!   asking it again for every remaining slice of the pass is wasted link time.
//!
//! It also left a slice nobody could supply uncounted, so a blob nobody holds and a blob
//! behind a passing partition looked the same in the pull's output. This module keeps
//! both distinctions. It is pure: the caller passes an `ask` closure that does the
//! network round trip, decode and verify, so the rule is testable with no socket and no
//! database.

use std::collections::HashSet;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

use cairn_wire::TransportError;

/// What one source said when asked for one slice.
pub(crate) enum Answer {
    /// The source returned bytes that verified against the content address.
    Verified(Vec<u8>),
    /// The source answered, but does not hold this blob.
    NotHeld,
    /// The source returned bytes that FAILED verification (a lying or faulty source).
    FailedVerify,
    /// The exchange itself failed; the variant says whether retrying could help.
    Failed(TransportError),
}

/// The pass-wide counters, shared by every worker thread of one `do_blobd` call.
#[derive(Default)]
pub(crate) struct SwarmTally {
    /// Slices a source returned that failed verification.
    pub(crate) rejected: AtomicU64,
    /// Slices no source supplied, where at least one source failed ON THE LINK: it may
    /// hold the slice, so a later pass can still succeed (a transient shortfall).
    pub(crate) unreached: AtomicU64,
    /// Slices no source supplied although every source answered: not held, failed
    /// verification, or cannot serve slices at all. Asking the same swarm again will not
    /// help — this is the counter an operator alerts on.
    pub(crate) unavailable: AtomicU64,
    /// Peers that answered `Unsupported` this pass. Not asked again until the next pass.
    pub(crate) unsupported: Mutex<HashSet<String>>,
}

impl SwarmTally {
    /// How many distinct peers were found unable to serve slices this pass.
    pub(crate) fn unsupported_count(&self) -> usize {
        self.unsupported.lock().unwrap().len()
    }
}

/// Ask the peers for one slice, starting at `peers[start % len]` and wrapping round
/// (the caller spreads `start` across workers and indexes so the swarm shares the load).
/// Returns the first verified bytes, or `None` once every source is exhausted — after
/// counting WHY in `tally`.
///
/// A peer already in `tally.unsupported` is skipped without being asked.
pub(crate) fn fetch_slice(
    peers: &[String],
    start: usize,
    tally: &SwarmTally,
    mut ask: impl FnMut(&str) -> Answer,
) -> Option<Vec<u8>> {
    let mut any_link_failure = false;
    for k in 0..peers.len() {
        let peer = &peers[(start + k) % peers.len()];
        if tally.unsupported.lock().unwrap().contains(peer) {
            continue;
        }
        match ask(peer) {
            Answer::Verified(bytes) => return Some(bytes),
            Answer::NotHeld => {}
            Answer::FailedVerify => {
                tally.rejected.fetch_add(1, Ordering::Relaxed);
            }
            Answer::Failed(TransportError::Unsupported { .. }) => {
                tally.unsupported.lock().unwrap().insert(peer.clone());
            }
            Answer::Failed(TransportError::Exchange { .. }) => any_link_failure = true,
        }
    }
    let counter = if any_link_failure {
        &tally.unreached
    } else {
        &tally.unavailable
    };
    counter.fetch_add(1, Ordering::Relaxed);
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn peers(names: &[&str]) -> Vec<String> {
        names.iter().map(|s| s.to_string()).collect()
    }

    fn unsupported() -> Answer {
        Answer::Failed(TransportError::unsupported(
            "medium",
            "a medium holds no blob slices",
        ))
    }

    fn link_down() -> Answer {
        Answer::Failed(TransportError::exchange(
            "peer",
            std::io::Error::new(std::io::ErrorKind::ConnectionRefused, "refused"),
        ))
    }

    fn counts(t: &SwarmTally) -> (u64, u64, u64, usize) {
        (
            t.rejected.load(Ordering::Relaxed),
            t.unreached.load(Ordering::Relaxed),
            t.unavailable.load(Ordering::Relaxed),
            t.unsupported_count(),
        )
    }

    #[test]
    fn the_first_verifying_source_wins_and_counts_nothing() {
        let tally = SwarmTally::default();
        let mut asked = Vec::new();
        let got = fetch_slice(&peers(&["a", "b", "c"]), 1, &tally, |p| {
            asked.push(p.to_string());
            Answer::Verified(p.as_bytes().to_vec())
        });
        assert_eq!(got, Some(b"b".to_vec()));
        assert_eq!(asked, ["b"]);
        assert_eq!(counts(&tally), (0, 0, 0, 0));
    }

    #[test]
    fn a_failed_verify_is_rejected_and_the_next_source_is_tried() {
        let tally = SwarmTally::default();
        let got = fetch_slice(&peers(&["liar", "good"]), 0, &tally, |p| match p {
            "liar" => Answer::FailedVerify,
            _ => Answer::Verified(vec![7]),
        });
        assert_eq!(got, Some(vec![7]));
        assert_eq!(counts(&tally), (1, 0, 0, 0));
    }

    #[test]
    fn an_unsupported_source_is_not_asked_again_this_pass() {
        let tally = SwarmTally::default();
        let mut asked = Vec::new();
        let list = peers(&["medium", "holder"]);
        for _slice in 0..3 {
            let got = fetch_slice(&list, 0, &tally, |p| {
                asked.push(p.to_string());
                match p {
                    "medium" => unsupported(),
                    _ => Answer::Verified(vec![1]),
                }
            });
            assert_eq!(got, Some(vec![1]));
        }
        assert_eq!(asked, ["medium", "holder", "holder", "holder"]);
        assert_eq!(counts(&tally), (0, 0, 0, 1));
    }

    #[test]
    fn a_slice_lost_to_a_link_failure_is_unreached_not_unavailable() {
        let tally = SwarmTally::default();
        let got = fetch_slice(&peers(&["down", "lacks"]), 0, &tally, |p| match p {
            "down" => link_down(),
            _ => Answer::NotHeld,
        });
        assert_eq!(got, None);
        assert_eq!(counts(&tally), (0, 1, 0, 0));
    }

    #[test]
    fn a_slice_every_source_answered_for_is_unavailable() {
        // Not held, a lying copy, and a source that cannot serve slices: every answer was
        // definitive, so the same swarm will never supply this slice.
        let tally = SwarmTally::default();
        let got = fetch_slice(
            &peers(&["lacks", "liar", "medium"]),
            0,
            &tally,
            |p| match p {
                "lacks" => Answer::NotHeld,
                "liar" => Answer::FailedVerify,
                _ => unsupported(),
            },
        );
        assert_eq!(got, None);
        assert_eq!(counts(&tally), (1, 0, 1, 1));
    }

    #[test]
    fn a_slice_whose_every_source_is_already_unsupported_is_unavailable_unasked() {
        let tally = SwarmTally::default();
        tally.unsupported.lock().unwrap().insert("medium".into());
        let got = fetch_slice(&peers(&["medium"]), 0, &tally, |_| {
            panic!("an unsupported source must not be asked again")
        });
        assert_eq!(got, None);
        assert_eq!(counts(&tally), (0, 0, 1, 1));
    }
}
