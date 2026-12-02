//! Reattribution in the window (slice 5a, #1219): moving a misfiled note to the right chart.
//!
//! `destinations.rs` answers "which chart?": the charts opened at this terminal in this sitting
//! (`crate::whos_here::Here::sitting`), drawn as the front door draws a person row. The move
//! itself arrives in a later task.
pub mod destinations;
