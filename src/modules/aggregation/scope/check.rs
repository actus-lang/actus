//! Hierarchical module scope validation (ADR-0110).
//!
//! An unqualified spelling in directory module `M` names a declaration of
//! its unit only when that declaration is declared by `M` or an ancestor of
//! `M`, exported by a child directory that `M` opens, or brought in by an
//! `open` or selecting import written in `M` (a plain import opens nothing,
//! REQ-MOD-0001). Imports are not inherited by child modules, whether they
//! name a module of the unit or another unit (REQ-MOD-0005).

use std::collections::{BTreeMap, BTreeSet};

use crate::ast::{ImportDecl, OwnerBody, Program, TopLevelDecl};
use crate::semantic::JudgedBodies;

use super::super::types::{ModuleError, ModuleExports, OutOfScopeReference, ScopeViolation};
use super::super::unit::{ModuleSource, ModuleUnit};
use super::references::{Reference, WrittenCall, program_references};
use super::tree::{ModuleTree, child_toward, is_ancestor};

/// Exports of the other units of the plan, by module path.
type UnitExports<'a> = BTreeMap<&'a str, &'a ModuleExports>;

/// Names of the methods of every role declared by a unit of the plan. A call
/// that passes `self` to such a name may be a role dispatch, which is
/// resolved by the role of the receiver and not by an import.
type RoleMethodNames<'a> = BTreeSet<&'a str>;

/// An unqualified call `name(self: ROLE x, ...)` that a plain import of
/// another unit, or an import written in another module of the unit, would put
/// out of scope, while a role of the plan declares a method `name`. Only the resolved types tell which one the call names: a
/// role dispatch is in scope (REQ-MOD-0004), the verb of the import is not.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct RoleDispatchCandidate {
    /// The module path of the unit whose program holds the call.
    unit: String,
    call: WrittenCall,
    /// What is reported when the call resolves to the verb.
    violation: OutOfScopeReference,
}

/// What the check decided about one spelling.
enum Decision {
    InScope,
    /// REQ-MOD-0004: in scope only as a role dispatch; the violation stands
    /// when the call resolves to a verb.
    UnlessRoleDispatch(ScopeViolation, WrittenCall),
}

/// Hierarchical module scope (ADR-0110) of every unit, checked once the
/// plan holds the exports of every unit an import may name. A call whose
/// scope depends on its resolved callee is checked when the plan is analysed
/// ([`check_role_dispatches`]).
pub(crate) fn validate_plan_scopes(units: &[ModuleUnit]) -> Result<(), ModuleError> {
    check_plan_scopes(units).map(|_| ())
}

/// [`validate_plan_scopes`], keeping the calls that are in scope only if
/// they resolve to a role method.
pub(crate) fn check_plan_scopes(
    units: &[ModuleUnit],
) -> Result<Vec<RoleDispatchCandidate>, ModuleError> {
    let exports = units
        .iter()
        .map(|unit| (unit.identity().module_path(), unit.exports()))
        .collect::<UnitExports<'_>>();
    let role_methods = units
        .iter()
        .flat_map(|unit| unit.implementation().declarations.iter())
        .filter_map(|declaration| match declaration {
            TopLevelDecl::Role(role) => Some(role),
            _ => None,
        })
        .flat_map(|role| role.methods.iter().map(|method| method.name.as_str()))
        .collect::<RoleMethodNames<'_>>();
    let mut candidates = Vec::new();
    for unit in units {
        candidates.extend(validate_unit_scope(unit, units, &exports, &role_methods)?);
    }
    Ok(candidates)
}

/// REQ-MOD-0004, REQ-MOD-0002, REQ-MOD-0005, BUG-0177: a call
/// `name(self: ROLE x, ...)` that the analysis of `unit` resolved to the plain
/// verb `name` names the verb that only a plain import, or an import of
/// another module, supplies, so its violation stands; a call that resolved to
/// a role method is a role dispatch and stays in scope. `bodies` says what the
/// calls of `program`, the program of the unit, name (REQ-CG-0095).
pub(crate) fn check_role_dispatches(
    candidates: &[RoleDispatchCandidate],
    unit: &str,
    (program, bodies): (&Program, &JudgedBodies),
) -> Result<(), ModuleError> {
    let names_verb = |candidate: &&RoleDispatchCandidate| {
        let WrittenCall { body, node } = candidate.call;
        let mut judged = program.owners().filter_map(|owner| match owner.body {
            OwnerBody::Verb(verb) if verb.span == body => bodies.of_verb(verb),
            OwnerBody::Method { perform, method } if method.span == body => {
                bodies.of_method(perform, &method.name)
            }
            _ => None,
        });
        candidate.unit == unit && judged.any(|body| body.calls_verb(node))
    };
    candidates.iter().find(names_verb).map_or(Ok(()), |candidate| {
        Err(ModuleError::OutOfScopeReference(Box::new(candidate.violation.clone())))
    })
}

fn validate_unit_scope(
    unit: &ModuleUnit,
    units: &[ModuleUnit],
    unit_exports: &UnitExports<'_>,
    role_methods: &RoleMethodNames<'_>,
) -> Result<Vec<RoleDispatchCandidate>, ModuleError> {
    let tree = ModuleTree::of_unit(unit);
    let mut candidates = Vec::new();
    for source in unit.sources() {
        let Some(module_path) = source_module(&tree, source) else { continue };
        let checker = Checker { tree: &tree, module_path, unit, units, unit_exports, role_methods };
        for reference in program_references(source.program()) {
            let out_of_scope = |reason| OutOfScopeReference {
                module: module_path.to_owned(),
                symbol: reference.path.clone(),
                reason,
                path: source.path().to_owned(),
                span: reference.span,
            };
            match checker.check(&reference) {
                Ok(Decision::InScope) => {}
                Ok(Decision::UnlessRoleDispatch(reason, call)) => {
                    candidates.push(RoleDispatchCandidate {
                        unit: unit.identity().module_path().to_owned(),
                        call,
                        violation: out_of_scope(reason),
                    });
                }
                Err(reason) => {
                    return Err(ModuleError::OutOfScopeReference(Box::new(out_of_scope(reason))));
                }
            }
        }
    }
    Ok(candidates)
}

fn source_module<'a>(tree: &'a ModuleTree, source: &'a ModuleSource) -> Option<&'a str> {
    let module_path = match source.kind() {
        super::super::unit::ModuleSourceKind::Facade
        | super::super::unit::ModuleSourceKind::Sibling { .. } => tree.unit_path(),
        super::super::unit::ModuleSourceKind::ChildFacade { module_path }
        | super::super::unit::ModuleSourceKind::ChildSibling { module_path, .. } => module_path,
    };
    tree.contains(module_path).then_some(module_path)
}

struct Checker<'a> {
    tree: &'a ModuleTree,
    module_path: &'a str,
    unit: &'a ModuleUnit,
    units: &'a [ModuleUnit],
    unit_exports: &'a UnitExports<'a>,
    role_methods: &'a RoleMethodNames<'a>,
}

impl Checker<'_> {
    fn check(&self, reference: &Reference) -> Result<Decision, ScopeViolation> {
        match reference.path.split_once("::") {
            None => self.check_name(&reference.path, reference.receiver_call),
            Some((head, rest)) => self.check_qualified(head, rest).map(|()| Decision::InScope),
        }
    }

    /// An unqualified name; one that only an import of another module
    /// supplies is `E1119` (REQ-MOD-0005).
    fn check_name(
        &self,
        name: &str,
        receiver_call: Option<WrittenCall>,
    ) -> Result<Decision, ScopeViolation> {
        self.check_unambiguous(name)?;
        if let Some(owner) = self.tree.owner(name) {
            if self.sees_unqualified(owner, name) || self.opens_import_of(name) {
                return Ok(Decision::InScope);
            }
            return Err(self.unqualified_violation(owner));
        }
        let suppliers =
            self.unit_imports().filter(|(_, import)| self.import_supplies(import, name));
        let mut imported_by = None;
        for (module_path, import) in suppliers {
            if module_path == self.module_path {
                return Ok(Decision::InScope);
            }
            imported_by.get_or_insert((module_path, import));
        }
        match imported_by {
            Some((imported_by, import)) => Err(not_inherited(imported_by, import)),
            None => {
                let opens_nothing = self.check_plain_import_opens_nothing(name, receiver_call)?;
                let not_inherited = self.check_plain_import_not_inherited(name, receiver_call)?;
                Ok(match opens_nothing {
                    Decision::InScope => not_inherited,
                    deferred => deferred,
                })
            }
        }
    }

    /// REQ-MOD-0007: an unqualified verb or constant that two offers can
    /// answer is reported at the spelling, naming both. The offers are a
    /// declaration the module sees as its own and the exports of the other
    /// units that an `open` or selecting import written in this module brings
    /// in. `extern "C"` declarations are one C symbol and are not offers.
    fn check_unambiguous(&self, name: &str) -> Result<(), ScopeViolation> {
        let mut candidates = Vec::new();
        let own =
            self.tree.owner(name).is_some_and(|owner| {
                self.sees_unqualified(owner, name) || self.opens_import_of(name)
            }) && super::ambiguity::offers(
                self.unit.sources().iter().flat_map(|source| source.program().declarations.iter()),
                name,
            );
        if own {
            candidates.push(self.module_path.to_owned());
        }
        for import in self.own_imports() {
            if self.import_supplies(import, name)
                && super::ambiguity::unit_offers(self.units, &import.path, name)
                && !candidates.contains(&import.path)
            {
                candidates.push(import.path.clone());
            }
        }
        if candidates.len() > 1 {
            return Err(ScopeViolation::AmbiguousName { candidates });
        }
        Ok(())
    }

    /// REQ-MOD-0005: imports are not inherited, those of other units (std
    /// and dependencies) included, and a plain import of another module of
    /// the unit does not supply an unqualified name either. A name that no
    /// import of this module supplies but that another module of the unit
    /// imports from a unit that exports it is `E1119` at the spelling; the
    /// import is written in the referencing module. A call that passes `self`
    /// to the name of a role method may be a role dispatch (REQ-MOD-0004): it
    /// is decided by the callee the call resolves to (BUG-0177).
    fn check_plain_import_not_inherited(
        &self,
        name: &str,
        receiver_call: Option<WrittenCall>,
    ) -> Result<Decision, ScopeViolation> {
        let exporting = self.unit_imports().find(|(_, import)| {
            !self.tree.contains(&import.path)
                && self
                    .unit_exports
                    .get(import.path.as_str())
                    .is_some_and(|exports| exports.symbols.iter().any(|symbol| symbol.name == name))
        });
        let Some((imported_by, import)) = exporting else { return Ok(Decision::InScope) };
        let violation = not_inherited(imported_by, import);
        if let Some(call) = receiver_call.filter(|_| self.role_methods.contains(name)) {
            return Ok(Decision::UnlessRoleDispatch(violation, call));
        }
        Err(violation)
    }

    /// REQ-MOD-0001, REQ-MOD-0002: a plain `import { a };` binds the
    /// namespace `a` and opens nothing. An unqualified `name` that no
    /// declaration of the unit and no `open` or selecting import supplies, but
    /// that another unit exports through a plain import written in this
    /// module, is out of scope; `a::name` or `import { open a }` bring it in.
    /// A call that passes `self` to the name of a role method may be a role
    /// dispatch, which names no declaration of the import (REQ-MOD-0004): it
    /// is decided by the callee the call resolves to (BUG-0177).
    fn check_plain_import_opens_nothing(
        &self,
        name: &str,
        receiver_call: Option<WrittenCall>,
    ) -> Result<Decision, ScopeViolation> {
        let exporting = self.own_imports().find(|import| {
            !self.tree.contains(&import.path)
                && self
                    .unit_exports
                    .get(import.path.as_str())
                    .is_some_and(|exports| exports.symbols.iter().any(|symbol| symbol.name == name))
        });
        let Some(import) = exporting else { return Ok(Decision::InScope) };
        let violation = ScopeViolation::PlainImportOpensNothing {
            binding: binding(import).to_owned(),
            module: import.path.clone(),
        };
        if let Some(call) = receiver_call.filter(|_| self.role_methods.contains(name)) {
            return Ok(Decision::UnlessRoleDispatch(violation, call));
        }
        Err(violation)
    }

    /// A qualified spelling; a binding that only another module's import
    /// introduces is `E1119` (REQ-MOD-0005).
    fn check_qualified(&self, head: &str, rest: &str) -> Result<(), ScopeViolation> {
        let leaf = rest.rsplit("::").next().unwrap_or(rest);
        if let Some(import) = self.own_imports().find(|import| binding(import) == head) {
            let path = import.path.as_str();
            if self.tree.contains(path) && self.tree.owner(leaf).is_none() {
                return Err(ScopeViolation::NotDeclared { module: path.to_owned() });
            }
            return if !self.tree.contains(path)
                || self.visible_through(path, leaf)
                || self.qualifies_own_scope(path, leaf)
            {
                Ok(())
            } else {
                Err(self.unqualified_violation(self.tree.owner(leaf).unwrap_or(path)))
            };
        }
        if self.tree.owner(head).is_some() {
            return self.check_name(head, None).map(|_| ());
        }
        match self.unit_imports().find(|(_, import)| binding(import) == head) {
            Some((imported_by, import)) => Err(not_inherited(imported_by, import)),
            None => Ok(()),
        }
    }

    /// Declared here, declared by an ancestor, or exported by an opened child.
    fn sees_unqualified(&self, owner: &str, name: &str) -> bool {
        owner == self.module_path
            || is_ancestor(owner, self.module_path)
            || (is_ancestor(self.module_path, owner)
                && self.tree.exports(&child_toward(self.module_path, owner), name))
    }

    /// `name` reached through an import of the unit's own module `path`.
    fn visible_through(&self, path: &str, name: &str) -> bool {
        self.tree.exports(path, name)
            || (self.tree.declares(path, name)
                && (path == self.module_path || is_ancestor(path, self.module_path)))
    }

    /// `ancestor::name` where `name` is already in this module's scope: the
    /// qualification through an ancestor binding discloses nothing new.
    fn qualifies_own_scope(&self, path: &str, name: &str) -> bool {
        (path == self.module_path || is_ancestor(path, self.module_path))
            && self.tree.owner(name).is_some_and(|owner| self.sees_unqualified(owner, name))
    }

    fn opens_import_of(&self, name: &str) -> bool {
        self.own_imports().any(|import| {
            self.tree.contains(&import.path)
                && (import.is_open || import.selected.iter().any(|item| item == name))
                && self.visible_through(&import.path, name)
        })
    }

    fn unqualified_violation(&self, owner: &str) -> ScopeViolation {
        if is_ancestor(self.module_path, owner) {
            ScopeViolation::PrivateToChild { declared_in: owner.to_owned() }
        } else {
            ScopeViolation::NotInScope { declared_in: owner.to_owned() }
        }
    }

    fn import_supplies(&self, import: &ImportDecl, name: &str) -> bool {
        if self.tree.contains(&import.path) {
            return false;
        }
        if import.selected.iter().any(|item| item == name) {
            return true;
        }
        import.is_open
            && self
                .unit_exports
                .get(import.path.as_str())
                .is_some_and(|exports| exports.symbols.iter().any(|symbol| symbol.name == name))
    }

    fn own_imports(&self) -> impl Iterator<Item = &ImportDecl> {
        self.tree.module(self.module_path).into_iter().flat_map(|module| module.imports.iter())
    }

    fn unit_imports(&self) -> impl Iterator<Item = (&str, &ImportDecl)> {
        self.tree.modules().flat_map(|(path, module)| {
            module.imports.iter().map(move |import| (path.as_str(), import))
        })
    }
}

fn not_inherited(imported_by: &str, import: &ImportDecl) -> ScopeViolation {
    ScopeViolation::ImportNotInherited {
        imported_by: imported_by.to_owned(),
        imported: import.path.clone(),
    }
}

pub(super) fn binding(import: &ImportDecl) -> &str {
    import
        .alias
        .as_deref()
        .or_else(|| import.path.rsplit("::").next())
        .unwrap_or(import.path.as_str())
}
