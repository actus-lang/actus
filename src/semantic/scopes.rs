use crate::ast::{BindingOrigin, BuiltinType, Expr, Role};
use crate::lexer::SourceSpan;

use super::analyzer::{Analyzer, BranchTail, ScopeFrame, expression_span};
use super::errors::{ConstantError, SemanticError, SemanticErrorKind};
use super::history::{OwnershipCause, OwnershipEventKind, Transition, end_of};
use super::model::Binding;
use super::state::{AccessState, OwnershipState};

impl Analyzer {
    /// REQ-MOD-0030: the name of a binding is no constant's.
    pub(super) fn bind(
        &mut self,
        role: Role,
        name: String,
        ty: Option<BuiltinType>,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        if self.scopes.last().expect("binding requires a scope").bindings.contains_key(&name) {
            return Err(SemanticError { kind: SemanticErrorKind::DuplicateBinding { name }, span });
        }
        if self.is_constant_name(&name) || self.is_const_generic_parameter(&name) {
            let kind = SemanticErrorKind::Constant(ConstantError::NameTaken { name });
            return Err(SemanticError { kind, span });
        }
        if self.scopes.iter().rev().skip(1).any(|scope| scope.bindings.contains_key(&name)) {
            return Err(SemanticError { kind: SemanticErrorKind::ShadowedBinding { name }, span });
        }
        let index = self.model.bindings.len();
        let scope_depth = self.scopes.len();
        self.model.bindings.push(Binding {
            origin: BindingOrigin::Written,
            name: name.clone(),
            role,
            ty,
            span,
            ownership: OwnershipState::Active,
            access: AccessState::Mutable,
        });
        self.scopes.last_mut().expect("binding requires a scope").declaration_indices.push(index);
        self.scopes.last_mut().expect("binding requires a scope").bindings.insert(name, index);
        self.binding_scope_depth.insert(index, scope_depth);
        Ok(())
    }

    /// Whether the analysis declared the binding `index`, for a part of a statement.
    pub(super) fn binding_is_generated(&self, index: usize) -> bool {
        self.model.bindings[index].origin == BindingOrigin::Analysis
    }

    /// The binding `index` as a message names it: its name, or for a binding that the analysis
    /// made, what the program wrote in its place.
    /// REQ-DIAG-0030
    pub(in crate::semantic) fn written_name(&self, index: usize) -> String {
        match self.written_names.get(&index) {
            Some(written) => written.clone(),
            None => self.model.bindings[index].name.clone(),
        }
    }

    /// REQ-TYPE-0023: resolving a name is a mention of the binding, which counts as its use.
    pub(super) fn binding(&self, name: &str, span: SourceSpan) -> Result<usize, SemanticError> {
        let index = self.declared_binding(name).ok_or_else(|| SemanticError {
            kind: SemanticErrorKind::UndeclaredIdentifier { name: name.to_owned() },
            span,
        })?;
        self.used_bindings.borrow_mut().insert(index);
        Ok(index)
    }

    /// The participant that an expression names when it reads `name`: its binding, or none for a
    /// constant and a const generic parameter. Those are values that the program computed before
    /// it runs: no scope owns them, so nothing is moved, frozen or released, and every read gives
    /// the value again. A name that is none of these is undeclared. An action that moves, observes
    /// or judges what an expression names asks here, so a constant is a value for all of them.
    /// REQ-OWN-0119
    pub(super) fn participant(
        &self,
        name: &str,
        span: SourceSpan,
    ) -> Result<Option<usize>, SemanticError> {
        if self.is_constant_name(name) || self.is_const_generic_parameter(name) {
            return Ok(None);
        }
        self.binding(name, span).map(Some)
    }

    /// The binding that `name` names in the scopes that are open. Asking is
    /// no use of the binding: [`Analyzer::binding`] is the read that counts
    /// as one.
    pub(super) fn declared_binding(&self, name: &str) -> Option<usize> {
        self.scopes.iter().rev().find_map(|scope| scope.bindings.get(name).copied())
    }

    pub(super) fn enter_scope(&mut self, span: SourceSpan) {
        self.scopes.push(ScopeFrame {
            span,
            bindings: std::collections::BTreeMap::new(),
            borrow_ids: Vec::new(),
            declaration_indices: Vec::new(),
            payload_cleanup: Vec::new(),
            held_values: Vec::new(),
        });
    }

    /// Closes the scope of one branch block of an `if` (ADR-0125). The owners
    /// declared in the branch are released where the branch ends, by its own
    /// exit list, so a path that never runs the branch never releases them.
    /// Like any scope, the branch's names may be declared again outside it, so the type of the
    /// value `tail` that the branch yields is kept when it depends on one of them.
    /// REQ-OWN-0085: a binding declared in the branch ends here, and so does every view it holds.
    pub(super) fn leave_branch_scope(&mut self, tail: Option<&Expr>) {
        if let Some(tail) = tail {
            let mut names = std::collections::BTreeSet::new();
            super::written_names::expression_names(tail, &mut names);
            let frame = self.scopes.last().expect("branch scope cannot be empty");
            if names.iter().any(|name| frame.bindings.contains_key(name)) {
                let types = BranchTail {
                    name: self.expression_type_name(tail),
                    resolved: self.resolved_type_name(tail),
                    builtin: self.expression_type(tail),
                };
                let key = self.expression_cache_key(expression_span(tail));
                self.branch_tails.insert(key, types);
            }
        }
        self.leave_scope();
    }

    /// The type of `value` when it is the value of a branch that has ended.
    pub(super) fn branch_tail(&self, value: &Expr) -> Option<&BranchTail> {
        self.branch_tails.get(&self.expression_cache_key(expression_span(value)))
    }

    pub(super) fn register_payload_cleanup(
        &mut self,
        binding_index: usize,
        enum_name: String,
        variant: String,
        field: String,
    ) {
        self.scopes.last_mut().expect("payload cleanup requires a scope").payload_cleanup.push((
            binding_index,
            enum_name,
            variant,
            field,
        ));
    }

    /// REQ-VIEW-0070: a view ends with its caller scope. REQ-VIEW-0071: its owner thaws once every view ends.
    pub(super) fn leave_scope(&mut self) {
        let frame = self.scopes.pop().expect("scope stack cannot be empty");
        // A view ends with its block: the owner it froze is released by its own
        // binding index, never by name, so an owner of the same name in another
        // verb or an outer scope is not mistaken for it.
        for borrow_id in &frame.borrow_ids {
            let Some(owner_index) = self.borrow_owner_indices.get(borrow_id).copied() else {
                continue;
            };
            self.active_borrow_ids.remove(borrow_id);
            let still_borrowed = self.active_borrow_ids.iter().any(|other| {
                self.borrow_owner_indices.get(other).is_some_and(|index| *index == owner_index)
            });
            if !still_borrowed {
                self.record_access(
                    owner_index,
                    AccessState::Mutable,
                    Transition::new(
                        OwnershipEventKind::Released,
                        OwnershipCause::ViewEnded { borrow_id: *borrow_id },
                        end_of(frame.span),
                    ),
                );
            }
        }
        let plan = self.plan_scope_cleanup(self.scopes.len(), &frame);
        self.model.cleanup_plans.push(plan);
    }
}
