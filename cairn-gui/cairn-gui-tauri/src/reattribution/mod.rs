//! Reattribution in the window: moving what was entered on the wrong chart to the right one (slices
//! 5a to 5c, #1219, #1305, #1302).
//!
//! The act: `sheet.rs` reads what the person entered here, `sheet_view.rs` decides what is offered,
//! ticked and left (its fixed words are `sheet_words.rs`'s), `destinations.rs` answers "which
//! chart?" (the charts opened at this terminal in this sitting, drawn as the front door draws a
//! person row), `move_entries.rs` files the moves with one signature, and `after_move.rs` checks the
//! right chart's allergies against its medicines. `withdraw.rs` withdraws a move of any kind of
//! statement, one that arrived with no second signature that counts too.
//!
//! What a move leaves, for the record's status (`crate::record_status`): `marks_view.rs` words the
//! marks on both charts, and `exception_view.rs` the marks of a move declined, countersigned and
//! then withdrawn, or in effect with no second signature that counts.
pub(crate) mod after_move;
pub mod destinations;
pub mod exception_view;
pub mod marks_view;
pub mod move_entries;
pub mod sheet;
pub mod sheet_view;
pub(crate) mod sheet_words;
pub mod withdraw;
