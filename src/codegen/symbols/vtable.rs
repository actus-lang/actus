//! Backend-neutral naming and slot order of role vtables (ADR-0017).
//!
//! Every back end, and the lowering that decides which vtables exist, names a
//! vtable and orders its slots through this module, so the symbol and the slot
//! of a method never depend on the back end that emits the data object.

use super::{SymbolError, SymbolIdentity, SymbolKind};

/// REQ-CG-0012: the symbol of the vtable of `role` for the concrete type
/// whose encoded native target key is `target`, in the namespace of the
/// performance: `<namespace>__vtable_<role>__<target>`, every part encoded as
/// every other symbol.
pub fn vtable_symbol(
    namespace_prefix: &str,
    role: &str,
    target: &str,
) -> Result<SymbolIdentity, SymbolError> {
    SymbolIdentity::specialized(namespace_prefix, SymbolKind::Vtable, role, &[target])
}

/// REQ-CG-0012: puts the method symbols of one vtable in the canonical slot
/// order, ascending by symbol. The methods of one role and one target differ
/// only in the encoded method name, so the order does not depend on the target
/// and the slot of a method is the same in the vtable of every performer.
pub fn canonical_slot_order<T>(slots: &mut [T], symbol: impl Fn(&T) -> &str) {
    slots.sort_by(|left, right| symbol(left).cmp(symbol(right)));
}

#[cfg(test)]
mod tests {
    use super::{canonical_slot_order, vtable_symbol};

    /// REQ-CG-0012
    #[test]
    fn names_a_vtable_by_role_and_target() {
        let symbol = vtable_symbol("actus_root", "Writer", "struct_7").expect("symbol");
        assert_eq!(symbol.as_str(), "actus_root__vtable_Writer__struct_5f7");
    }

    /// REQ-CG-0012
    #[test]
    fn orders_slots_by_symbol_independent_of_declaration_order() {
        let mut declared = vec!["p__b__R_T", "p__a1__R_T", "p__a__R_T"];
        let mut reversed = declared.clone();
        reversed.reverse();
        canonical_slot_order(&mut declared, |symbol| *symbol);
        canonical_slot_order(&mut reversed, |symbol| *symbol);
        assert_eq!(declared, reversed);
        assert_eq!(declared, vec!["p__a1__R_T", "p__a__R_T", "p__b__R_T"]);
    }
}
