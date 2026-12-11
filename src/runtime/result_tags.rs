// The tags of a `Result`: the one place that states them. The compiler, its
// runtime and the target support of a freestanding program all compile this
// file, so a bridge writes the tag that the program reads.

/// The tag of `Ok` (REQ-CG-0033).
pub(crate) const RESULT_OK: u32 = 0;
/// The tag of `Err` (REQ-CG-0033).
pub(crate) const RESULT_ERR: u32 = 1;
