use std::collections::BTreeMap;

use crate::ast::{
    Argument, BinaryOp, Expr, GenericParam, GenericParamKind, Role, TypeIdentity, TypeName,
};
use crate::lexer::SourceSpan;

use super::analyzer::Analyzer;
use super::arity_error;
use crate::semantic::calls::VerbSignature;
use crate::semantic::errors::{SemanticError, SemanticErrorKind};

impl Analyzer {
    pub(in crate::semantic) fn instantiate_generic_signature(
        &mut self,
        name: &str,
        signature: &VerbSignature,
        arguments: &[Argument],
        explicit_arguments: Option<&[TypeName]>,
        span: SourceSpan,
    ) -> Result<VerbSignature, SemanticError> {
        let bindings = if let Some(explicit_arguments) = explicit_arguments {
            if explicit_arguments.len() > signature.generic_parameters.len() {
                return Err(arity_error(
                    name,
                    signature.generic_parameters.len(),
                    explicit_arguments.len(),
                    super::type_arguments_span(explicit_arguments, span),
                ));
            }
            self.validate_type_arguments(&signature.generic_parameters, explicit_arguments)?;
            self.validate_explicit_type_arguments(
                &signature.generic_parameters,
                explicit_arguments,
            )?;
            written_bindings(signature, explicit_arguments)
        } else {
            let expected = self.expected_expression_type.as_ref();
            let bindings = self.infer_generic_bindings(signature, arguments, expected);
            self.validate_inferred_arguments(&signature.generic_parameters, &bindings, span)?;
            bindings
        };
        self.record_generic_call_instance(name, signature, &bindings, span);
        let specialized = self.specialize_signature(name, signature, bindings, span)?;
        self.record_specialized_signature_instances(&specialized, span)?;
        crate::semantic::views::validate_instance_view(&specialized, span)?;
        Ok(specialized)
    }

    /// REQ-TYPE-0030, BUG-0241: a type written as a type argument of a
    /// generic call names a type, like a type written anywhere else. An
    /// unknown one is `E1023` at its spelling, at every depth
    /// (`g[Option[Missing]]()`), even when the verb's signature never uses the
    /// parameter it binds. A const argument is a value and is checked by
    /// [`Self::validate_type_arguments`].
    fn validate_explicit_type_arguments(
        &self,
        parameters: &[GenericParam],
        arguments: &[TypeName],
    ) -> Result<(), SemanticError> {
        parameters
            .iter()
            .zip(arguments)
            .filter(|(parameter, _)| !matches!(parameter.kind, GenericParamKind::Const { .. }))
            .try_for_each(|(_, argument)| {
                self.resolve_type_reference(argument)?;
                self.validate_written_elements(argument)
            })
    }

    fn record_generic_call_instance(
        &mut self,
        name: &str,
        signature: &VerbSignature,
        bindings: &BTreeMap<String, TypeName>,
        span: SourceSpan,
    ) {
        let arguments = signature
            .generic_parameters
            .iter()
            .filter_map(|parameter| bindings.get(&parameter.name).cloned())
            .collect::<Vec<_>>();
        if arguments.len() != signature.generic_parameters.len() {
            return;
        }
        let identity = TypeIdentity::from_verb_application(name, &arguments);
        let canonical_key = format!(
            "{name}[{}]",
            arguments
                .iter()
                .map(super::analyzer::canonical_type_name)
                .collect::<Vec<_>>()
                .join(",")
        );
        self.generic_instances.insert(super::model::GenericInstance {
            name: name.to_owned(),
            arguments,
            identity,
            canonical_key,
            caller: self.current_generic_owner.clone(),
            call_span: span,
            verb: signature.identity,
            caller_verb: self.current_generic_owner_verb,
        });
    }

    /// The types that the arguments, each matched to the parameter that its label names, and the
    /// expected type give the type parameters of `signature`. The arguments are not judged yet, so
    /// each one says what it offers.
    /// REQ-CG-0037, REQ-TYPE-0084
    fn infer_generic_bindings(
        &self,
        signature: &VerbSignature,
        arguments: &[Argument],
        expected: Option<&TypeName>,
    ) -> BTreeMap<String, TypeName> {
        let mut bindings = BTreeMap::new();
        for (position, argument) in arguments.iter().enumerate() {
            let Some((_, role, parameter_type)) = signature.parameter_of(position, argument) else {
                continue;
            };
            let argument = &argument.expression;
            let Some(found) = self.offered_type(argument) else { continue };
            let found = self.inferred_participant(role, parameter_type, found, signature);
            // The role of the argument belongs to the participant, and the parameter names its own.
            let found = TypeName { reference_role: None, ..found };
            unify_generic_type(
                parameter_type,
                &found,
                &signature.generic_parameters,
                &mut bindings,
            );
        }
        if let (Some(expected), Some(return_type)) = (expected, &signature.return_type_name) {
            unify_generic_type(return_type, expected, &signature.generic_parameters, &mut bindings);
        }
        bindings
    }

    /// The type of the number or the `Bool` that `operator` computes. It is the answer of
    /// [`Analyzer::resolved_type_name`] for an operator, so a place that keeps the type of a
    /// computed value keeps its identity (BUG-0285).
    /// REQ-TYPE-0047, REQ-CG-0049: an operator that compares or joins conditions computes the
    /// `Bool` of the language. Every other operator computes a value of the type of an operand,
    /// with the identity that the operand has: a type parameter, a declared type or a type of
    /// the language. The identity is taken from the operand and never from the spelling of its
    /// name. Only an operator whose operands are all literals has the type of the language that
    /// its name spells.
    pub(in crate::semantic) fn computed_type(&self, operator: &Expr) -> Option<TypeName> {
        let name = self.operator_type_name(operator)?;
        let span = operator.span();
        let operands: &[&Expr] = match operator {
            Expr::Unary { operator: crate::ast::UnaryOp::LogicalNot, .. } => &[],
            Expr::Binary { operator: binary, .. }
                if binary.is_comparison()
                    || matches!(binary, BinaryOp::LogicalAnd | BinaryOp::LogicalOr) =>
            {
                &[]
            }
            Expr::Unary { expression, .. } => &[expression],
            Expr::Binary { left, right, .. } => &[left, right],
            _ => &[],
        };
        // A literal has no identity to give: it takes the type of the operand beside it.
        let named = operands.iter().filter(|operand| !operand.is_plain_integer_literal());
        let held = named.into_iter().find_map(|operand| {
            let held = self.resolved_type_name(operand)?;
            (super::analyzer::canonical_type_name(&held) == name).then_some(held)
        });
        match held {
            Some(held) => Some(TypeName { reference_role: None, span, ..held }),
            None if crate::ast::names_builtin_type(&name) => {
                Some(TypeName::builtin(name, Vec::new(), None, span))
            }
            None => None,
        }
    }

    /// The type of the value that a call of `signature` gives, with the type arguments `written`
    /// or the ones that its arguments give; `None` when they leave a type parameter open.
    /// REQ-TYPE-0047
    pub(in crate::semantic) fn returned_type(
        &self,
        signature: &VerbSignature,
        written: Option<&[TypeName]>,
        arguments: &[Argument],
    ) -> Option<TypeName> {
        let returned = signature.return_type_name.as_ref()?;
        let bindings = match written {
            Some(written) => written_bindings(signature, written),
            None => self.infer_generic_bindings(signature, arguments, None),
        };
        let open = |parameter: &GenericParam| !bindings.contains_key(&parameter.name);
        match signature.generic_parameters.iter().any(open) {
            true => None,
            false => Some(signature.held_result(substitute_type(returned, &bindings))),
        }
    }

    /// REQ-TYPE-0042: the type that an argument gives a type parameter performs the roles that
    /// bound the parameter, like a type argument that is written.
    fn validate_inferred_arguments(
        &self,
        parameters: &[GenericParam],
        bindings: &BTreeMap<String, TypeName>,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        for parameter in parameters {
            let Some(given) = bindings.get(&parameter.name) else { continue };
            let (parameter, given) = (std::slice::from_ref(parameter), std::slice::from_ref(given));
            self.validate_type_arguments(parameter, given)
                .map_err(|error| SemanticError { span, ..error })?;
        }
        Ok(())
    }

    /// REQ-STD-0020: the type that the parameter type `pattern` is compared with, for an
    /// argument of the type `found`. A parameter that observes or borrows a value of another
    /// type than a box takes the contents of a box; a bare type parameter is the box.
    fn inferred_participant(
        &self,
        role: &Role,
        pattern: &TypeName,
        found: TypeName,
        signature: &VerbSignature,
    ) -> TypeName {
        let is_parameter =
            signature.generic_parameters.iter().any(|parameter| parameter.name == pattern.name);
        let lends = matches!(role, Role::Abs | Role::Ins);
        if lends && !is_parameter && pattern.boxed_contents().is_none() {
            return self.contents_type(found);
        }
        found
    }

    fn record_specialized_signature_instances(
        &mut self,
        signature: &VerbSignature,
        call: SourceSpan,
    ) -> Result<(), SemanticError> {
        let parameters = signature.params.iter().map(|(_, _, type_name)| type_name);
        for type_name in parameters.chain(&signature.return_type_name) {
            // The call makes the type, so it is where a message places it.
            self.validate_derived_type(&TypeName { span: call, ..type_name.clone() })?;
        }
        Ok(())
    }

    fn specialize_signature(
        &self,
        name: &str,
        signature: &VerbSignature,
        bindings: BTreeMap<String, TypeName>,
        span: SourceSpan,
    ) -> Result<VerbSignature, SemanticError> {
        for parameter in &signature.generic_parameters {
            if !bindings.contains_key(&parameter.name) {
                return Err(SemanticError {
                    kind: SemanticErrorKind::UninferredTypeParameter {
                        verb: name.to_owned(),
                        parameter: parameter.name.clone(),
                        call: explicit_call_example(name, signature),
                    },
                    span,
                });
            }
        }
        let mut params = Vec::with_capacity(signature.params.len());
        for (name, role, ty) in &signature.params {
            params.push((name.clone(), role.clone(), substitute_type(ty, &bindings)));
        }
        Ok(VerbSignature {
            params,
            dynamic_params: signature.dynamic_params.clone(),
            return_type: signature.return_type,
            return_type_name: signature
                .return_type_name
                .as_ref()
                .map(|return_type| substitute_type(return_type, &bindings)),
            return_access: signature.return_access,
            generic_parameters: Vec::new(),
            external: signature.external,
            must_use: signature.must_use.clone(),
            effects: signature.effects.clone(),
            capabilities: signature.capabilities.clone(),
            deterministic: signature.deterministic,
            realtime: signature.realtime,
            bounded: signature.bounded.clone(),
            identity: signature.identity,
            intrinsic: signature.intrinsic,
        })
    }
}

/// What the type arguments `written` give the type parameters of `signature`.
fn written_bindings(signature: &VerbSignature, written: &[TypeName]) -> BTreeMap<String, TypeName> {
    let parameters = signature.generic_parameters.iter().zip(written);
    parameters.map(|(parameter, written)| (parameter.name.clone(), written.clone())).collect()
}

fn unify_generic_type(
    pattern: &TypeName,
    concrete: &TypeName,
    parameters: &[GenericParam],
    bindings: &mut BTreeMap<String, TypeName>,
) {
    if parameters.iter().any(|parameter| parameter.name == pattern.name) {
        bindings.entry(pattern.name.clone()).or_insert_with(|| concrete.clone());
        return;
    }
    if pattern.name != concrete.name || pattern.arguments.len() != concrete.arguments.len() {
        return;
    }
    for (nested_pattern, nested_concrete) in pattern.arguments.iter().zip(&concrete.arguments) {
        unify_generic_type(nested_pattern, nested_concrete, parameters, bindings);
    }
}

/// `type_name` with the type that each parameter is bound to in its place, in the role that
/// `type_name` writes: `Option[abs T]` is `Option[abs Buffer]`.
/// REQ-TYPE-0042
fn substitute_type(type_name: &TypeName, bindings: &BTreeMap<String, TypeName>) -> TypeName {
    if let Some(concrete) = bindings.get(&type_name.name) {
        let role = type_name.reference_role.clone().or_else(|| concrete.reference_role.clone());
        return TypeName { reference_role: role, ..concrete.clone() };
    }
    TypeName {
        name: type_name.name.clone(),
        arguments: type_name
            .arguments
            .iter()
            .map(|argument| substitute_type(argument, bindings))
            .collect(),
        reference_role: type_name.reference_role.clone(),
        span: type_name.span,
        resolved: type_name.resolved,
    }
}

/// A call of `name` that names every generic parameter, such as `make[Int]()`
/// or `pair[Int, Int](...)`; a constant parameter gets the argument `1`.
fn explicit_call_example(name: &str, signature: &VerbSignature) -> String {
    let arguments = signature
        .generic_parameters
        .iter()
        .map(|parameter| match parameter.kind {
            GenericParamKind::Type => "Int",
            GenericParamKind::Const { .. } => "1",
        })
        .collect::<Vec<_>>()
        .join(", ");
    let parameters = if signature.params.is_empty() { "" } else { "..." };
    format!("{name}[{arguments}]({parameters})")
}
