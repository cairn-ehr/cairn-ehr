//! Reattribution in the window (slice 5a, #1219): moving a misfiled note to the right chart.
//!
//! `destinations.rs` answers "which chart?": the charts opened at this terminal in this sitting
//! (`crate::whos_here::Here::sitting`), drawn as the front door draws a person row.
//! `move_note.rs` files the move (or withdraws one waiting for a second signature), and
//! `marks_view.rs` words the marks a move leaves on both charts for the notes pane.
pub mod destinations;
pub mod marks_view;
pub mod move_note;
