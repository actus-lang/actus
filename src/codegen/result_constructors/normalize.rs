use super::if_arms::{IfArms, normalize_if, normalize_if_statement, normalize_value_block};
use super::known_types::KnownTypes;
use crate::ast::{
    Argument, ArgumentRoleResolution, Block, CaseBody, DispatchMode, Expr, LanguageEnum, NodeIds,
    Param, Place, Program, ReturnAccess, ReturnType, Role, SerializeDecl, SerializeSection, Stmt,
    TopLevelDecl, TypeName, VerbDecl,
};
use crate::lexer::SourceSpan;
use std::collections::BTreeMap;

/// Rewrites contextual `Ok` and `Err` calls into the existing enum-constructor
/// representation before native lowering. The rewrite is compile-time only;
/// the generated code uses the ordinary `Result` enum layout. A constructor is rewritten where
/// the program wrote it, at the type of its place there, before a `?` beside it makes steps of
/// the values around it.
/// REQ-CG-0015, REQ-TYPE-0079
pub(crate) fn normalize_program(program: &Program) -> Program {
    let mut normalized = program.clone();
    super::super::serialization::append_builtin_serialization_error(&mut normalized);
    append_generated_serialization_validators(&mut normalized);
    super::super::serialization::append_generated_serialization_encoders(&mut normalized);
    super::super::serialization::append_generated_serialization_decoders(&mut normalized);
    super::super::serialization::append_generated_serialization_migrations(&mut normalized);
    normalized.assert_node_identities("after the serialization verbs are generated");
    let mut known = KnownTypes::collect(&normalized);
    for declaration in &mut normalized.declarations {
        match declaration {
            TopLevelDecl::Verb(verb) => normalize_verb(verb, &mut known),
            TopLevelDecl::Perform(perform) => {
                for method in &mut perform.methods {
                    normalize_verb(method, &mut known);
                }
            }
            _ => {}
        }
    }
    let mut normalized = crate::semantic::normalize_generated_locals(&normalized);
    super::super::constants::inline_constants(&mut normalized);
    normalized.assert_node_identities("after the normalization for code generation");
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
/// REQ-CG-0048: the generated verb owns its nodes, which take their identities from it.
fn generated_validator(contract: &SerializeDecl) -> VerbDecl {
    let span = contract.span;
    let mut node_ids = NodeIds::default();
    let ids = &mut node_ids;
    let buffer = TypeName::builtin("Buffer", Vec::new(), None, span);
    let version = TypeName::builtin("u16", Vec::new(), None, span);
    let call = Expr::Call {
        callee: "validate_fixed_frame".to_owned(),
        resolved_type: None,
        generic_arguments: Vec::new(),
        arguments: validator_arguments(contract, span, ids),
        span,
        id: ids.fresh(),
    };
    let returned = Stmt::Return { value: call, span, id: ids.fresh() };
    let body = Block { statements: vec![returned], span, id: ids.fresh() };
    VerbDecl {
        is_open: false,
        doc: Some("Compiler-generated fixed-frame serialization wrapper.".to_owned()),
        contract: None,
        metadata: Vec::new(),
        name: format!("{}_validate", contract.name.to_ascii_lowercase()),
        generic_parameters: Vec::new(),
        instance: None,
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
        body,
        span,
        identity: None,
        node_ids,
    }
}
fn validator_arguments(
    contract: &SerializeDecl,
    span: SourceSpan,
    ids: &mut NodeIds,
) -> Vec<Argument> {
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
        named_argument("buffer", Role::Abs, identifier("frame", span, ids)),
        integer_argument(
            "little",
            u16::from(contract.endianness == crate::ast::LayoutEndianness::Little),
            span,
            ids,
        ),
        integer_argument("version_offset", version_offset, span, ids),
        named_argument("expected_version", Role::Abs, identifier("expected_version", span, ids)),
        integer_argument("payload_offset", payload_offset, span, ids),
        integer_argument("payload_length", payload_length, span, ids),
        integer_argument("checksum_start", checksum_start, span, ids),
        integer_argument("checksum_end", checksum_end, span, ids),
        integer_argument("checksum_offset", checksum_offset, span, ids),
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
fn integer_argument(name: &str, value: u16, span: SourceSpan, ids: &mut NodeIds) -> Argument {
    let literal = Expr::Integer { value: value.to_string(), suffix: None, span, id: ids.fresh() };
    named_argument(name, Role::Abs, literal)
}
fn identifier(name: &str, span: SourceSpan, ids: &mut NodeIds) -> Expr {
    Expr::Identifier { name: name.to_owned(), span, id: ids.fresh() }
}
/// What every expression of one verb body is normalized against: the types
/// that the declarations of the program give (BUG-0227), and the return type
/// of the verb, which a `return` inside the arm of a conditional value expects
/// whatever the arm's own value is (BUG-0224).
pub(super) struct Context<'a> {
    known: &'a KnownTypes,
    pub(super) return_type: Option<&'a TypeName>,
}

fn normalize_verb(verb: &mut VerbDecl, known: &mut KnownTypes) {
    known.enter_verb(verb);
    let return_type = verb.return_type.as_ref().map(|return_type| return_type.ty.clone());
    let context = Context { known, return_type: return_type.as_ref() };
    let mut locals = verb
        .params
        .iter()
        .map(|parameter| (parameter.name.clone(), parameter.ty.clone()))
        .collect();
    normalize_block(&mut verb.body, return_type.as_ref(), &context, &mut locals);
}

pub(super) fn normalize_block(
    block: &mut Block,
    expected: Option<&TypeName>,
    context: &Context<'_>,
    locals: &mut BTreeMap<String, TypeName>,
) {
    for statement in &mut block.statements {
        normalize_statement(statement, expected, context, locals);
    }
}

pub(super) fn normalize_statement(
    statement: &mut Stmt,
    return_type: Option<&TypeName>,
    context: &Context<'_>,
    locals: &mut BTreeMap<String, TypeName>,
) {
    match statement {
        Stmt::OwnerDecl { name, resolved_type, initializer, .. } => {
            normalize_owner_declaration(name, resolved_type.as_ref(), initializer, context, locals)
        }
        Stmt::Assignment { target, value, .. } => {
            normalize_indexes(target, context, locals);
            // A value assigned to a place is expected at its type.
            let expected = context.known.expression_type(&target.to_expr(), locals);
            normalize_expression(value, expected.as_ref(), context, locals);
        }
        Stmt::CompoundAssignment { target, value, .. } => {
            normalize_indexes(target, context, locals);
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
        Stmt::Return { value: expression, .. } => {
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
        Stmt::Break { .. } | Stmt::Continue { .. } | Stmt::Drop { .. } => {}
    }
}

fn normalize_indexes(
    target: &mut Place,
    context: &Context<'_>,
    locals: &mut BTreeMap<String, TypeName>,
) {
    for index in target.indexes_mut() {
        normalize_expression(index, None, context, locals);
    }
}

/// REQ-TYPE-0015, REQ-CG-0015, BUG-0227: an owner has its declared type, or,
/// without one, the type its initializer gives: the return type of the verb or
/// role method it calls, the type of a binding, a field, a struct literal or a
/// constructor, or of a conditional value. A value later assigned to it is
/// built at that type.
fn normalize_owner_declaration(
    name: &str,
    declared_type: Option<&TypeName>,
    initializer: &mut Expr,
    context: &Context<'_>,
    locals: &mut BTreeMap<String, TypeName>,
) {
    normalize_expression(initializer, declared_type, context, locals);
    let owner_type =
        declared_type.cloned().or_else(|| context.known.expression_type(initializer, locals));
    if let Some(owner_type) = owner_type {
        locals.insert(name.to_owned(), owner_type);
    }
}

/// REQ-CG-0072: the pass visits every part of the expression.
pub(super) fn normalize_expression(
    expression: &mut Expr,
    expected: Option<&TypeName>,
    context: &Context<'_>,
    locals: &mut BTreeMap<String, TypeName>,
) {
    match expression {
        Expr::Call { .. } => normalize_call(expression, expected, context, locals),
        Expr::DottedCall { target, arguments, .. } => {
            normalize_dotted_call(target, arguments, context, locals)
        }
        // An argument is expected at the type of the payload slot that it stands for.
        Expr::Constructor { enum_type, variant, arguments, .. } => {
            let payloads = context.known.constructed_payloads(enum_type, variant, arguments);
            for (argument, payload) in arguments.iter_mut().zip(payloads) {
                normalize_expression(&mut argument.expression, payload.as_ref(), context, locals);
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
        Expr::StructLit { .. } => normalize_struct_fields(expression, context, locals),
        Expr::FieldAccess { object: part, .. } | Expr::BufferLiteral { length: part, .. } => {
            normalize_expression(part, None, context, locals);
        }
        Expr::Index { target, index, .. } => {
            normalize_expression(target, None, context, locals);
            normalize_expression(index, None, context, locals);
        }
        Expr::Identifier { .. }
        | Expr::Integer { .. }
        | Expr::BoolLiteral { .. }
        | Expr::FloatLiteral { .. }
        | Expr::StringLiteral { .. } => {}
    }
}

/// The module plan validation normalizes a program before the analysis has
/// rejected its dotted calls, so the target and the arguments of one are
/// normalized as sub-expressions; the lowering never receives one (REQ-CG-0015).
fn normalize_dotted_call(
    target: &mut Expr,
    arguments: &mut [Argument],
    context: &Context<'_>,
    locals: &mut BTreeMap<String, TypeName>,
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
    locals: &mut BTreeMap<String, TypeName>,
) {
    normalize_expression(left, None, context, locals);
    normalize_expression(right, None, context, locals);
}

/// REQ-TYPE-0015, REQ-CG-0015, BUG-0227: the value of a field of a struct
/// literal is expected at the field's declared type.
fn normalize_struct_fields(
    literal: &mut Expr,
    context: &Context<'_>,
    locals: &mut BTreeMap<String, TypeName>,
) {
    let literal_type = context.known.expression_type(literal, locals);
    let Expr::StructLit { fields, .. } = literal else { return };
    for field in fields {
        let expected = literal_type
            .as_ref()
            .and_then(|literal_type| context.known.field_type(literal_type, &field.name));
        normalize_expression(&mut field.value, expected.as_ref(), context, locals);
    }
}

fn normalize_call(
    expression: &mut Expr,
    expected: Option<&TypeName>,
    context: &Context<'_>,
    locals: &mut BTreeMap<String, TypeName>,
) {
    let Expr::Call { callee, generic_arguments, arguments, .. } = expression else { return };
    let Some(result_type) =
        expected.filter(|type_name| type_name.language_enum() == Some(LanguageEnum::Result))
    else {
        normalize_arguments((callee, generic_arguments), arguments, context, locals);
        return;
    };
    if !matches!(callee.as_str(), "Ok" | "Err") || !fills_payload(callee, arguments, result_type) {
        normalize_arguments((callee, generic_arguments), arguments, context, locals);
        return;
    }
    rewrite_result_call(expression, result_type, context, locals);
}

/// REQ-TYPE-0057: whether `arguments` are what the contextual constructor `callee` of
/// `result_type` is written with: one argument for its payload, and none for a payload of the
/// type `Void`, which holds nothing.
/// REQ-DIAG-0031: a call that writes an argument for a payload of the type `Void` is rewritten
/// too, so the analysis of the constructor rejects that argument where it stands.
fn fills_payload(callee: &str, arguments: &[crate::ast::Argument], result_type: &TypeName) -> bool {
    let payload = result_type.arguments.get(usize::from(callee == "Err"));
    match payload {
        Some(payload) if payload.holds_nothing() => arguments.len() <= 1,
        _ => arguments.len() == 1,
    }
}

/// REQ-CG-0048: the constructor is the call in another form, so it keeps the identity of the call.
fn rewrite_result_call(
    expression: &mut Expr,
    result_type: &TypeName,
    context: &Context<'_>,
    locals: &mut BTreeMap<String, TypeName>,
) {
    let Expr::Call { callee, arguments, span, id, .. } = expression else { return };
    let payload_index = usize::from(callee == "Err");
    if let Some(argument) = arguments.first_mut() {
        let payload = result_type.arguments.get(payload_index);
        normalize_expression(&mut argument.expression, payload, context, locals);
    }
    let variant = callee.clone();
    let rewritten_arguments = std::mem::take(arguments);
    *expression = Expr::Constructor {
        enum_type: result_type.clone(),
        variant,
        arguments: rewritten_arguments,
        parentheses: true,
        span: *span,
        id: *id,
    };
}

/// REQ-TYPE-0015, REQ-CG-0015, BUG-0225: the arms of a `case` value yield the
/// value the `case` is expected to be, and a `return` among the statements of
/// a block arm returns from the verb, so it expects the verb's own return type.
/// The names that the pattern of an arm binds have the types of the payload slots
/// that they take, in that arm alone.
fn normalize_case(
    expression: &mut Expr,
    expected: Option<&TypeName>,
    context: &Context<'_>,
    locals: &mut BTreeMap<String, TypeName>,
) {
    let Expr::Case { subject, branches, .. } = expression else { return };
    normalize_expression(subject, None, context, locals);
    let matched = context.known.expression_type(subject, locals);
    for branch in branches {
        let mut of_the_arm = locals.clone();
        context.known.bind_pattern(&branch.pattern, matched.as_ref(), &mut of_the_arm);
        let locals = &mut of_the_arm;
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

/// Normalizes the arguments of a call of `callee` with its generic arguments, each with the
/// type its parameter takes in this call: a `dat T` parameter of `take[Result[Int, Int]]`
/// expects a `Result[Int, Int]`, so an `Ok(1)` passed to it is a constructor of that type.
/// REQ-CG-0015, BUG-0238
fn normalize_arguments(
    (callee, generic_arguments): (&str, &[TypeName]),
    arguments: &mut [Argument],
    context: &Context<'_>,
    locals: &mut BTreeMap<String, TypeName>,
) {
    let Some(parameters) =
        context.known.call_parameters(callee, generic_arguments, arguments, locals)
    else {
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
            parameter.and_then(|(_, type_name)| type_name.as_ref()),
            context,
            locals,
        );
    }
}
