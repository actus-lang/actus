//! What a call names, found from its form and from the type that its receiver offers, before one
//! of its arguments is judged. The judgement of the call, the inference of type arguments and the
//! type that a call expects of an argument all ask here, so they find one callee.

use std::collections::BTreeMap;

use crate::ast::{Argument, Expr, IntrinsicKind, TypeName, lookup_call_intrinsic};
use crate::lexer::SourceSpan;

use super::VerbSignature;
use super::signatures;
use crate::semantic::analyzer::{Analyzer, JudgedNode};
use crate::semantic::errors::{SemanticError, SemanticErrorKind};
use crate::semantic::methods::{NamedByReceiver, ReceiverMethod, named_receiver};
use crate::semantic::resolutions::Callee;

/// What the form of a call names.
/// REQ-CG-0095
pub(in crate::semantic) enum NamedByForm {
    /// The method of a role that the type of the receiver performs, bounds or is `dynamic` of.
    Method(Box<ReceiverMethod>),
    /// One of these methods of a role: the receiver offers no type before it is judged.
    MethodOfJudged(Vec<VerbSignature>),
    /// An action of the language.
    Action(FormAction),
    /// A verb, with its type arguments when the call writes them. `takes_receiver` says that the
    /// call has a receiver and that the verb takes its type.
    Verb { name: String, written: Option<TypeName>, takes_receiver: bool },
    /// Nothing: no verb and no action has this name.
    Unknown(String),
}

/// An action of the language, as the form of a call tells it.
#[derive(Clone, Copy, Eq, PartialEq)]
pub(in crate::semantic) enum FormAction {
    Flush,
    Place,
    RawSlice,
    MakeArena,
    MakeArray,
    Intrinsic(IntrinsicKind),
}

/// The types that a call writes: the constructed type of `Array[..]()` and `Arena[..]()`, or the
/// type arguments of a generic verb.
#[derive(Clone, Copy)]
pub(in crate::semantic) struct WrittenTypes<'c> {
    resolved: Option<&'c TypeName>,
    pub(in crate::semantic) arguments: &'c [TypeName],
}

impl WrittenTypes<'_> {
    fn are_none(self) -> bool {
        self.resolved.is_none() && self.arguments.is_empty()
    }

    /// The type that a constructor of the language makes.
    pub(in crate::semantic) fn made(&self) -> &TypeName {
        self.resolved
            .expect("internal compiler error: a constructor reached the analysis unresolved")
    }

    /// The verb `callee` with the types that the call writes for its type parameters, when it
    /// writes any.
    fn application(self, callee: &str, span: SourceSpan) -> Option<TypeName> {
        let applied = || {
            TypeName::unresolved(
                callee.split_once('[').map_or(callee, |(base, _)| base),
                self.arguments.to_vec(),
                None,
                crate::semantic::generics::type_arguments_span(self.arguments, span),
            )
        };
        self.resolved.cloned().or_else(|| (!self.arguments.is_empty()).then(applied))
    }
}

/// The verb or the method that a call which is not judged yet names.
struct OfferedCallee<'a> {
    signature: std::borrow::Cow<'a, VerbSignature>,
    /// The type arguments that the call writes.
    written: Option<Vec<TypeName>>,
}

impl Analyzer {
    /// What the call `call` names. `receiver` is the participant whose type is searched for a
    /// method of a role: the argument for `self` of a call that writes no types, which a method
    /// does not have.
    ///
    /// REQ-TYPE-0012: a call that names its receiver is a call of a method of a role whenever a
    /// method takes the type of the receiver, whatever the name of the method means elsewhere.
    /// REQ-CG-0095, REQ-MOD-0026
    pub(in crate::semantic) fn resolve_callee(
        &self,
        call: &Expr,
        receiver: Option<&Expr>,
    ) -> Result<NamedByForm, SemanticError> {
        let (callee, arguments, types, span) = call_parts(call);
        let node = JudgedNode::of(call);
        let by_receiver = receiver.map(|receiver| self.resolve_receiver(callee, receiver, node));
        let takes_receiver = match by_receiver.transpose()? {
            Some(NamedByReceiver::Method(method)) => return Ok(NamedByForm::Method(method)),
            Some(NamedByReceiver::MethodOfJudged(methods)) => {
                return Ok(NamedByForm::MethodOfJudged(methods));
            }
            Some(NamedByReceiver::Verb) => true,
            Some(NamedByReceiver::Nothing) | None => false,
        };
        if let Some(action) = self.action_of_form(callee, arguments) {
            return Ok(NamedByForm::Action(action));
        }
        let written = types.application(callee, span);
        let name = written.as_ref().map_or(callee, |application| &application.name).to_owned();
        match self.signatures.contains_key(&name) {
            true => Ok(NamedByForm::Verb { name, written, takes_receiver }),
            // No other module has a verb at the path, so its arguments say nothing more.
            false if name.contains("::") => {
                Err(SemanticError { kind: SemanticErrorKind::UnknownVerb { name }, span })
            }
            false => Ok(NamedByForm::Unknown(name)),
        }
    }

    /// The action of the language that a call of `callee` names. A verb in scope with the name of
    /// an intrinsic keeps precedence, except over the forms of `copy` and of the console that no
    /// verb declares.
    /// REQ-OWN-0081, REQ-TYPE-0008
    fn action_of_form(&self, callee: &str, arguments: &[Argument]) -> Option<FormAction> {
        if self.is_built_in_copy(callee, arguments) {
            return Some(FormAction::Intrinsic(IntrinsicKind::Copy));
        }
        if crate::ast::is_flush_call(callee, arguments) {
            return Some(FormAction::Flush);
        }
        if callee.starts_with("Arena[") {
            return Some(FormAction::MakeArena);
        }
        if callee.starts_with("Array[") {
            return Some(FormAction::MakeArray);
        }
        let in_scope = self.signatures.contains_key(callee);
        if in_scope && !self.is_built_in_console_call(callee, arguments) {
            return None;
        }
        match callee {
            "place" => Some(FormAction::Place),
            "raw_slice" => Some(FormAction::RawSlice),
            _ => lookup_call_intrinsic(callee).map(FormAction::Intrinsic),
        }
    }

    /// The type of what `call`, which is not judged yet, gives; `None` for an action of the
    /// language and for a call that leaves a type argument or its callee open.
    /// REQ-TYPE-0047, REQ-TYPE-0084
    pub(in crate::semantic) fn called_type(&self, call: &Expr) -> Option<TypeName> {
        let called = self.offered_callee(call)?;
        let (_, arguments, ..) = call_parts(call);
        self.returned_type(&called.signature, called.written.as_deref(), arguments)
    }

    /// The type that `call`, which is not judged yet, expects of each of its arguments, in the
    /// order they are written: the one that the parameter has in the callee that the call takes,
    /// with the type arguments that the call writes, or that its arguments and `place`, the type
    /// expected of its result, give. `None` for an argument whose type the call leaves open.
    /// REQ-TYPE-0079, REQ-TYPE-0084
    pub(in crate::semantic) fn expected_arguments(
        &self,
        call: &Expr,
        place: &dyn Fn() -> Option<TypeName>,
    ) -> Option<Vec<Option<TypeName>>> {
        let OfferedCallee { signature, written } = self.offered_callee(call)?;
        let (callee, arguments, _, span) = call_parts(call);
        let places = self.bind_arguments(callee, &signature, arguments, span).ok()?;
        let given = match signature.generic_parameters.is_empty() {
            true => BTreeMap::new(),
            false => {
                let place = place();
                self.given_type_arguments(&signature, written.as_deref(), arguments, place.as_ref())
            }
        };
        let expected = |place: usize| signature.settled_type(&signature.params[place].2, &given);
        Some(places.into_iter().map(expected).collect())
    }

    /// The verb or the method that `call`, which is not judged yet, names. A written `copy` as the
    /// receiver has the type of the participant that it copies, and offers none before it is
    /// judged. `None` for an action of the language, and for a call whose callee only a judgement
    /// tells.
    /// REQ-TYPE-0084, REQ-CG-0095
    fn offered_callee(&self, call: &Expr) -> Option<OfferedCallee<'_>> {
        let receiver = written_receiver(call).map(|receiver| self.copied_participant(receiver));
        match self.resolve_callee(call, receiver).ok()? {
            NamedByForm::Method(method) => {
                let (callee, ..) = call_parts(call);
                self.note_offered_callee(call.id(), self.named_method(callee, &method));
                let signature = std::borrow::Cow::Owned(method.into_signature());
                Some(OfferedCallee { signature, written: None })
            }
            NamedByForm::Verb { name, written, .. } => {
                let signature = &self.signatures[&name];
                self.note_offered_callee(call.id(), Callee::of_verb(signature, Vec::new()));
                let written = written.map(|application| application.arguments);
                Some(OfferedCallee { signature: std::borrow::Cow::Borrowed(signature), written })
            }
            NamedByForm::MethodOfJudged(_) | NamedByForm::Action(_) | NamedByForm::Unknown(_) => {
                None
            }
        }
    }

    /// Whether `call`, which is not judged yet, names an action that gives a new value which nobody
    /// holds: a written `copy` or an array.
    /// REQ-OWN-0038
    pub(in crate::semantic) fn offers_new_value(&self, call: &Expr) -> bool {
        let named = self.resolve_callee(call, written_receiver(call));
        let copies = FormAction::Intrinsic(IntrinsicKind::Copy);
        let makes = |action: FormAction| action == copies || action == FormAction::MakeArray;
        matches!(named, Ok(NamedByForm::Action(action)) if makes(action))
    }

    /// `participant`, or the participant that it copies.
    fn copied_participant<'e>(&self, participant: &'e Expr) -> &'e Expr {
        match participant.ungrouped() {
            Expr::Call { callee, arguments, .. } if self.is_built_in_copy(callee, arguments) => {
                &arguments[0].expression
            }
            _ => participant,
        }
    }

    /// REQ-TYPE-0008: a local `copy` declaration keeps precedence. REQ-TYPE-0009: a one-argument
    /// `value` call resolves to the intrinsic when no local declaration shadows it.
    fn is_built_in_copy(&self, callee: &str, arguments: &[Argument]) -> bool {
        if callee != "copy" || arguments.len() != 1 || arguments[0].name.as_deref() != Some("value")
        {
            return false;
        }
        if !self.local_signatures.contains(callee) {
            return true;
        }
        self.signatures
            .get(callee)
            .is_none_or(|signature| signature.params.len() != 1 || signature.params[0].0 != "value")
    }

    /// Whether a console call (`print`, `eprint`, `println` or `eprintln`) is the
    /// built-in intrinsic: it uses a label of the built-in form, and no verb in
    /// scope names all of its labels.
    fn is_built_in_console_call(&self, callee: &str, arguments: &[Argument]) -> bool {
        is_console_name(callee)
            && print_uses_label(arguments)
            && !signatures::has_matching_named_signature(self.signatures.get(callee), arguments)
    }
}

/// The callee as `call` writes it, its arguments, the types that it writes and its place.
pub(in crate::semantic) fn call_parts(
    call: &Expr,
) -> (&str, &[Argument], WrittenTypes<'_>, SourceSpan) {
    let Expr::Call { callee, resolved_type, generic_arguments, arguments, span, .. } = call else {
        unreachable!("an expression that is not a call was asked what it calls")
    };
    let types = WrittenTypes { resolved: resolved_type.as_ref(), arguments: generic_arguments };
    (callee, arguments, types, *span)
}

/// The receiver that `call` writes for `self`; none for a call that writes types, which no method of
/// a role has.
pub(in crate::semantic) fn written_receiver(call: &Expr) -> Option<&Expr> {
    let (callee, arguments, types, _) = call_parts(call);
    if types.are_none() { named_receiver(callee, arguments) } else { None }
}

/// Whether `callee` is one of the four console names: `print`, `eprint`,
/// `println` and `eprintln`.
fn is_console_name(callee: &str) -> bool {
    matches!(callee, "print" | "eprint" | "println" | "eprintln")
}

/// Whether a console call (`print`, `eprint`, `println` or `eprintln`) uses a label of the built-in form, such
/// as `string:` or `format:`; such a call is built in unless a verb in scope
/// names all of its labels.
pub(crate) fn print_uses_label(arguments: &[Argument]) -> bool {
    arguments.iter().any(|argument| {
        matches!(
            argument.name.as_deref(),
            Some("value")
                | Some("format")
                | Some("string")
                | Some("int")
                | Some("byte")
                | Some("bool")
                | Some("buffer")
        )
    })
}
