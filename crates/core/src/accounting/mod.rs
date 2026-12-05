//! Storage accounting: pure logic with no I/O or global state.
//!
//! Inputs are entries and directory nodes collected during scanning; outputs are statistics, markers, and totals ready for the view model.

pub(crate) mod aggregate;
pub(crate) mod classify;
pub(crate) mod estimate;
pub(crate) mod hardlink;
pub(crate) mod overview;
#[cfg(test)]
mod tests;
