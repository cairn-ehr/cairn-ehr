//! Reattribution in the window (slice 5a, #1219): moving a misfiled note to the right chart.
//!
//! `destinations.rs` answers "which chart?": the charts opened at this terminal in this sitting
//! (`crate::whos_here::Here::sitting`), drawn as the front door draws a person row.
//! `move_note.rs` files the move. `marks_view.rs` words the marks a move leaves on both charts for
//! the record's status (`crate::record_status`), and `exception_view.rs` the marks of a move
//! declined, countersigned and then withdrawn, or in effect with no second signature that counts
//! (slice 5b-2, #1305). `withdraw.rs` withdraws a move of any kind of statement, one that arrived
//! with no such signature too (slice 5c-1, #1302).
pub mod destinations;
pub mod exception_view;
pub mod marks_view;
pub mod move_note;
pub mod sheet;
pub mod sheet_view;
mod sheet_words;
pub mod withdraw;
