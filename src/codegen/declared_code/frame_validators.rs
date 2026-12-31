//! The verb that checks a fixed frame, which the compiler generates for every serialization
//! contract.

use crate::ast::{
    Argument, ArgumentRoleResolution, Block, DispatchMode, Expr, NodeIds, Param, Program,
    ReturnAccess, ReturnType, Role, SerializeDecl, SerializeSection, Stmt, TopLevelDecl, TypeName,
    VerbDecl,
};
use crate::lexer::SourceSpan;

pub(super) fn append_generated_serialization_validators(program: &mut Program) {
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
    let name = format!("{}_validate", contract.name.to_ascii_lowercase());
    let identity = contract.verb_identity(&name);
    VerbDecl {
        is_open: false,
        doc: Some("Compiler-generated fixed-frame serialization wrapper.".to_owned()),
        contract: None,
        metadata: Vec::new(),
        name,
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
        identity,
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
        role_span: Some(expression.span()),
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
