//! What a dotted call names, by its name alone: the verbs and methods that
//! the declarations give that name.

use super::declarations::Candidate;
use super::scan::Scan;

/// The parameter the receiver is, the role the signatures declare for it, the
/// names of the parameters after it, and how many verbs or methods the name
/// could mean.
pub(super) struct ReceiverTarget {
    pub(super) label: &'static str,
    pub(super) role: crate::ast::Role,
    pub(super) parameters: Vec<String>,
    pub(super) candidates: usize,
}

impl Scan<'_> {
    /// REQ-DIAG-0013, REQ-TYPE-0012: the candidates of `method`, counted by
    /// name. The fix is written only when every candidate agrees on the
    /// parameter the receiver is, its declared role and the names of the
    /// parameters after it; otherwise there is no fix.
    pub(super) fn receiver_target(&self, method: &str) -> Option<ReceiverTarget> {
        let candidates = self.declarations.candidates_of(method);
        let first: &Candidate = candidates.first()?;
        candidates.iter().all(|candidate| candidate == first).then(|| ReceiverTarget {
            label: first.label,
            role: first.role.clone(),
            parameters: first.parameters.clone(),
            candidates: candidates.len(),
        })
    }
}
