use crate::ast::{Argument, Expr, IntrinsicVerb, TypeName};
use crate::lexer::SourceSpan;

use super::analyzer::{Analyzer, JudgedNode};
use super::callee::{FormAction, NamedByForm, call_parts, written_receiver};
use super::errors::{SemanticError, SemanticErrorKind};
use crate::semantic::expression_types::{Handed, NodeYield};
use crate::semantic::resolutions::{Callee, LanguageAction, NamedCallee};

impl Analyzer {
    /// Analyses the call `expression`, then ends the views of the temporaries
    /// that it consumed when its result cannot hold them (REQ-VIEW-0099). REQ-CG-0079: the record
    /// of the call says what its result is.
    pub(in crate::semantic) fn visit_call_expression(
        &mut self,
        expression: &Expr,
    ) -> Result<(), SemanticError> {
        let mark = self.next_borrow_id;
        let handed = self.visit_call_form(expression)?;
        self.record_call(expression, handed);
        self.end_views_of_consumed_temporaries(expression, mark);
        Ok(())
    }

    /// Judges the call `expression` by what its form names and gives what that hands over.
    /// REQ-CG-0080
    fn visit_call_form(&mut self, expression: &Expr) -> Result<Handed, SemanticError> {
        let (callee, arguments, types, _) = call_parts(expression);
        let call = JudgedNode::of(expression);
        match self.resolve_callee(expression, written_receiver(expression))? {
            NamedByForm::Method(method) => {
                self.visit_method_call(callee, arguments, call, *method, false)
            }
            NamedByForm::MethodOfJudged(methods) => {
                self.visit_judged_receiver_call(callee, arguments, call, &methods)
            }
            NamedByForm::Action(FormAction::Flush) => {
                self.reject_output_call_value(callee, call.span)?;
                self.record_action(call.id, LanguageAction::Flush, &[], arguments);
                Ok(Some(NodeYield::Nothing))
            }
            NamedByForm::Action(action) => self.with_used_values(|analyzer| match action {
                FormAction::Place => analyzer.visit_explicit_arena_place(arguments, call),
                FormAction::RawSlice => analyzer.visit_explicit_raw_slice(arguments, call),
                FormAction::MakeArena => {
                    analyzer.visit_arena_constructor(callee, arguments, types.made(), call)
                }
                FormAction::MakeArray => {
                    analyzer.visit_array_constructor(callee, arguments, types.made(), call)
                }
                FormAction::Flush => unreachable!("`flush` takes no value and is judged above"),
                FormAction::Intrinsic(kind) => {
                    analyzer.visit_intrinsic_call(kind, callee, arguments, call, types.arguments)
                }
            }),
            NamedByForm::Verb { name, written, takes_receiver } => {
                if takes_receiver {
                    self.record_verb_receiver_call(callee, call);
                }
                self.visit_regular_call(name, written, arguments, call)
            }
            NamedByForm::Unknown(name) => self.visit_unknown_call(name, arguments, call.span),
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

    /// Judges the call of the verb `lookup_name` with the type arguments that the call writes, if
    /// it writes any.
    fn visit_regular_call(
        &mut self,
        lookup_name: String,
        explicit_type_application: Option<TypeName>,
        arguments: &[Argument],
        call: JudgedNode,
    ) -> Result<Handed, SemanticError> {
        let span = call.span;
        let mut signature = self.signatures[&lookup_name].clone();
        let declared = signature.clone();
        let mut given = Vec::new();
        if !signature.generic_parameters.is_empty() {
            (signature, given) = self.instantiate_generic_signature(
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
        given.extend(signature.type_arguments.iter().cloned());
        let given = given.iter().map(|given| self.compared_type(given)).collect();
        let named = NamedCallee {
            callee: Callee::of_verb(&signature, given),
            signature,
            receiver_judged: false,
        };
        match named.signature.intrinsic {
            None => {
                let handed = self.visit_call_of(&lookup_name, arguments, call, &named)?;
                self.reject_generic_arena_loan(&lookup_name, &declared, arguments)?;
                self.record_views_left_by(&declared, arguments)?;
                Ok(handed)
            }
            Some(IntrinsicVerb::Box) => self.visit_box_call(&lookup_name, arguments, call, &named),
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
}
