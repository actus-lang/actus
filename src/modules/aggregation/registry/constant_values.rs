//! Constants named in a type position (REQ-MOD-0014, ADR-0141): the capacity of
//! an `Array` and the offset of a pack field name a constant of the module that
//! writes them. A declaration reaches other programs by copy, so the name it was
//! written with can mean another constant there; the annotation therefore folds
//! the value of the constant into the position, once, in the scope that
//! declares it.

use std::collections::BTreeMap;

use crate::ast::{
    ConstantDecl, DeclarationId, DeclarationIdentity, Expr, PackField, Program, TopLevelDecl,
    TypeName,
};

use super::DeclarationRegistry;
use super::annotation::Scope;
use super::declarations::Named;

impl DeclarationRegistry {
    /// The constant that `id` names and the module that declares it.
    fn constant_declaration(&self, id: DeclarationId) -> Option<(&ConstantDecl, &str)> {
        let DeclarationIdentity::Declaration(path) = id.identity() else { return None };
        let registered = self.declarations.get(&(Named::Constant, id.key()))?;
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
            let named = self.resolve_named(Named::Constant, module_path, name)?;
            self.constant_value(named, path)
        });
        path.pop();
        value
    }

    /// The constant `name` that the module `module_path` declares.
    pub(super) fn constant_id(&self, module_path: &str, name: &str) -> Option<DeclarationId> {
        let declared = self.index.get(&(module_path.to_owned(), name.to_owned()))?;
        declared
            .iter()
            .map(|identity| DeclarationId::intern(identity.clone()))
            .find(|identity| self.constant_declaration(*identity).is_some())
    }

    /// REQ-MOD-0010, REQ-MOD-0026: the value of a constant of another module is made of the
    /// constants of that module, whatever `program`, which is the one of `module_path`, calls
    /// them and whether it can name them. Each copy of a constant names the ones it is made of
    /// by the copies of them that `program` holds; a constant that `program` does not import is
    /// added under its identity, which no program can write.
    pub(in crate::modules::aggregation) fn complete_constants(
        &self,
        module_path: &str,
        program: &mut Program,
    ) {
        let copies = program.declarations.iter().filter_map(|declaration| match declaration {
            TopLevelDecl::Constant(constant) => Some((constant.identity?, constant.name.clone())),
            _ => None,
        });
        let mut held = BTreeMap::new();
        copies.for_each(|(identity, name)| {
            held.entry(identity).or_insert(name);
        });
        let mut index = 0;
        while index < program.declarations.len() {
            let mut missing = Vec::new();
            if let TopLevelDecl::Constant(constant) = &mut program.declarations[index]
                && let Some(provider) = constant.identity.and_then(DeclarationId::declaration_parts)
                && provider.1 != module_path
            {
                let initializer = &mut constant.initializer;
                self.name_copies(provider.1, initializer, &mut held, &mut missing);
            }
            program.declarations.extend(missing.into_iter().map(|identity| {
                let (declared, module) = self.constant_declaration(identity).expect("a constant");
                let mut copy = TopLevelDecl::Constant(ConstantDecl {
                    name: held[&identity].clone(),
                    identity: Some(identity),
                    ..declared.clone()
                });
                self.annotate_declaration(Scope::module(module), &mut copy);
                copy
            }));
            index += 1;
        }
    }

    /// Names the constants in `expression`, which the module `module_path` wrote, as `held` names
    /// them, and lists the ones that it did not hold. A constant value is built from literals,
    /// names, groupings, negations, casts and binary operators only.
    fn name_copies(
        &self,
        module_path: &str,
        expression: &mut Expr,
        held: &mut BTreeMap<DeclarationId, String>,
        missing: &mut Vec<DeclarationId>,
    ) {
        match expression {
            Expr::Identifier { name, .. } => {
                let identity = self
                    .resolve_named(Named::Constant, module_path, name)
                    .filter(|identity| self.constant_declaration(*identity).is_some());
                if let Some(identity) = identity {
                    *name = held
                        .entry(identity)
                        .or_insert_with(|| {
                            missing.push(identity);
                            format!("@{}", identity.canonical_key())
                        })
                        .clone();
                }
            }
            Expr::Grouping { expression, .. }
            | Expr::Unary { expression, .. }
            | Expr::Cast { expression, .. } => {
                self.name_copies(module_path, expression, held, missing);
            }
            Expr::Binary { left, right, .. } => {
                self.name_copies(module_path, left, held, missing);
                self.name_copies(module_path, right, held, missing);
            }
            _ => {}
        }
    }

    /// REQ-MOD-0014: the capacity of `Array[T, NAME]` that names a constant
    /// becomes the value of that constant, as if the capacity had been written
    /// as a literal. Whether the value is a valid capacity is the analysis's
    /// question, as it is for a literal. A name that is no constant, and a
    /// constant that has no value, stay as written.
    pub(super) fn fold_array_capacity(&self, module_path: &str, type_name: &mut TypeName) {
        if type_name.name != "Array" || type_name.arguments.len() != 2 {
            return;
        }
        let capacity = &mut type_name.arguments[1];
        // A capacity is a number, so its name is that of a constant, also beside a type of the
        // name. The parameter of a generic declaration is no constant.
        let parameter = |id: DeclarationId| {
            matches!(id.identity(), DeclarationIdentity::GenericParameter { .. })
        };
        let resolved = capacity.resolved;
        let constant = resolved.is_none_or(|id| !parameter(id));
        let id = self
            .resolve_named(Named::Constant, module_path, &capacity.name)
            .filter(|id| constant && self.constant_declaration(*id).is_some())
            .or(resolved);
        let Some(id) = id else { return };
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
        let Some(id) = self.resolve_named(Named::Constant, scope.module_path, name) else { return };
        let Some(offset) =
            self.constant_value(id, &mut Vec::new()).and_then(|value| u16::try_from(value).ok())
        else {
            return;
        };
        field.offset = offset;
        field.offset_name = None;
    }
}
