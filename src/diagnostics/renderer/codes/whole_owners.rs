//! The message of an owner that ends without a part, although it has a drop contract
//! (REQ-CLEAN-0107 in ADR-0027).

use crate::semantic::{EndedOwner, EndedWithoutPart, SemanticErrorKind};

/// REQ-CLEAN-0107: the message names the value, the part that left and the contract that takes the
/// whole value, and says how the part comes back.
pub(super) fn message(kind: &SemanticErrorKind) -> Option<String> {
    let SemanticErrorKind::EndedWithoutPart(EndedWithoutPart { owner, type_name, part }) = kind
    else {
        return None;
    };
    Some(match owner {
        EndedOwner::Place(place) => format!(
            "`{place}` ends here without its part `{part}`, and the drop contract of `{type_name}` \
             needs the whole value; give the part a new value before, `{place}.{part} = ...;`, or \
             only observe it with `abs`"
        ),
        EndedOwner::Subject(name) => format!(
            "the pattern takes `{part}` out of `{name}`, which ends in this arm, and the drop \
             contract of `{type_name}` needs the whole value; observe the payload with \
             `case {name}`, or write `_` for it"
        ),
        EndedOwner::Unheld => format!(
            "the new `{type_name}` ends with this statement without its part `{part}`, and its \
             drop contract needs the whole value; bind the value to an `erg` binding first and \
             give the part a new value, or only observe it with `abs`"
        ),
    })
}
