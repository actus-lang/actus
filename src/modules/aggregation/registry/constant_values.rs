//! Constants named in a type position (REQ-MOD-0014, ADR-0141): the capacity of
//! an `Array` and the offset of a pack field name a constant of the module that
//! writes them. A declaration reaches other programs by copy, so the name it was
//! written with can mean another constant there; the annotation therefore folds
//! the value of the constant into the position, once, in the scope that
//! declares it.

use crate::ast::{
    ConstantDecl, DeclarationId, DeclarationIdentity, PackField, TopLevelDecl, TypeName,
};

use super::DeclarationRegistry;
use super::annotation::Scope;

impl DeclarationRegistry {
    /// The constant that `id` names and the module that declares it.
    fn constant_declaration(&self, id: DeclarationId) -> Option<(&ConstantDecl, &str)> {
        let DeclarationIdentity::Declaration(path) = id.identity() else { return None };
        let registered = self.declarations.get(&id.key())?;
        match registered.declaration() {
            TopLevelDecl::Constant(constant) => Some((constant, path.module_path())),
            _ => None,
        }
    }

    /// REQ-MOD-0014: the value of the constant `id`, whose initializer names the
    /// constants of the module that declares it. A cycle, a name that is no
    /// constant and an expression that is no integer constant have no value.
    fn constant_value(&self, id: DeclarationId, path: &mut Vec<String>) -> Option<i128> {
        let (constant, module_path) = self.constant_declaration(id)?;
        let key = id.key();
        if path.contains(&key) {
            return None;
        }
        path.push(key);
        let value = crate::ast::evaluate_constant_expression(&constant.initializer, &mut |name| {
            let named = self.resolve_id(module_path, name)?;
            self.constant_value(named, path)
        });
        path.pop();
        value
    }

    /// REQ-MOD-0014: the capacity of `Array[T, NAME]` that names a constant
    /// becomes the value of that constant, as if the capacity had been written
    /// as a literal. Whether the value is a valid capacity is the analysis's
    /// question, as it is for a literal. A name that is no constant, and a
    /// constant that has no value, stay as written.
    pub(super) fn fold_array_capacity(&self, type_name: &mut TypeName) {
        if type_name.name != "Array" || type_name.arguments.len() != 2 {
            return;
        }
        let capacity = &mut type_name.arguments[1];
        let Some(id) = capacity.resolved else { return };
        let Some(value) = self.constant_value(id, &mut Vec::new()) else { return };
        capacity.name = value.to_string();
        capacity.resolved =
            Some(DeclarationId::intern(DeclarationIdentity::constant(&capacity.name)));
    }

    /// REQ-MOD-0014: the offset of a pack field that names a constant becomes the
    /// value of that constant in the module that declares the pack. A name that
    /// is no constant with a `u16` value stays as written, so the analysis
    /// rejects it as before.
    pub(super) fn fold_pack_offset(&self, scope: Scope<'_>, field: &mut PackField) {
        let Some(name) = field.offset_name.as_deref() else { return };
        let Some(id) = self.resolve_id(scope.module_path, name) else { return };
        let Some(offset) =
            self.constant_value(id, &mut Vec::new()).and_then(|value| u16::try_from(value).ok())
        else {
            return;
        };
        field.offset = offset;
        field.offset_name = None;
    }
}
