use crate::ast::{
    BinaryOp, Block, Expr, NodeIds, PackStorage, Program, ReturnAccess, ReturnType, Role,
    SerializeDecl, SerializeSection, Stmt, TopLevelDecl, VerbDecl,
};
use crate::lexer::SourceSpan;

use super::generated_values::{parameter, statement_span, verb_span};
use super::migration_values::*;

const GENERATED_DOC: &str = "Compiler-generated fixed-frame serialization wrapper.";

pub(crate) fn append_generated_serialization_migrations(program: &mut Program) {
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
        program.declarations.push(TopLevelDecl::Verb(generated_migration(
            &contract,
            *capacity,
            contract.span,
        )));
    }
}

/// REQ-CG-0048: the generated verb owns its nodes, which take their identities from it.
fn generated_migration(contract: &SerializeDecl, capacity: u64, span: SourceSpan) -> VerbDecl {
    let mut node_ids = NodeIds::default();
    let ids = &mut node_ids;
    let mut statements = vec![
        buffer_length_guard(capacity, statement_span(span, 0), ids),
        empty_output_guard(statement_span(span, 1), ids),
        version_guard(contract, statement_span(span, 2), ids),
        checksum_guard(contract, statement_span(span, 3), ids),
    ];
    append_copy_guards(&mut statements, capacity, span, ids);
    append_version_writes(&mut statements, contract, span, ids);
    append_checksum_write(&mut statements, contract, span, ids);
    statements.push(Stmt::Return { value: result_ok(capacity, span, ids), span, id: ids.fresh() });
    let name = format!("{}_migrate", contract.name.to_ascii_lowercase());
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
            parameter(Role::Abs, "from_version", type_name("u16", span), span),
            parameter(Role::Abs, "to_version", type_name("u16", span), span),
            parameter(Role::Ins, "output", type_name("Buffer", span), span),
        ],
        return_type: Some(ReturnType { access: ReturnAccess::Owned, ty: result_type(span), span }),
        span: verb_span(span, &statements),
        body: Block { span: verb_span(span, &statements), statements, id: ids.fresh() },
        identity,
        node_ids,
    }
}

/// REQ-OWN-0090: the generated intrinsic call writes the role of its buffer, as a written
/// call does.
fn buffer_length_guard(capacity: u64, span: SourceSpan, ids: &mut NodeIds) -> Stmt {
    Stmt::If {
        condition: Expr::Binary {
            left: Box::new(Expr::Call {
                callee: "buffer_length".to_owned(),
                resolved_type: None,
                generic_arguments: Vec::new(),
                arguments: vec![argument(None, Role::Abs, identifier("input", span, ids))],
                span,
                id: ids.fresh(),
            }),
            operator: BinaryOp::LessThan,
            right: Box::new(integer(capacity, None, span, ids)),
            span,
            id: ids.fresh(),
        },
        then_branch: return_block("InvalidLayout", span, ids),
        else_branch: None,
        span,
        id: ids.fresh(),
    }
}

/// REQ-OWN-0090: the generated intrinsic call writes the role of its buffer, as a written
/// call does.
fn empty_output_guard(span: SourceSpan, ids: &mut NodeIds) -> Stmt {
    Stmt::If {
        condition: Expr::Binary {
            left: Box::new(Expr::Call {
                callee: "buffer_length".to_owned(),
                resolved_type: None,
                generic_arguments: Vec::new(),
                arguments: vec![argument(None, Role::Abs, identifier("output", span, ids))],
                span,
                id: ids.fresh(),
            }),
            operator: BinaryOp::NotEquals,
            right: Box::new(integer(0, None, span, ids)),
            span,
            id: ids.fresh(),
        },
        then_branch: return_block("InvalidLayout", span, ids),
        else_branch: None,
        span,
        id: ids.fresh(),
    }
}

fn version_guard(contract: &SerializeDecl, span: SourceSpan, ids: &mut NodeIds) -> Stmt {
    let offset = version_offset(contract);
    Stmt::If {
        condition: Expr::Binary {
            left: Box::new(version_value(contract, "input", offset, span, ids)),
            operator: BinaryOp::NotEquals,
            right: Box::new(identifier("from_version", span, ids)),
            span,
            id: ids.fresh(),
        },
        then_branch: return_block("InvalidVersion", span, ids),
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
            named("frame", Role::Abs, identifier("input", span, ids)),
            named("expected_version", Role::Abs, identifier("from_version", span, ids)),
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
        then_branch: return_block("InvalidChecksum", span, ids),
        else_branch: None,
        span,
        id: ids.fresh(),
    }
}

/// REQ-OWN-0090: the generated intrinsic call writes the role of its buffer, as a written
/// call does.
fn append_copy_guards(
    statements: &mut Vec<Stmt>,
    capacity: u64,
    contract: SourceSpan,
    ids: &mut NodeIds,
) {
    for index in 0..capacity {
        let span = statement_span(contract, statements.len());
        let append = Expr::Call {
            callee: "append".to_owned(),
            resolved_type: None,
            generic_arguments: Vec::new(),
            arguments: vec![
                argument(None, Role::Ins, identifier("output", span, ids)),
                inferred(input_byte(index, span, ids)),
            ],
            span,
            id: ids.fresh(),
        };
        statements.push(Stmt::If {
            condition: Expr::Binary {
                left: Box::new(Expr::Cast {
                    expression: Box::new(append),
                    target: type_name("u8", span),
                    span,
                    id: ids.fresh(),
                }),
                operator: BinaryOp::NotEquals,
                right: Box::new(integer(1, Some("u8"), span, ids)),
                span,
                id: ids.fresh(),
            },
            then_branch: return_block("BufferTooSmall", span, ids),
            else_branch: None,
            span,
            id: ids.fresh(),
        });
    }
}

fn append_version_writes(
    statements: &mut Vec<Stmt>,
    contract: &SerializeDecl,
    span: SourceSpan,
    ids: &mut NodeIds,
) {
    let offset = version_offset(contract);
    let low = cast_u8(identifier("to_version", span, ids), span, ids);
    let high = cast_u8(
        Expr::Binary {
            left: Box::new(identifier("to_version", span, ids)),
            operator: BinaryOp::ShiftRight,
            right: Box::new(integer(8, Some("u16"), span, ids)),
            span,
            id: ids.fresh(),
        },
        span,
        ids,
    );
    let values = match contract.endianness {
        crate::ast::LayoutEndianness::Little => [low, high],
        crate::ast::LayoutEndianness::Big => [high, low],
    };
    for (index, value) in values.into_iter().enumerate() {
        let span = statement_span(span, statements.len());
        statements.push(assign_output(offset.saturating_add(index as u16), value, span, ids));
    }
}

fn append_checksum_write(
    statements: &mut Vec<Stmt>,
    contract: &SerializeDecl,
    contract_span: SourceSpan,
    ids: &mut NodeIds,
) {
    let Some((start, end, offset)) = checksum_section(contract) else { return };
    let span = statement_span(contract_span, statements.len());
    statements.push(Stmt::OwnerDecl {
        origin: crate::ast::BindingOrigin::Written,
        role: Role::Erg,
        name: "checksum".to_owned(),
        ty: Some("i64".to_owned()),
        resolved_type: Some(crate::ast::TypeName::builtin("i64", Vec::new(), None, span)),
        initializer: cast_i64(
            Expr::Call {
                callee: "crc32".to_owned(),
                resolved_type: None,
                generic_arguments: Vec::new(),
                arguments: vec![
                    named("buffer", Role::Abs, identifier("output", span, ids)),
                    named("start", Role::Abs, integer(i64::from(start) as u64, None, span, ids)),
                    named("end", Role::Abs, integer(i64::from(end) as u64, None, span, ids)),
                ],
                span,
                id: ids.fresh(),
            },
            span,
            ids,
        ),
        span,
        id: ids.fresh(),
    });
    for index in 0..4u16 {
        let span = statement_span(contract_span, statements.len());
        let shifted = masked_checksum_byte(index, span, ids);
        statements.push(assign_output(
            offset.saturating_add(index),
            cast_u8(shifted, span, ids),
            span,
            ids,
        ));
    }
}

fn masked_checksum_byte(index: u16, span: SourceSpan, ids: &mut NodeIds) -> Expr {
    Expr::Binary {
        left: Box::new(Expr::Binary {
            left: Box::new(identifier("checksum", span, ids)),
            operator: BinaryOp::ShiftRight,
            right: Box::new(integer(u64::from(index) * 8, Some("u8"), span, ids)),
            span,
            id: ids.fresh(),
        }),
        operator: BinaryOp::BitwiseAnd,
        right: Box::new(integer(255, Some("i64"), span, ids)),
        span,
        id: ids.fresh(),
    }
}

fn assign_output(index: u16, value: Expr, span: SourceSpan, ids: &mut NodeIds) -> Stmt {
    Stmt::Assignment {
        target: crate::ast::Place::Index {
            target: Box::new(crate::ast::Place::Binding {
                name: "output".to_owned(),
                span,
                id: ids.fresh(),
            }),
            index: Box::new(integer(u64::from(index), None, span, ids)),
            span,
            id: ids.fresh(),
        },
        value,
        span,
        id: ids.fresh(),
    }
}

fn version_value(
    contract: &SerializeDecl,
    binding: &str,
    offset: u16,
    span: SourceSpan,
    ids: &mut NodeIds,
) -> Expr {
    let first = cast_u16(input_byte_for(binding, offset, span, ids), span, ids);
    let second = cast_u16(input_byte_for(binding, offset.saturating_add(1), span, ids), span, ids);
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

fn return_block(variant: &str, span: SourceSpan, ids: &mut NodeIds) -> Block {
    Block {
        statements: vec![Stmt::Return {
            value: result_err(variant, span, ids),
            span,
            id: ids.fresh(),
        }],
        span,
        id: ids.fresh(),
    }
}

fn result_err(variant: &str, span: SourceSpan, ids: &mut NodeIds) -> Expr {
    Expr::Constructor {
        enum_type: Some(result_type(span)),
        variant: "Err".to_owned(),
        arguments: vec![argument(
            None,
            Role::Erg,
            Expr::Constructor {
                enum_type: Some(crate::ast::TypeName::builtin(
                    "SerializationError",
                    Vec::new(),
                    None,
                    span,
                )),
                variant: variant.to_owned(),
                arguments: Vec::new(),
                parentheses: false,
                span,
                id: ids.fresh(),
            },
        )],
        parentheses: true,
        span,
        id: ids.fresh(),
    }
}

fn result_ok(value: u64, span: SourceSpan, ids: &mut NodeIds) -> Expr {
    Expr::Constructor {
        enum_type: Some(result_type(span)),
        variant: "Ok".to_owned(),
        arguments: vec![argument(None, Role::Erg, integer(value, Some("u32"), span, ids))],
        parentheses: true,
        span,
        id: ids.fresh(),
    }
}

fn checksum_section(contract: &SerializeDecl) -> Option<(u16, u16, u16)> {
    contract.sections.iter().find_map(|section| match section {
        SerializeSection::Checksum { start, end, offset, .. } => Some((*start, *end, *offset)),
        _ => None,
    })
}

fn version_offset(contract: &SerializeDecl) -> u16 {
    contract
        .sections
        .iter()
        .find_map(|section| match section {
            SerializeSection::Version { offset, .. } => Some(*offset),
            _ => None,
        })
        .unwrap_or(0)
}

fn input_byte(index: u64, span: SourceSpan, ids: &mut NodeIds) -> Expr {
    input_byte_for("input", u16::try_from(index).unwrap_or(u16::MAX), span, ids)
}

fn input_byte_for(binding: &str, index: u16, span: SourceSpan, ids: &mut NodeIds) -> Expr {
    Expr::Index {
        target: Box::new(identifier(binding, span, ids)),
        index: Box::new(integer(u64::from(index), None, span, ids)),
        span,
        id: ids.fresh(),
    }
}
