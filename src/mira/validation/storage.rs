//! Where the locals of a body have storage and what they hold, on every path to every action.

use crate::mira::body::Body;
use crate::mira::ends::Ends;
use crate::mira::holdings::{Walk, at_entries};

use super::faults::{BodyFault, Site};

impl Body {
    /// A local has storage where it takes part, it holds a value where an action needs one, and
    /// what it owns has ended or has left before its storage ends, on every path.
    /// REQ-CG-0103, REQ-CG-0112
    pub(super) fn storage_faults(&self, ends: &Ends<'_>) -> Vec<BodyFault> {
        let entries = at_entries(ends);
        let mut faults = Vec::new();
        for ((block, content), entry) in self.identified_blocks().zip(&entries) {
            let Some(entry) = entry else { continue };
            let mut walk = Walk { body: self, ends, locals: entry.clone(), faults: Vec::new() };
            let mut note = |walk: &mut Walk<'_>, site| {
                let broken = std::mem::take(&mut walk.faults).into_iter();
                faults.extend(broken.map(|kind| BodyFault { site, kind }));
            };
            for (place, statement) in content.statements.iter().enumerate() {
                walk.statement(&statement.kind);
                note(&mut walk, Site::Statement(block, place));
            }
            let terminator = &content.terminator.kind;
            walk.terminator(terminator);
            note(&mut walk, Site::Terminator(block));
            for (next, arriving) in walk.ways(terminator) {
                if let Some(entry) = &entries[next.0] {
                    walk.differing(&arriving, entry);
                    note(&mut walk, Site::Block(next));
                }
            }
        }
        faults
    }
}
