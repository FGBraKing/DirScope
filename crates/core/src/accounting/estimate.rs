//! Estimate markers: tell the view model whether a number should display `≈`.

/// Reason why a total is an estimate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EstimateReason {
    /// The total includes overlapping watch directories.
    Overlap,
    /// The platform does not report allocated block count.
    AllocatedUnavailable,
    /// The total includes data from a partial refresh.
    PartialRefresh,
    /// The trees included in the total contain hard links, and links across watch-directory boundaries may be counted more than once.
    CrossWatchHardLinks,
}

/// Estimate marker for a number.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Estimate {
    /// Whether the number is an estimate.
    pub estimated: bool,
    /// Reason for the estimate; `None` for non-estimated values.
    pub reason: Option<EstimateReason>,
}

impl Estimate {
    /// Construct an estimate marker with a reason.
    pub fn of(reason: EstimateReason) -> Self {
        Self {
            estimated: true,
            reason: Some(reason),
        }
    }
}
