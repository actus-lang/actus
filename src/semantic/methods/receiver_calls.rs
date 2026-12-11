use crate::ast::{Argument, DeclarationId, DispatchMode, Expr, RoleMethod, TypeName};
use crate::lexer::SourceSpan;

use super::super::analyzer::{Analyzer, canonical_type_name};
use super::super::calls::VerbSignature;
use super::super::errors::{SemanticError, SemanticErrorKind};
use super::super::model::{ReceiverCallFact, ReceiverCallTarget, VerbBody, VerbReceiverCall};

/// The kind of role method a call `name(self: ROLE x, ...)` resolved to.
enum ReceiverMethodKind {
    /// The method of a `perform` for the type of the receiver.
    Performed { target: String, role: String, type_name: TypeName },
    /// The method of the role that bounds a generic receiver.
    Bound { role: String, type_name: TypeName },
    /// The method of the role of a `dynamic` receiver.
    Dynamic { role: String },
}

impl ReceiverMethodKind {
    fn role(&self) -> &str {
        match self {
            Self::Performed { role, .. } | Self::Bound { role, .. } | Self::Dynamic { role } => {
                role
            }
        }
    }
}

struct ReceiverMethod {
    kind: ReceiverMethodKind,
    signature: VerbSignature,
    /// What the message of E1153 names: the verb, or the role and its perform.
    description: String,
}

impl Analyzer {
    /// REQ-TYPE-0012: analyses a call `name(self: ROLE x, ...)` that resolves to
    /// a role method. The call keeps the argument and role rules of every other
    /// call; only the signature comes from the role method. `None` means the
    /// call is an ordinary call of a verb (or an unknown verb).
    pub(in crate::semantic) fn visit_receiver_call(
        &mut self,
        callee: &str,
        arguments: &[Argument],
        span: SourceSpan,
    ) -> Option<Result<(), SemanticError>> {
        let method = match self.resolve_receiver_method(callee, arguments, span) {
            Ok(Some(method)) => method,
            Ok(None) => {
                self.record_verb_receiver_call(callee, arguments, span);
                return None;
            }
            Err(error) => return Some(Err(error)),
        };
        self.record_receiver_call(callee, span, &method);
        self.receiver_call_signatures
            .insert((span.start, span.end, callee.to_owned()), method.signature.clone());
        match &method.kind {
            ReceiverMethodKind::Performed { target, role, .. } => {
                self.mark_reachable_performance(target, callee, role);
            }
            ReceiverMethodKind::Dynamic { role } => {
                self.mark_dynamic_role_performances(role, callee);
            }
            ReceiverMethodKind::Bound { .. } => {}
        }
        let target = receiver_call_target(&method.kind);
        Some(self.visit_call_with_signature(
            callee,
            arguments,
            span,
            &method.signature,
            Some(&target),
        ))
    }

    /// REQ-TYPE-0012, REQ-VIEW-0008, REQ-OWN-0011: the signature of the role
    /// method a call `name(self: ROLE x, ...)` resolves to, for a check that
    /// only reads the parameter roles (the `case` guard). `None` when the
    /// call is not a receiver call or its resolution fails; the ambiguity
    /// error belongs to the ordinary visit of the call, not to this query.
    pub(in crate::semantic) fn receiver_method_signature(
        &self,
        callee: &str,
        arguments: &[Argument],
        span: SourceSpan,
    ) -> Option<VerbSignature> {
        self.resolve_receiver_method(callee, arguments, span).ok()?.map(|method| method.signature)
    }

    /// REQ-TYPE-0012: the role method named `callee` whose `self` parameter
    /// takes the type of the `self` argument. `Ok(None)` is an ordinary call:
    /// a plain verb takes the type, or nothing does. When a plain verb and a
    /// role method, or more than one role method, take the type, the call is
    /// ambiguous and rejected with every candidate named.
    fn resolve_receiver_method(
        &self,
        callee: &str,
        arguments: &[Argument],
        span: SourceSpan,
    ) -> Result<Option<ReceiverMethod>, SemanticError> {
        if callee.contains("::") || callee.contains('[') {
            return Ok(None);
        }
        let Some(receiver_argument) =
            arguments.first().filter(|argument| argument.name.as_deref() == Some("self"))
        else {
            return Ok(None);
        };
        let receiver = &receiver_argument.expression;
        let Some(type_name) = self.receiver_type(callee, receiver) else { return Ok(None) };
        let actual = canonical_type_name(&type_name);
        let decisions = &self.receiver_decisions;
        let mut candidates = self.role_method_candidates(callee, receiver, &type_name, &actual);
        candidates.retain(|method| decisions.allows_role(callee, span, method.kind.role()));
        let plain =
            self.plain_verb_takes_type(callee, &actual) && decisions.allows_verb(callee, span);
        if plain && let Some(own) = self.signatures.get(callee).filter(|verb| !verb.external) {
            candidates.retain(|method| !self.is_foreign_role(method.kind.role(), own));
        }
        if candidates.is_empty() || (candidates.len() == 1 && !plain) {
            return Ok(candidates.pop());
        }
        let mut described = Vec::new();
        if plain {
            described.push(format!("verb `{callee}`"));
        }
        described.extend(candidates.into_iter().map(|candidate| candidate.description));
        Err(SemanticError {
            kind: SemanticErrorKind::AmbiguousReceiverCall {
                callee: callee.to_owned(),
                candidates: described,
            },
            span,
        })
    }

    /// Whether another module than the one of the verb `own` declares `role`. A module that
    /// declares a verb calls it by its name, whatever the types it uses perform elsewhere.
    /// REQ-TYPE-0051
    fn is_foreign_role(&self, role: &str, own: &VerbSignature) -> bool {
        let module = |identity: Option<DeclarationId>| identity?.identity().declared_module();
        let declared = self.role_types.get(role).and_then(|role| module(role.identity));
        declared.is_some() && declared != module(own.identity)
    }

    /// The type a call `callee(self: ROLE receiver, ...)` is resolved by: the
    /// type of the receiver, or the type of its contents for a box that
    /// performs no role method of the name (REQ-STD-0020). No verb takes a box
    /// as its `self` (`E1037`).
    fn receiver_type(&self, callee: &str, receiver: &Expr) -> Option<TypeName> {
        let type_name = self.resolved_type_name(receiver)?;
        if type_name.boxed_contents().is_none() {
            return Some(type_name);
        }
        let actual = canonical_type_name(&type_name);
        let candidates = self.role_method_candidates(callee, receiver, &type_name, &actual);
        Some(if candidates.is_empty() { self.contents_type(type_name) } else { type_name })
    }

    fn role_method_candidates(
        &self,
        callee: &str,
        receiver: &Expr,
        type_name: &TypeName,
        actual: &str,
    ) -> Vec<ReceiverMethod> {
        if let Some(role) = self.dynamic_role_for_expression(receiver) {
            return self
                .role_method(&role, callee)
                .map(|method| ReceiverMethod {
                    description: format!("role `{role}` of the `dynamic` receiver"),
                    kind: ReceiverMethodKind::Dynamic { role },
                    signature: receiver_signature(&method, type_name),
                })
                .into_iter()
                .collect();
        }
        if let Some(bounds) = self.generic_bounds.get(actual) {
            return bounds
                .iter()
                .filter_map(|role| Some((role, self.role_method(role, callee)?)))
                .map(|(role, method)| ReceiverMethod {
                    description: format!("role `{role}` that bounds `{actual}`"),
                    kind: ReceiverMethodKind::Bound {
                        role: role.clone(),
                        type_name: type_name.clone(),
                    },
                    signature: receiver_signature(&method, type_name),
                })
                .collect();
        }
        self.performed_method_candidates(callee, actual, type_name)
    }

    /// One candidate per role that the type performs and that declares the
    /// method, or the performed method alone when no role declares it.
    fn performed_method_candidates(
        &self,
        callee: &str,
        actual: &str,
        type_name: &TypeName,
    ) -> Vec<ReceiverMethod> {
        let performed = self.performance_methods.get(&(actual.to_owned(), callee.to_owned()));
        let declared = performed.into_iter().flatten().filter(|(role, _)| role.as_str() != "Drop");
        let of_role = |role: &str| self.role_method(role, callee).is_some();
        let any_of_role = declared.clone().any(|(role, _)| of_role(role));
        declared
            .filter(|(role, _)| !any_of_role || of_role(role))
            .map(|(role, signature)| ReceiverMethod {
                description: format!("role `{role}` performed for `{actual}`"),
                kind: ReceiverMethodKind::Performed {
                    target: actual.to_owned(),
                    role: role.clone(),
                    type_name: type_name.clone(),
                },
                signature: signature.clone(),
            })
            .collect()
    }

    fn role_method(&self, role: &str, method: &str) -> Option<RoleMethod> {
        self.role_types
            .get(role)?
            .methods
            .iter()
            .find(|candidate| candidate.name == method)
            .cloned()
    }

    fn plain_verb_takes_type(&self, callee: &str, actual: &str) -> bool {
        self.signatures.get(callee).is_some_and(|signature| {
            signature.params.first().is_some_and(|(name, _, type_name)| {
                name == "self" && canonical_type_name(type_name) == actual
            })
        })
    }

    /// REQ-TYPE-0012, REQ-MOD-0004: remembers an unqualified call
    /// `name(self: ROLE x, ...)` that no role method answers and that resolves
    /// to the plain verb `name` because its `self` parameter takes the type of
    /// `x`, so the scope check of the calling module knows that the call names
    /// that verb and is not a role dispatch.
    fn record_verb_receiver_call(
        &mut self,
        callee: &str,
        arguments: &[Argument],
        span: SourceSpan,
    ) {
        if callee.contains("::") || callee.contains('[') {
            return;
        }
        let takes_verb = arguments
            .first()
            .filter(|argument| argument.name.as_deref() == Some("self"))
            .and_then(|receiver| self.receiver_type(callee, &receiver.expression))
            .is_some_and(|type_name| {
                self.plain_verb_takes_type(callee, &canonical_type_name(&type_name))
            });
        let Some(body) = self.current_body().filter(|_| takes_verb) else { return };
        let call = VerbReceiverCall { body, span, callee: callee.to_owned() };
        if !self.model.verb_receiver_calls.contains(&call) {
            self.model.verb_receiver_calls.push(call);
        }
    }

    fn record_receiver_call(&mut self, callee: &str, span: SourceSpan, method: &ReceiverMethod) {
        let Some(body) = self.current_body() else { return };
        let fact = ReceiverCallFact {
            body,
            span,
            callee: callee.to_owned(),
            target: receiver_call_target(&method.kind),
            role: method.kind.role().to_owned(),
        };
        if !self.model.receiver_calls.contains(&fact) {
            self.model.receiver_calls.push(fact);
        }
    }

    /// The body that is being analysed; `None` in the initializer of a constant.
    pub(in crate::semantic) fn current_body(&self) -> Option<VerbBody> {
        let record = self.model.verb_cleanups.last()?;
        Some(VerbBody { name: record.name.clone(), span: record.span })
    }
}

/// What a call that resolved to the role method of `kind` takes, as the model
/// and the direct-recursion checks (REQ-EFF-0004) read it.
fn receiver_call_target(kind: &ReceiverMethodKind) -> ReceiverCallTarget {
    match kind {
        ReceiverMethodKind::Performed { type_name, .. } => {
            ReceiverCallTarget::Performed(type_name.clone())
        }
        ReceiverMethodKind::Bound { type_name, .. } => ReceiverCallTarget::Bound(type_name.clone()),
        ReceiverMethodKind::Dynamic { .. } => ReceiverCallTarget::Dynamic,
    }
}

/// The signature of a role method called through a receiver whose type is
/// `receiver_type`: the `self` parameter takes that type, because the role
/// writes it as `Self`.
fn receiver_signature(method: &RoleMethod, receiver_type: &TypeName) -> VerbSignature {
    let mut signature = super::super::dynamic::role_method_signature(method);
    if let Some(receiver) = signature.params.first_mut() {
        receiver.2 = receiver_type.clone();
    }
    if let Some(dispatch) = signature.dynamic_params.first_mut() {
        *dispatch = DispatchMode::Static;
    }
    signature
}
