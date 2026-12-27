use std::collections::BTreeMap;

use crate::ast::{Argument, Expr, IntrinsicVerb, TypeName};
use crate::lexer::SourceSpan;

use super::analyzer::{Analyzer, JudgedNode};
use super::errors::{SemanticError, SemanticErrorKind};
use super::signatures;
use crate::semantic::expression_types::{Handed, NodeYield};

impl Analyzer {
    /// Analyses the call `expression`, then ends the views of the temporaries
    /// that it consumed when its result cannot hold them (REQ-VIEW-0099). REQ-CG-0079: the record
    /// of the call says what its result is.
    pub(in crate::semantic) fn visit_call_expression(
        &mut self,
        expression: &Expr,
    ) -> Result<(), SemanticError> {
        let Expr::Call { callee, resolved_type, generic_arguments, arguments, .. } = expression
        else {
            unreachable!("the call visitor received an expression that is not a call")
        };
        let mark = self.next_borrow_id;
        let handed = self.visit_call_form(
            callee,
            arguments,
            resolved_type.as_ref(),
            generic_arguments,
            JudgedNode::of(expression),
        )?;
        self.record_call(expression, handed);
        self.end_views_of_consumed_temporaries(expression, mark);
        Ok(())
    }

    /// Judges the call of `callee` by the action that its form names and gives what that action
    /// hands over.
    /// REQ-CG-0080
    fn visit_call_form(
        &mut self,
        callee: &str,
        arguments: &[Argument],
        resolved_type: Option<&TypeName>,
        generic_arguments: &[TypeName],
        call: JudgedNode,
    ) -> Result<Handed, SemanticError> {
        let span = call.span;
        if self.should_use_scalar_copy_intrinsic(callee, arguments)
            && let Some(copied) = self.visit_intrinsic_call("copy", arguments, span)?
        {
            return Ok(copied);
        }
        if self.is_built_in_console_call(callee, arguments) {
            self.with_used_values(|analyzer| analyzer.validate_print(callee, arguments, span))?;
            return Ok(Some(NodeYield::Nothing));
        }
        if crate::ast::is_flush_call(callee, arguments) {
            self.reject_output_call_value(callee, span)?;
            return Ok(Some(NodeYield::Nothing));
        }
        if resolved_type.is_none()
            && generic_arguments.is_empty()
            && let Some(result) = self.visit_receiver_call(callee, arguments, call)
        {
            return result;
        }
        let intrinsic = self.with_used_values(|analyzer| {
            match analyzer.visit_explicit_intrinsic_form(callee, arguments, call) {
                Some(result) => result.map(Some),
                None => analyzer.visit_special_call(
                    callee,
                    arguments,
                    resolved_type,
                    generic_arguments,
                    span,
                ),
            }
        })?;
        match intrinsic {
            Some(handed) => Ok(handed),
            None => {
                self.visit_regular_call(callee, arguments, resolved_type, generic_arguments, call)
            }
        }
    }

    /// Runs `visit`, the visit of an action of the language, whose arguments are used also when a
    /// statement discards what the action gives.
    /// REQ-TYPE-0019
    pub(in crate::semantic) fn with_used_values<T>(
        &mut self,
        visit: impl FnOnce(&mut Self) -> Result<T, SemanticError>,
    ) -> Result<T, SemanticError> {
        let discarded = std::mem::replace(&mut self.discarded_expression, false);
        let result = visit(self);
        self.discarded_expression = discarded;
        result
    }

    /// Whether a console call (`print`, `eprint`, `println` or `eprintln`) is the
    /// built-in intrinsic: it uses a label of the built-in form, and no verb in
    /// scope names all of its labels.
    pub(in crate::semantic) fn is_built_in_console_call(
        &self,
        callee: &str,
        arguments: &[Argument],
    ) -> bool {
        is_console_name(callee)
            && print_uses_label(arguments)
            && !signatures::has_matching_named_signature(self.signatures.get(callee), arguments)
    }

    fn visit_regular_call(
        &mut self,
        callee: &str,
        arguments: &[Argument],
        resolved_type: Option<&TypeName>,
        generic_arguments: &[TypeName],
        call: JudgedNode,
    ) -> Result<Handed, SemanticError> {
        let span = call.span;
        let mut explicit_type_application =
            written_type_application(callee, resolved_type, generic_arguments, span);
        let written_name = explicit_type_application.as_ref().map(|type_name| &*type_name.name);
        let lookup_name = self.qualified_call_lookup_name(written_name.unwrap_or(callee), span)?;
        let Some(mut signature) = self.signatures.get(&lookup_name).cloned() else {
            return self.visit_unknown_call(lookup_name, arguments, span);
        };
        let declared = signature.clone();
        if !signature.generic_parameters.is_empty() {
            if let Some(type_name) = explicit_type_application.as_mut() {
                resolve_generic_call_types(type_name, &signature, &lookup_name);
            }
            signature = self.instantiate_generic_signature(
                &lookup_name,
                &signature,
                arguments,
                explicit_type_application.as_ref().map(|type_name| type_name.arguments.as_slice()),
                span,
            )?;
        } else if let Some(type_name) = explicit_type_application {
            return Err(SemanticError {
                kind: SemanticErrorKind::GenericArityMismatch {
                    name: lookup_name,
                    expected: 0,
                    found: type_name.arguments.len(),
                },
                span: type_name.span,
            });
        }
        match signature.intrinsic {
            None => {
                let handed = self.visit_call_with_signature(
                    &lookup_name,
                    arguments,
                    call,
                    &signature,
                    None,
                )?;
                self.reject_generic_arena_loan(&lookup_name, &declared, arguments)?;
                self.record_views_left_by(&declared, arguments)?;
                Ok(handed)
            }
            Some(IntrinsicVerb::Box) => {
                self.visit_box_call(&lookup_name, arguments, call, &signature)
            }
        }
    }

    /// Judges the arguments of a call of `name`, which no verb has, before it is rejected.
    pub(in crate::semantic) fn visit_unknown_call(
        &mut self,
        name: String,
        arguments: &[Argument],
        span: SourceSpan,
    ) -> Result<Handed, SemanticError> {
        for argument in arguments {
            self.visit_expression(&argument.expression)?;
        }
        Err(SemanticError { kind: SemanticErrorKind::UnknownVerb { name }, span })
    }

    /// The type of the value that `call`, a call of a verb that is not judged yet, gives.
    /// REQ-TYPE-0047
    pub(in crate::semantic) fn called_type(&self, call: &Expr) -> Option<TypeName> {
        let Expr::Call { callee, resolved_type, generic_arguments, arguments, span, .. } = call
        else {
            return None;
        };
        let mut written =
            written_type_application(callee, resolved_type.as_ref(), generic_arguments, *span);
        let spelled = written.as_ref().map_or(callee.as_str(), |type_name| &type_name.name);
        let name = self.call_signature_name(spelled)?;
        let signature = self.signatures.get(&name)?;
        if let Some(type_name) = written.as_mut() {
            resolve_generic_call_types(type_name, signature, &name);
        }
        let written = written.as_ref().map(|type_name| type_name.arguments.as_slice());
        self.returned_type(signature, written, arguments)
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
        let Expr::Call { callee, resolved_type, generic_arguments, arguments, span, .. } = call
        else {
            return None;
        };
        let written =
            written_type_application(callee, resolved_type.as_ref(), generic_arguments, *span);
        let methods = arguments.first().filter(|_| written.is_none());
        let receiver = methods.map(|receiver| self.copied_participant(receiver));
        let method = receiver.and_then(|receiver| {
            self.receiver_method_signature(callee, std::slice::from_ref(&receiver), *span)
        });
        if let Some(method) = method {
            return self.expected_by(&method, None, call, place);
        }
        let spelled = written.as_ref().map_or(callee.as_str(), |type_name| &type_name.name);
        let signature = self.signatures.get(&self.call_signature_name(spelled)?)?;
        let written = written.as_ref().map(|type_name| type_name.arguments.as_slice());
        self.expected_by(signature, written, call, place)
    }

    /// `argument`, or the participant that it copies: a written `copy` has the type of what it
    /// copies, and offers none before it is judged.
    fn copied_participant(&self, argument: &Argument) -> Argument {
        let copied = match argument.expression.ungrouped() {
            Expr::Call { callee, arguments, .. }
                if self.should_use_scalar_copy_intrinsic(callee, arguments) =>
            {
                &arguments[0].expression
            }
            other => other,
        };
        Argument { expression: copied.clone(), ..argument.clone() }
    }

    /// What `signature`, with the type arguments `written` or the ones that `call` gives, expects
    /// of the arguments of `call`.
    fn expected_by(
        &self,
        signature: &super::VerbSignature,
        written: Option<&[TypeName]>,
        call: &Expr,
        place: &dyn Fn() -> Option<TypeName>,
    ) -> Option<Vec<Option<TypeName>>> {
        let Expr::Call { callee, arguments, span, .. } = call else { return None };
        let places = self.bind_arguments(callee, signature, arguments, *span).ok()?;
        let given = match signature.generic_parameters.is_empty() {
            true => BTreeMap::new(),
            false => self.given_type_arguments(signature, written, arguments, place().as_ref()),
        };
        let expected = |place: usize| signature.settled_type(&signature.params[place].2, &given);
        Some(places.into_iter().map(expected).collect())
    }

    /// REQ-TYPE-0008: a local `copy` declaration keeps precedence. REQ-TYPE-0009: a one-argument
    /// `value` call resolves to the intrinsic when no local declaration shadows it.
    pub(in crate::semantic) fn should_use_scalar_copy_intrinsic(
        &self,
        callee: &str,
        arguments: &[Argument],
    ) -> bool {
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
}

/// Whether `callee` is one of the four console names: `print`, `eprint`,
/// `println` and `eprintln`.
pub(crate) fn is_console_name(callee: &str) -> bool {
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

/// Says what each name of the type application `type_name` of a call of `signature` names, when
/// nothing has said so yet.
/// REQ-CG-0049: such a name is the builtin type of that name when the one list of the builtin
/// names has it ([`TypeName::or_builtin_by_name`]), and otherwise a type parameter of the verb
/// when the verb declares it.
fn resolve_generic_call_types(
    type_name: &mut TypeName,
    signature: &super::VerbSignature,
    lookup_name: &str,
) {
    for argument in &mut type_name.arguments {
        resolve_generic_call_types(argument, signature, lookup_name);
    }
    *type_name = type_name.clone().or_builtin_by_name();
    if type_name.resolved.is_none()
        && signature.generic_parameters.iter().any(|parameter| parameter.name == type_name.name)
    {
        *type_name = TypeName::resolved(
            crate::ast::DeclarationIdentity::generic_parameter(lookup_name, type_name.name.clone()),
            type_name.name.clone(),
            type_name.arguments.clone(),
            type_name.reference_role.clone(),
            type_name.span,
        );
    }
}

/// The callee with the types that the call writes for its type parameters, when it writes any.
fn written_type_application(
    callee: &str,
    resolved_type: Option<&TypeName>,
    generic_arguments: &[TypeName],
    span: SourceSpan,
) -> Option<TypeName> {
    resolved_type.cloned().or_else(|| {
        (!generic_arguments.is_empty()).then(|| {
            TypeName::unresolved(
                callee.split_once('[').map_or(callee, |(base, _)| base),
                generic_arguments.to_vec(),
                None,
                crate::semantic::generics::type_arguments_span(generic_arguments, span),
            )
        })
    })
}
