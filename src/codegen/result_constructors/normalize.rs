use super::if_arms::{IfArms, normalize_if, normalize_if_statement, normalize_value_block};
use crate::ast::{
    Argument, ArgumentRoleResolution, Block, CaseBody, DispatchMode, Expr, Param, Program,
    ReturnAccess, ReturnType, Role, SerializeDecl, SerializeSection, Stmt, TopLevelDecl, TypeName,
    VerbDecl,
};
use crate::lexer::SourceSpan;
use std::collections::HashMap;

/// Rewrites contextual `Ok` and `Err` calls into the existing enum-constructor
/// representation before native lowering. The rewrite is compile-time only;
/// the generated code uses the ordinary `Result` enum layout.
pub(crate) fn normalize_program(program: &Program) -> Program {
    let mut normalized = crate::semantic::normalize_generated_locals(program);
    super::super::serialization::append_builtin_serialization_error(&mut normalized);
    append_generated_serialization_validators(&mut normalized);
    super::super::serialization::append_generated_serialization_encoders(&mut normalized);
    super::super::serialization::append_generated_serialization_decoders(&mut normalized);
    super::super::serialization::append_generated_serialization_migrations(&mut normalized);
    let signatures = collect_signatures(&normalized);
    for declaration in &mut normalized.declarations {
        match declaration {
            TopLevelDecl::Verb(verb) => normalize_verb(verb, &signatures),
            TopLevelDecl::Perform(perform) => {
                for method in &mut perform.methods {
                    normalize_verb(method, &signatures);
                }
            }
            _ => {}
        }
    }
    super::super::constants::inline_constants(&mut normalized);
    normalized
}
fn append_generated_serialization_validators(program: &mut Program) {
    let contracts = program
        .declarations
        .iter()
        .filter_map(|declaration| match declaration {
            TopLevelDecl::Serialize(contract) => Some(contract.clone()),
            _ => None,
        })
        .collect::<Vec<_>>();
    for contract in contracts {
        program.declarations.push(TopLevelDecl::Verb(generated_validator(&contract)));
    }
}
fn generated_validator(contract: &SerializeDecl) -> VerbDecl {
    let span = contract.span;
    let buffer = TypeName::builtin("Buffer", Vec::new(), None, span);
    let version = TypeName::builtin("u16", Vec::new(), None, span);
    let call = Expr::Call {
        callee: "validate_fixed_frame".to_owned(),
        resolved_type: None,
        generic_arguments: Vec::new(),
        arguments: validator_arguments(contract, span),
        span,
    };
    VerbDecl {
        is_open: false,
        doc: Some("Compiler-generated fixed-frame serialization wrapper.".to_owned()),
        contract: None,
        metadata: Vec::new(),
        name: format!("{}_validate", contract.name.to_ascii_lowercase()),
        generic_parameters: Vec::new(),
        params: vec![
            Param {
                role: Role::Abs,
                name: "frame".to_owned(),
                dispatch: DispatchMode::Static,
                ty: buffer,
                span,
            },
            Param {
                role: Role::Abs,
                name: "expected_version".to_owned(),
                dispatch: DispatchMode::Static,
                ty: version,
                span,
            },
        ],
        return_type: Some(ReturnType {
            access: ReturnAccess::Owned,
            ty: TypeName::builtin("Int", Vec::new(), None, span),
            span,
        }),
        body: Block { statements: vec![Stmt::Return { value: Some(call), span }], span },
        span,
        identity: None,
    }
}
fn validator_arguments(contract: &SerializeDecl, span: SourceSpan) -> Vec<Argument> {
    let fields =
        contract.sections.iter().fold((None, None, None), |state, section| match section {
            SerializeSection::Version { offset, .. } => (Some(*offset), state.1, state.2),
            SerializeSection::Payload { offset, length, .. } => {
                (state.0, Some((*offset, *length)), state.2)
            }
            SerializeSection::Checksum { start, end, offset, .. } => {
                (state.0, state.1, Some((*start, *end, *offset)))
            }
        });
    let (
        Some(version_offset),
        Some((payload_offset, payload_length)),
        Some((checksum_start, checksum_end, checksum_offset)),
    ) = fields
    else {
        return Vec::new();
    };
    vec![
        named_argument("buffer", Role::Abs, identifier("frame", span)),
        integer_argument(
            "little",
            u16::from(contract.endianness == crate::ast::LayoutEndianness::Little),
            span,
        ),
        integer_argument("version_offset", version_offset, span),
        named_argument("expected_version", Role::Abs, identifier("expected_version", span)),
        integer_argument("payload_offset", payload_offset, span),
        integer_argument("payload_length", payload_length, span),
        integer_argument("checksum_start", checksum_start, span),
        integer_argument("checksum_end", checksum_end, span),
        integer_argument("checksum_offset", checksum_offset, span),
    ]
}
fn named_argument(name: &str, role: Role, expression: Expr) -> Argument {
    Argument {
        name: Some(name.to_owned()),
        role: Some(role),
        role_span: Some(super::spans::expression_span(&expression)),
        role_resolution: ArgumentRoleResolution::Explicit,
        expression,
    }
}
fn integer_argument(name: &str, value: u16, span: SourceSpan) -> Argument {
    named_argument(name, Role::Abs, Expr::Integer { value: value.to_string(), suffix: None, span })
}
fn identifier(name: &str, span: SourceSpan) -> Expr {
    Expr::Identifier { name: name.to_owned(), span }
}
/// What every expression of one verb body is normalized against: the
/// parameters of the verbs of the program, and the return type of the verb,
/// which a `return` inside the arm of a conditional value expects whatever the
/// arm's own value is (BUG-0224).
pub(super) struct Context<'a> {
    signatures: &'a HashMap<String, Vec<(String, TypeName)>>,
    pub(super) return_type: Option<&'a TypeName>,
}

fn normalize_verb(
    verb: &mut crate::ast::VerbDecl,
    signatures: &HashMap<String, Vec<(String, TypeName)>>,
) {
    let return_type = verb.return_type.as_ref().map(|return_type| return_type.ty.clone());
    let context = Context { signatures, return_type: return_type.as_ref() };
    let mut locals = verb
        .params
        .iter()
        .map(|parameter| (parameter.name.clone(), parameter.ty.clone()))
        .collect();
    normalize_block(&mut verb.body, return_type.as_ref(), &context, &mut locals);
}

fn collect_signatures(program: &Program) -> HashMap<String, Vec<(String, TypeName)>> {
    program
        .declarations
        .iter()
        .filter_map(|declaration| match declaration {
            TopLevelDecl::Verb(verb) => Some((
                verb.name.clone(),
                verb.params
                    .iter()
                    .map(|parameter| (parameter.name.clone(), parameter.ty.clone()))
                    .collect(),
            )),
            TopLevelDecl::ExternalVerb(verb) => Some((
                verb.name.clone(),
                verb.params
                    .iter()
                    .map(|parameter| (parameter.name.clone(), parameter.ty.clone()))
                    .collect(),
            )),
            _ => None,
        })
        .collect()
}

pub(super) fn normalize_block(
    block: &mut Block,
    expected: Option<&TypeName>,
    context: &Context<'_>,
    locals: &mut HashMap<String, TypeName>,
) {
    for statement in &mut block.statements {
        normalize_statement(statement, expected, context, locals);
    }
}

pub(super) fn normalize_statement(
    statement: &mut Stmt,
    return_type: Option<&TypeName>,
    context: &Context<'_>,
    locals: &mut HashMap<String, TypeName>,
) {
    match statement {
        Stmt::OwnerDecl { name, resolved_type, initializer, .. } => {
            normalize_owner_declaration(name, resolved_type.as_ref(), initializer, context, locals)
        }
        Stmt::Assignment { target, value, .. } => {
            let mut target_expression = target.to_expr();
            normalize_expression(&mut target_expression, None, context, locals);
            // A value assigned to a binding is expected at the binding's type.
            let expected = match &target_expression {
                Expr::Identifier { name, .. } => locals.get(name).cloned(),
                _ => None,
            };
            normalize_expression(value, expected.as_ref(), context, locals);
        }
        Stmt::CompoundAssignment { target, value, .. } => {
            let mut target_expression = target.to_expr();
            normalize_expression(&mut target_expression, None, context, locals);
            normalize_expression(value, None, context, locals);
        }
        Stmt::Expression { expression, .. } => {
            normalize_expression(expression, return_type, context, locals);
        }
        Stmt::If { condition, then_branch, else_branch, .. } => normalize_if_statement(
            condition,
            then_branch,
            else_branch,
            return_type,
            context,
            locals,
        ),
        Stmt::Return { value: Some(expression), .. } => {
            normalize_expression(expression, return_type, context, locals);
        }
        Stmt::Block(nested) | Stmt::Loop(nested) => {
            normalize_block(nested, return_type, context, locals);
        }
        Stmt::ForRange { start, end, body, .. } => {
            normalize_expression(start, None, context, locals);
            normalize_expression(end, None, context, locals);
            normalize_block(body, return_type, context, locals);
        }
        Stmt::ForArray { collection, body, .. } => {
            normalize_expression(collection, None, context, locals);
            normalize_block(body, return_type, context, locals);
        }
        Stmt::Return { value: None, .. }
        | Stmt::Break { .. }
        | Stmt::Continue { .. }
        | Stmt::Drop { .. } => {}
    }
}

fn normalize_owner_declaration(
    name: &str,
    declared_type: Option<&TypeName>,
    initializer: &mut Expr,
    context: &Context<'_>,
    locals: &mut HashMap<String, TypeName>,
) {
    let expected = declared_type.cloned();
    normalize_expression(initializer, expected.as_ref(), context, locals);
    if let Some(expected) = expected {
        locals.insert(name.to_owned(), expected);
    }
}

pub(super) fn normalize_expression(
    expression: &mut Expr,
    expected: Option<&TypeName>,
    context: &Context<'_>,
    locals: &mut HashMap<String, TypeName>,
) {
    match expression {
        Expr::Call { .. } => normalize_call(expression, expected, context, locals),
        Expr::DottedCall { target, arguments, .. } => {
            normalize_dotted_call(target, arguments, context, locals)
        }
        Expr::Constructor { arguments, .. } => {
            for argument in arguments {
                normalize_expression(&mut argument.expression, None, context, locals);
            }
        }
        Expr::Grouping { expression, .. }
        | Expr::Cast { expression, .. }
        | Expr::Borrow { expression, .. }
        | Expr::Unary { expression, .. }
        | Expr::Try { expression, .. } => {
            normalize_expression(expression, expected, context, locals);
        }
        Expr::Binary { left, right, .. } => {
            normalize_binary(left, right, context, locals);
        }
        Expr::Case { .. } => normalize_case(expression, expected, context, locals),
        Expr::If { condition, then_branch, else_branch, .. } => {
            normalize_if(
                condition,
                then_branch,
                else_branch,
                IfArms::Value(expected),
                context,
                locals,
            );
        }
        Expr::StructLit { fields, .. } => normalize_struct_fields(fields, context, locals),
        Expr::FieldAccess { object, .. } => {
            normalize_expression(object, None, context, locals);
        }
        Expr::Index { target, index, .. } => {
            normalize_expression(target, None, context, locals);
            normalize_expression(index, None, context, locals);
        }
        Expr::Identifier { .. }
        | Expr::Integer { .. }
        | Expr::BoolLiteral { .. }
        | Expr::FloatLiteral { .. }
        | Expr::StringLiteral { .. }
        | Expr::BufferLiteral { .. } => {}
    }
}

/// The module plan validation normalizes a program before the analysis has
/// rejected its dotted calls, so the target and the arguments of one are
/// normalized as sub-expressions; the lowering never receives one (REQ-CG-0015).
fn normalize_dotted_call(
    target: &mut Expr,
    arguments: &mut [Argument],
    context: &Context<'_>,
    locals: &mut HashMap<String, TypeName>,
) {
    normalize_expression(target, None, context, locals);
    for argument in arguments {
        normalize_expression(&mut argument.expression, None, context, locals);
    }
}

fn normalize_binary(
    left: &mut Expr,
    right: &mut Expr,
    context: &Context<'_>,
    locals: &mut HashMap<String, TypeName>,
) {
    normalize_expression(left, None, context, locals);
    normalize_expression(right, None, context, locals);
}

fn normalize_struct_fields(
    fields: &mut [crate::ast::StructFieldInit],
    context: &Context<'_>,
    locals: &mut HashMap<String, TypeName>,
) {
    for field in fields {
        normalize_expression(&mut field.value, None, context, locals);
    }
}

fn normalize_call(
    expression: &mut Expr,
    expected: Option<&TypeName>,
    context: &Context<'_>,
    locals: &mut HashMap<String, TypeName>,
) {
    let Expr::Call { callee, arguments, .. } = expression else { return };
    let Some(result_type) =
        expected.filter(|type_name| type_name.name == "Result" && type_name.arguments.len() == 2)
    else {
        normalize_arguments(callee, arguments, context, locals);
        return;
    };
    if !matches!(callee.as_str(), "Ok" | "Err") || arguments.len() != 1 {
        normalize_arguments(callee, arguments, context, locals);
        return;
    }
    rewrite_result_call(expression, result_type, context, locals);
}

fn rewrite_result_call(
    expression: &mut Expr,
    result_type: &TypeName,
    context: &Context<'_>,
    locals: &mut HashMap<String, TypeName>,
) {
    let Expr::Call { callee, arguments, span, .. } = expression else { return };
    let payload_index = usize::from(callee == "Err");
    normalize_expression(
        &mut arguments[0].expression,
        result_type.arguments.get(payload_index),
        context,
        locals,
    );
    let variant = callee.clone();
    let rewritten_arguments = std::mem::take(arguments);
    *expression = Expr::Constructor {
        enum_type: result_type.clone(),
        variant,
        arguments: rewritten_arguments,
        span: *span,
    };
}

/// REQ-TYPE-0015, REQ-CG-0015, BUG-0225: the arms of a `case` value yield the
/// value the `case` is expected to be, and a `return` among the statements of
/// a block arm returns from the verb, so it expects the verb's own return type.
fn normalize_case(
    expression: &mut Expr,
    expected: Option<&TypeName>,
    context: &Context<'_>,
    locals: &mut HashMap<String, TypeName>,
) {
    let Expr::Case { subject, branches, .. } = expression else { return };
    normalize_expression(subject, None, context, locals);
    for branch in branches {
        match &mut branch.body {
            CaseBody::Expression(expression) => {
                normalize_expression(expression, expected, context, locals)
            }
            CaseBody::Block(block) => normalize_value_block(block, expected, context, locals),
        }
        if let Some(guard) = &mut branch.guard {
            normalize_expression(guard, None, context, locals);
        }
    }
}

fn normalize_arguments(
    callee: &str,
    arguments: &mut [Argument],
    context: &Context<'_>,
    locals: &mut HashMap<String, TypeName>,
) {
    let Some(parameters) = context.signatures.get(callee) else {
        for argument in arguments {
            normalize_expression(&mut argument.expression, None, context, locals);
        }
        return;
    };
    for (index, argument) in arguments.iter_mut().enumerate() {
        let parameter = argument
            .name
            .as_ref()
            .and_then(|name| parameters.iter().find(|(parameter, _)| parameter == name))
            .or_else(|| parameters.get(index));
        normalize_expression(
            &mut argument.expression,
            parameter.map(|(_, type_name)| type_name),
            context,
            locals,
        );
    }
}
