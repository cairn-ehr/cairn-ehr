//! When each chart was open at this terminal, this sitting (reattribution slice 5c-2, #1302).
//!
//! On paper a clinician knows which sheets they wrote "just now, in this folder". The move sheet
//! ticks the entries of ONE opening of the chart: a correct note written at 09:05 must stay when
//! the chart was opened again by mistake at 09:30. For that the window remembers when each opening
//! began and ended.
//!
//! An entry's time is the NODE's (`recorded_at`), and this machine's clock may be wrong by hours.
//! So an opening is kept as two readings of this machine's steady clock, and turned into the node's
//! time only when the sheet is read, from the node's own "now" ([`Openings::spans`]): however wrong
//! the clock, how long ago it was is right. When the machine slept since, or its clock was set,
//! that is not known either, and the opening is left out rather than guessed
//! ([`crate::clock::Now::since`]).
//!
//! It lives in window memory only, with this sitting's charts (`whos_here::Here`), and ends with
//! them. A chart opened at launch by `--patient` was never opened here and has no opening.
use crate::clock::Now;
use cairn_medication_view::ChartSet;
use chrono::{DateTime, Utc};
use uuid::Uuid;

/// How many openings are kept, newest first. A sitting opens a few charts many times; a chart
/// whose opening has been pushed out is one the sitting no longer knows: its entries are listed and
/// none is ticked.
const OPENINGS_CAP: usize = 50;

/// One opening of a chart; `to` is `None` while it is on screen.
#[derive(Debug, Clone, Copy)]
struct Opening {
    chart: Uuid,
    from: Now,
    to: Option<Now>,
}

/// One opening on the NODE's clock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub from: DateTime<Utc>,
    /// `None`: still open.
    pub to: Option<DateTime<Utc>>,
}

impl Span {
    /// Was this chart open at `at`?
    pub fn holds(&self, at: DateTime<Utc>) -> bool {
        self.from <= at && self.to.is_none_or(|to| at <= to)
    }
}

/// The openings of some charts, as the sheet needs them.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Spans {
    /// Newest first.
    pub known: Vec<Span>,
    /// At least one opening was left out, because how long ago it was cannot be said.
    pub some_untimed: bool,
}

/// This sitting's openings, newest first.
#[derive(Debug, Default)]
pub struct Openings(Vec<Opening>);

impl Openings {
    /// `chart` came on screen. One chart is open at a time, so whatever was open has closed.
    pub fn open(&mut self, chart: Uuid, now: Now) {
        self.close(now);
        self.0.insert(
            0,
            Opening {
                chart,
                from: now,
                to: None,
            },
        );
        self.0.truncate(OPENINGS_CAP);
    }

    /// The chart on screen was closed; nothing when none was.
    pub fn close(&mut self, now: Now) {
        if let Some(last) = self.0.first_mut() {
            last.to.get_or_insert(now);
        }
    }

    /// The sitting ended.
    pub fn clear(&mut self) {
        self.0.clear();
    }

    /// The charts opened, newest opening first, once each.
    #[cfg(test)]
    pub(crate) fn charts(&self) -> Vec<Uuid> {
        let mut out: Vec<Uuid> = vec![];
        for o in &self.0 {
            if !out.contains(&o.chart) {
                out.push(o.chart);
            }
        }
        out
    }

    /// The openings of `charts` (one record's) on the node's clock, which read `node_now` at this
    /// machine's `read_at`. Take `read_at` just BEFORE asking the node: the time the question took
    /// then makes an opening look a moment later, never makes it end early.
    pub fn spans(&self, charts: &ChartSet, read_at: Now, node_now: DateTime<Utc>) -> Spans {
        let on_the_nodes_clock = |at: Now| {
            let ago = chrono::Duration::from_std(read_at.since(at)?).ok()?;
            Some(node_now - ago)
        };
        let mut out = Spans::default();
        for o in self.0.iter().filter(|o| charts.contains(&o.chart)) {
            let from = on_the_nodes_clock(o.from);
            let to = o.to.map(on_the_nodes_clock);
            match (from, to) {
                (Some(from), None) => out.known.push(Span { from, to: None }),
                (Some(from), Some(Some(to))) => out.known.push(Span { from, to: Some(to) }),
                // Nothing older is claimed either: an older opening must never pass for the
                // latest one.
                _ => {
                    out.some_untimed = true;
                    break;
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    const MINUTE: Duration = Duration::from_secs(60);

    fn node(words: &str) -> DateTime<Utc> {
        words.parse().unwrap()
    }

    /// 09:05 on A, 09:15 on B, back on A at 09:30; asked at 09:40 by the node's clock, which this
    /// machine's may differ from by any amount (nothing here reads it).
    #[test]
    fn each_opening_is_told_apart_on_the_nodes_clock() {
        let (a, b) = (Uuid::now_v7(), Uuid::now_v7());
        let t = Now::read();
        let mut o = Openings::default();
        o.open(a, t);
        o.open(b, t.plus(10 * MINUTE));
        o.close(t.plus(20 * MINUTE));
        o.open(a, t.plus(25 * MINUTE));
        let asked = t.plus(35 * MINUTE);
        let s = o.spans(&ChartSet::single(a), asked, node("2001-01-01T09:40:00Z"));
        assert!(!s.some_untimed);
        assert_eq!(
            s.known,
            vec![
                Span {
                    from: node("2001-01-01T09:30:00Z"),
                    to: None
                },
                Span {
                    from: node("2001-01-01T09:05:00Z"),
                    to: Some(node("2001-01-01T09:15:00Z"))
                },
            ]
        );
        assert!(s.known[1].holds(node("2001-01-01T09:15:00Z")));
        assert!(!s.known[1].holds(node("2001-01-01T09:15:01Z")));
        assert!(s.known[0].holds(node("2001-01-01T23:00:00Z")));
        // B's ended when it was closed, not when A was opened again.
        let s = o.spans(&ChartSet::single(b), asked, node("2001-01-01T09:40:00Z"));
        assert_eq!(s.known[0].to, Some(node("2001-01-01T09:25:00Z")));
    }

    /// A record of two charts has one list of openings.
    #[test]
    fn a_linked_charts_opening_is_the_records() {
        let (a, b) = (Uuid::now_v7(), Uuid::now_v7());
        let t = Now::read();
        let mut o = Openings::default();
        o.open(b, t);
        let both = ChartSet::new([a, b]).unwrap();
        assert_eq!(o.spans(&both, t, Utc::now()).known.len(), 1);
        assert_eq!(
            o.spans(&ChartSet::single(a), t, Utc::now()),
            Spans::default()
        );
    }

    /// The machine slept, or its clock was set: how long ago is not known, so nothing is claimed.
    #[test]
    fn an_opening_across_a_sleep_or_a_set_clock_is_left_out() {
        let a = Uuid::now_v7();
        let t = Now::read();
        let mut o = Openings::default();
        o.open(a, t);
        for asked in [
            t.plus(MINUTE).slept(10 * MINUTE),
            t.plus(MINUTE).wall_stepped_back(10 * MINUTE),
        ] {
            let s = o.spans(&ChartSet::single(a), asked, Utc::now());
            assert_eq!((s.known.len(), s.some_untimed), (0, true));
        }
        // Opened again after the sleep: that opening is known, the one before it is not.
        let woke = t.plus(MINUTE).slept(10 * MINUTE);
        o.open(a, woke);
        let s = o.spans(&ChartSet::single(a), woke.plus(MINUTE), Utc::now());
        assert_eq!((s.known.len(), s.some_untimed), (1, true));
        // A clock set forward and back again: the older opening alone looks sound, and is not
        // told as the latest.
        let mut o = Openings::default();
        o.open(a, t);
        o.close(t.plus(MINUTE));
        o.open(a, t.plus(MINUTE).slept(10 * MINUTE));
        let s = o.spans(&ChartSet::single(a), t.plus(2 * MINUTE), Utc::now());
        assert_eq!((s.known.len(), s.some_untimed), (0, true));
    }

    #[test]
    fn the_sitting_ending_forgets_them_and_the_list_is_bounded() {
        let a = Uuid::now_v7();
        let t = Now::read();
        let mut o = Openings::default();
        o.close(t); // nothing open: nothing to close
        for _ in 0..OPENINGS_CAP + 5 {
            o.open(a, t);
        }
        let all = ChartSet::single(a);
        assert_eq!(o.spans(&all, t, Utc::now()).known.len(), OPENINGS_CAP);
        o.clear();
        assert_eq!(o.spans(&all, t, Utc::now()), Spans::default());
    }
}
