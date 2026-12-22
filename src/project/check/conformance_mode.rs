/// Whether strict conformance is requested (ADR-0041): source limits and
/// documentation are checked as errors.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ConformanceMode {
    Standard,
    Strict,
}

impl ConformanceMode {
    pub(crate) const fn is_strict(self) -> bool {
        matches!(self, Self::Strict)
    }
}
