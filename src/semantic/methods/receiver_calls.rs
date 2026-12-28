use crate::ast::{Argument, DeclarationId, DispatchMode, Expr, Role, RoleId, RoleMethod, TypeName};
use crate::lexer::SourceSpan;

use super::super::analyzer::{Analyzer, JudgedNode};
use super::super::calls::VerbSignature;
use super::super::errors::{SemanticError, SemanticErrorKind};
use super::super::expression_types::Handed;
use super::super::model::{ReceiverCallFact, ReceiverCallTarget, VerbBody, VerbReceiverCall};
use crate::semantic::resolutions::{CallableId, Callee, MethodId, NamedCallee};
use crate::semantic::types::canonical_type_name;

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

/// The role method that a call resolved to, as the visit of the call takes it.
pub(in crate::semantic) struct RoleMethodCall {
    pub(in crate::semantic) target: ReceiverCallTarget,
    /// Whether the receiver, the first argument, is judged already: its judgement found the method.
    pub(in crate::semantic) receiver_judged: bool,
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
        call: JudgedNode,
    ) -> Option<Result<Handed, SemanticError>> {
        match self.resolve_receiver_method(callee, arguments, call.span) {
            Ok(Some(method)) => {
                Some(self.visit_method_call(callee, arguments, call, method, false))
            }
            Ok(None) => {
                let methods = self.methods_without_offer(callee, arguments);
                if !methods.is_empty() {
                    return Some(
                        self.visit_judged_receiver_call(callee, arguments, call, &methods),
                    );
                }
                self.record_verb_receiver_call(callee, arguments, call.span);
                None
            }
            Err(error) => Some(Err(error)),
        }
    }

    /// Analyses the call of one of the role `methods` named `callee` when the receiver, the first
    /// of `arguments`, offers no type: the receiver is judged first, while the call lends its
    /// `ins` arguments, and the method is searched by the record of the receiver.
    /// REQ-TYPE-0084, REQ-VIEW-0046
    fn visit_judged_receiver_call(
        &mut self,
        callee: &str,
        arguments: &[Argument],
        call: JudgedNode,
        methods: &[VerbSignature],
    ) -> Result<Handed, SemanticError> {
        let lends = |argument: &&Argument| match &argument.role {
            Some(role) => *role == Role::Ins,
            None => methods.iter().any(|method| {
                let mut parameters = method.params.iter();
                parameters.any(|(name, role, _)| {
                    *role == Role::Ins && argument.name.as_ref() == Some(name)
                })
            }),
        };
        let enclosing = self.begin_pending_loans(arguments[1..].iter().filter(lends))?;
        let receiver = &arguments[0].expression;
        let judged = self
            .with_used_values(|analyzer| analyzer.visit_expression_with_expected(receiver, None));
        self.end_pending_call_loans(enclosing);
        judged?;
        match self.resolve_receiver_method(callee, arguments, call.span)? {
            Some(method) => self.visit_method_call(callee, arguments, call, method, true),
            None => self.visit_unknown_call(callee.to_owned(), &arguments[1..], call.span),
        }
    }

    /// The signatures of the role methods named `callee` when only a judgement finds the type of
    /// the receiver: the receiver in `arguments` offers none, and no verb has the name.
    /// REQ-TYPE-0084
    pub(in crate::semantic) fn methods_without_offer(
        &self,
        callee: &str,
        arguments: &[Argument],
    ) -> Vec<VerbSignature> {
        let receiver = named_receiver(callee, arguments)
            .filter(|receiver| self.offered(receiver).is_none())
            .filter(|_| !self.signatures.contains_key(callee));
        if receiver.is_none() {
            return Vec::new();
        }
        let methods = self.role_types.keys().filter_map(|role| self.role_method(role, callee));
        methods.map(|method| super::super::dynamic::role_method_signature(&method)).collect()
    }

    /// Analyses the call of `method`. `receiver_judged` says that the receiver was judged to find
    /// the method.
    fn visit_method_call(
        &mut self,
        callee: &str,
        arguments: &[Argument],
        call: JudgedNode,
        method: ReceiverMethod,
        receiver_judged: bool,
    ) -> Result<Handed, SemanticError> {
        self.record_receiver_call(callee, call.span, &method);
        match &method.kind {
            ReceiverMethodKind::Performed { target, role, .. } => {
                self.mark_reachable_performance(target, callee, role);
            }
            ReceiverMethodKind::Dynamic { role } => {
                self.mark_dynamic_role_performances(role, callee);
            }
            ReceiverMethodKind::Bound { .. } => {}
        }
        let called = RoleMethodCall { target: receiver_call_target(&method.kind), receiver_judged };
        let named = NamedCallee {
            callee: self.named_method(callee, &method.kind),
            signature: method.signature,
            role_method: Some(called),
        };
        self.visit_call_of(callee, arguments, call, &named)
    }

    /// REQ-CG-0091: the method `name` that a call resolved to as `kind` says. `None` when no
    /// declaration was found for the role or for the type.
    fn named_method(&self, name: &str, kind: &ReceiverMethodKind) -> Option<Callee> {
        let role = self.role_types.get(kind.role())?.identity.and_then(RoleId::declared)?;
        let method = MethodId { role, name: name.to_owned() };
        Some(match kind {
            ReceiverMethodKind::Performed { type_name, .. } => {
                let target = self.performer(type_name)?;
                Callee::Callable(CallableId::Performed { method, target })
            }
            ReceiverMethodKind::Bound { type_name, .. } => {
                Callee::Bound { method, parameter: type_name.resolved? }
            }
            ReceiverMethodKind::Dynamic { .. } => Callee::Dynamic { method },
        })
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
        let Some(receiver) = named_receiver(callee, arguments) else { return Ok(None) };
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
    /// as its `self` (`E1037`). REQ-TYPE-0012: how the receiver is held takes no part in the search;
    /// a `T` that is `abs Page` performs what `Page` performs.
    fn receiver_type(&self, callee: &str, receiver: &Expr) -> Option<TypeName> {
        let type_name = TypeName { reference_role: None, ..self.offered_type(receiver)? };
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
        let performer = self.performer(type_name);
        let performed = performer
            .and_then(|performer| self.performance_methods.get(&(performer, callee.to_owned())));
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
        let takes_verb = named_receiver(callee, arguments)
            .and_then(|receiver| self.receiver_type(callee, receiver))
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

/// The receiver of the call `callee(self: ROLE x, ...)`; `None` for a call that names no receiver
/// and for a name that is qualified or has type arguments.
/// REQ-TYPE-0012
fn named_receiver<'c>(callee: &str, arguments: &'c [Argument]) -> Option<&'c Expr> {
    let receiver = arguments.first().filter(|argument| argument.name.as_deref() == Some("self"))?;
    let written_alone = !callee.contains("::") && !callee.contains('[');
    written_alone.then_some(&receiver.expression)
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
