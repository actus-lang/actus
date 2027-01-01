use crate::ast::{
    BinaryOp, Block, EnumDef, EnumPayload, EnumVariant, Expr, GenericParam, NodeIds, PackStorage,
    Place, Program, ReturnAccess, ReturnType, Role, SerializeDecl, Stmt, TopLevelDecl, TypeName,
    VerbDecl,
};
use crate::lexer::SourceSpan;

use super::generated_values::*;

const GENERATED_DOC: &str = "Compiler-generated fixed-frame serialization wrapper.";

pub(crate) fn append_builtin_serialization_error(program: &mut Program) {
    if program.declarations.iter().any(|declaration| {
        matches!(declaration, TopLevelDecl::Enum(definition) if definition.name == "SerializationError")
    }) {
        return;
    }
    let span = SourceSpan::new(0, 0);
    let variants = [
        "BufferTooSmall",
        "InvalidVersion",
        "InvalidChecksum",
        "InvalidLayout",
        "UnsupportedVersion",
    ]
    .into_iter()
    .map(|name| EnumVariant { doc: None, name: name.to_owned(), payload: EnumPayload::Unit, span })
    .collect();
    program.declarations.push(TopLevelDecl::Enum(EnumDef {
        is_open: false,
        doc: Some(GENERATED_DOC.to_owned()),
        name: "SerializationError".to_owned(),
        generic_parameters: Vec::<GenericParam>::new(),
        metadata: Vec::new(),
        variants,
        identity: None,
        span,
    }));
}

pub(crate) fn append_generated_serialization_encoders(program: &mut Program) {
    let contracts = program
        .declarations
        .iter()
        .filter_map(|declaration| match declaration {
            TopLevelDecl::Serialize(contract) => Some(contract.clone()),
            _ => None,
        })
        .collect::<Vec<_>>();
    for contract in contracts {
        let Some(pack) = program.declarations.iter().find_map(|declaration| match declaration {
            TopLevelDecl::Pack(pack) if pack.name == contract.source_type.name => Some(pack),
            _ => None,
        }) else {
            continue;
        };
        let Some(PackStorage::ByteArray { capacity, .. }) = Some(&pack.storage) else {
            continue;
        };
        program.declarations.push(TopLevelDecl::Verb(generated_encoder(
            &contract,
            &pack.name,
            *capacity,
            contract.span,
        )));
    }
}

pub(crate) fn append_generated_serialization_decoders(program: &mut Program) {
    let contracts = program
        .declarations
        .iter()
        .filter_map(|declaration| match declaration {
            TopLevelDecl::Serialize(contract) => Some(contract.clone()),
            _ => None,
        })
        .collect::<Vec<_>>();
    for contract in contracts {
        let Some(pack) = program.declarations.iter().find_map(|declaration| match declaration {
            TopLevelDecl::Pack(pack) if pack.name == contract.source_type.name => Some(pack),
            _ => None,
        }) else {
            continue;
        };
        let Some(PackStorage::ByteArray { capacity, .. }) = Some(&pack.storage) else {
            continue;
        };
        program.declarations.push(TopLevelDecl::Verb(generated_decoder(
            &contract,
            &pack.name,
            *capacity,
            contract.span,
        )));
    }
}

/// REQ-CG-0048: the generated verb owns its nodes, which take their identities from it.
fn generated_encoder(
    contract: &SerializeDecl,
    source_type: &str,
    capacity: u64,
    span: SourceSpan,
) -> VerbDecl {
    let pack_type =
        type_name_with_identity(source_type, contract.source_type.resolved_identity(), span);
    let output_type = type_name("Buffer", span);
    let mut node_ids = NodeIds::default();
    let ids = &mut node_ids;
    let return_type = result_type("u32", span);
    let mut statements = Vec::new();
    for index in 0..capacity {
        statements.push(append_guard(index, statement_span(span, statements.len()), ids));
    }
    statements.push(Stmt::Return {
        value: result_ok(
            &type_name("u32", span),
            integer(capacity, Some("u32"), span, ids),
            span,
            ids,
        ),
        span,
        id: ids.fresh(),
    });
    let name = format!("{}_encode", contract.name.to_ascii_lowercase());
    let identity = contract.verb_identity(&name);
    VerbDecl {
        is_open: false,
        doc: Some(GENERATED_DOC.to_owned()),
        contract: None,
        metadata: Vec::new(),
        name,
        generic_parameters: Vec::new(),
        instance: None,
        params: vec![
            parameter(Role::Abs, "value", pack_type, span),
            parameter(Role::Ins, "output", output_type, span),
        ],
        return_type: Some(ReturnType { access: ReturnAccess::Owned, ty: return_type, span }),
        span: verb_span(span, &statements),
        body: Block { span: verb_span(span, &statements), statements, id: ids.fresh() },
        identity,
        node_ids,
    }
}

/// REQ-CG-0048: the generated verb owns its nodes, which take their identities from it.
fn generated_decoder(
    contract: &SerializeDecl,
    source_type: &str,
    capacity: u64,
    span: SourceSpan,
) -> VerbDecl {
    let mut node_ids = NodeIds::default();
    let ids = &mut node_ids;
    let mut statements =
        decoder_prefix(source_type, contract.source_type.resolved_identity(), capacity, span, ids);
    statements.push(version_guard(contract, statement_span(span, statements.len()), ids));
    statements.push(checksum_guard(contract, statement_span(span, statements.len()), ids));
    append_decoder_assignments(&mut statements, capacity, span, ids);
    let decoded =
        type_name_with_identity(source_type, contract.source_type.resolved_identity(), span);
    let value = identifier("decoded", span, ids);
    statements.push(Stmt::Return {
        value: result_ok(&decoded, value, span, ids),
        span,
        id: ids.fresh(),
    });
    let name = format!("{}_decode", contract.name.to_ascii_lowercase());
    let identity = contract.verb_identity(&name);
    VerbDecl {
        is_open: false,
        doc: Some(GENERATED_DOC.to_owned()),
        contract: None,
        metadata: Vec::new(),
        name,
        generic_parameters: Vec::new(),
        instance: None,
        params: vec![
            parameter(Role::Abs, "input", type_name("Buffer", span), span),
            parameter(Role::Abs, "expected_version", type_name("u16", span), span),
        ],
        return_type: Some(ReturnType {
            access: ReturnAccess::Owned,
            ty: result_type_with_value(&decoded, span),
            span,
        }),
        span: verb_span(span, &statements),
        body: Block { span: verb_span(span, &statements), statements, id: ids.fresh() },
        identity,
        node_ids,
    }
}

/// REQ-OWN-0090: the generated intrinsic call writes the role of its buffer, as a written
/// call does.
fn decoder_prefix(
    source_type: &str,
    source_identity: Option<&crate::ast::DeclarationIdentity>,
    capacity: u64,
    contract_span: SourceSpan,
    ids: &mut NodeIds,
) -> Vec<Stmt> {
    let span = statement_span(contract_span, 0);
    let mut statements = vec![Stmt::OwnerDecl {
        origin: crate::ast::BindingOrigin::Written,
        role: Role::Erg,
        name: "input_length".to_owned(),
        ty: Some("Int".to_owned()),
        resolved_type: Some(crate::ast::TypeName::builtin("Int", Vec::new(), None, span)),
        initializer: Expr::Call {
            callee: "buffer_length".to_owned(),
            resolved_type: None,
            generic_arguments: Vec::new(),
            arguments: vec![argument(None, Role::Abs, identifier("input", span, ids))],
            span,
            id: ids.fresh(),
        },
        span,
        id: ids.fresh(),
    }];
    let span = statement_span(contract_span, statements.len());
    let source = type_name_with_identity(source_type, source_identity, span);
    statements.push(short_input_guard(&source, capacity, span, ids));
    let span = statement_span(contract_span, statements.len());
    let spans = (span, SourceSpan::new(span.end, span.end));
    statements.push(Stmt::OwnerDecl {
        origin: crate::ast::BindingOrigin::Written,
        role: Role::Erg,
        name: "decoded".to_owned(),
        ty: None,
        resolved_type: None,
        initializer: pack_zero_value(source_type, source_identity, capacity, spans, ids),
        span,
        id: ids.fresh(),
    });
    statements
}

/// The statement that returns `InvalidLayout` when the input holds fewer than `capacity` bytes.
fn short_input_guard(
    source: &TypeName,
    capacity: u64,
    span: SourceSpan,
    ids: &mut NodeIds,
) -> Stmt {
    Stmt::If {
        condition: Expr::Binary {
            left: Box::new(identifier("input_length", span, ids)),
            operator: BinaryOp::LessThan,
            right: Box::new(integer(capacity, None, span, ids)),
            span,
            id: ids.fresh(),
        },
        then_branch: Block {
            statements: vec![Stmt::Return {
                value: result_err(source, "InvalidLayout", span, ids),
                span,
                id: ids.fresh(),
            }],
            span,
            id: ids.fresh(),
        },
        else_branch: None,
        span,
        id: ids.fresh(),
    }
}

fn version_guard(contract: &SerializeDecl, span: SourceSpan, ids: &mut NodeIds) -> Stmt {
    let offset = contract
        .sections
        .iter()
        .find_map(|section| match section {
            crate::ast::SerializeSection::Version { offset, .. } => Some(*offset),
            _ => None,
        })
        .unwrap_or(0);
    Stmt::If {
        condition: Expr::Binary {
            left: Box::new(version_value(contract, offset, span, ids)),
            operator: BinaryOp::NotEquals,
            right: Box::new(identifier("expected_version", span, ids)),
            span,
            id: ids.fresh(),
        },
        then_branch: Block {
            statements: vec![Stmt::Return {
                value: result_err(&contract.source_type, "InvalidVersion", span, ids),
                span,
                id: ids.fresh(),
            }],
            span,
            id: ids.fresh(),
        },
        else_branch: None,
        span,
        id: ids.fresh(),
    }
}

fn checksum_guard(contract: &SerializeDecl, span: SourceSpan, ids: &mut NodeIds) -> Stmt {
    let call = Expr::Call {
        callee: format!("{}_validate", contract.name.to_ascii_lowercase()),
        resolved_type: None,
        generic_arguments: Vec::new(),
        arguments: vec![
            argument(Some("frame"), Role::Abs, identifier("input", span, ids)),
            argument(
                Some("expected_version"),
                Role::Abs,
                identifier("expected_version", span, ids),
            ),
        ],
        span,
        id: ids.fresh(),
    };
    Stmt::If {
        condition: Expr::Binary {
            left: Box::new(call),
            operator: BinaryOp::Equals,
            right: Box::new(integer(0, None, span, ids)),
            span,
            id: ids.fresh(),
        },
        then_branch: Block {
            statements: vec![Stmt::Return {
                value: result_err(&contract.source_type, "InvalidChecksum", span, ids),
                span,
                id: ids.fresh(),
            }],
            span,
            id: ids.fresh(),
        },
        else_branch: None,
        span,
        id: ids.fresh(),
    }
}

fn version_value(
    contract: &SerializeDecl,
    offset: u16,
    span: SourceSpan,
    ids: &mut NodeIds,
) -> Expr {
    let first = cast_u16(input_byte(u64::from(offset), span, ids), span, ids);
    let second = cast_u16(input_byte(u64::from(offset.saturating_add(1)), span, ids), span, ids);
    let (high, low) = match contract.endianness {
        crate::ast::LayoutEndianness::Little => (second, first),
        crate::ast::LayoutEndianness::Big => (first, second),
    };
    Expr::Binary {
        left: Box::new(Expr::Binary {
            left: Box::new(high),
            operator: BinaryOp::ShiftLeft,
            right: Box::new(integer(8, Some("u16"), span, ids)),
            span,
            id: ids.fresh(),
        }),
        operator: BinaryOp::BitwiseOr,
        right: Box::new(low),
        span,
        id: ids.fresh(),
    }
}

fn cast_u16(expression: Expr, span: SourceSpan, ids: &mut NodeIds) -> Expr {
    Expr::Cast {
        expression: Box::new(expression),
        target: type_name("u16", span),
        span,
        id: ids.fresh(),
    }
}

fn append_decoder_assignments(
    statements: &mut Vec<Stmt>,
    capacity: u64,
    contract: SourceSpan,
    ids: &mut NodeIds,
) {
    for index in 0..capacity {
        let span = statement_span(contract, statements.len());
        statements.push(Stmt::Assignment {
            target: Place::Index {
                target: Box::new(Place::Field {
                    object: Box::new(Place::Binding {
                        name: "decoded".to_owned(),
                        span,
                        id: ids.fresh(),
                    }),
                    field: "storage".to_owned(),
                    span,
                    id: ids.fresh(),
                }),
                index: Box::new(integer(index, None, span, ids)),
                span,
                id: ids.fresh(),
            },
            value: input_byte(index, span, ids),
            span,
            id: ids.fresh(),
        });
    }
}

/// REQ-OWN-0090: the generated intrinsic call writes the role of its buffer, as a written
/// call does.
fn append_guard(index: u64, span: SourceSpan, ids: &mut NodeIds) -> Stmt {
    let call = Expr::Call {
        callee: "append".to_owned(),
        resolved_type: None,
        generic_arguments: Vec::new(),
        arguments: vec![
            argument(None, Role::Ins, identifier("output", span, ids)),
            inferred_argument(storage_byte(index, span, ids)),
        ],
        span,
        id: ids.fresh(),
    };
    Stmt::If {
        condition: Expr::Binary {
            left: Box::new(Expr::Cast {
                expression: Box::new(call),
                target: TypeName::builtin("u8", Vec::new(), None, span),
                span,
                id: ids.fresh(),
            }),
            operator: BinaryOp::NotEquals,
            right: Box::new(integer(1, Some("u8"), span, ids)),
            span,
            id: ids.fresh(),
        },
        then_branch: Block {
            statements: vec![Stmt::Return {
                value: result_err(&type_name("u32", span), "BufferTooSmall", span, ids),
                span,
                id: ids.fresh(),
            }],
            span,
            id: ids.fresh(),
        },
        else_branch: None,
        span,
        id: ids.fresh(),
    }
}
