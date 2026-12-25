use std::collections::BTreeMap;

use super::analyzer::{Analyzer, canonical_type_name, expression_span, is_integer_type_name};
use super::calls::shapes::integer_literal_takes_type;
use super::errors::{ConstantError, PackLayoutError, SemanticError, SemanticErrorKind};
use super::model::{PackFieldContract, PackLayoutContract};
use crate::ast::{
    Expr, Node, PackDecl, PackField, PackStorage, PrimitiveType, Program, Role, TopLevelDecl,
    TypeName, primitive_type,
};
use crate::lexer::SourceSpan;

type PackCoverage = (Vec<bool>, Vec<(u16, u16)>);

impl Analyzer {
    pub(super) fn validate_pack_declarations(
        &mut self,
        program: &Program,
    ) -> Result<(), SemanticError> {
        for declaration in &program.declarations {
            let TopLevelDecl::Pack(pack) = declaration else { continue };
            self.declared_types.declare(pack.identity, &pack.name);
            let mut resolved_pack = pack.clone();
            resolve_pack_offsets(&mut resolved_pack, &self.constant_initializers)?;
            let contract = validate_pack(&resolved_pack)?;
            self.record_nodes(|analyzer| analyzer.validate_pack_defaults(&resolved_pack))?;
            if self.pack_types.insert(resolved_pack.name.clone(), resolved_pack).is_some() {
                return Err(SemanticError {
                    kind: SemanticErrorKind::DuplicatePackName { name: pack.name.clone() },
                    span: pack.span,
                });
            }
            self.model.pack_layouts.push(contract);
        }
        Ok(())
    }

    pub(super) fn validate_pack_literal(
        &mut self,
        name: &str,
        fields: &[crate::ast::StructFieldInit],
        span: crate::lexer::SourceSpan,
    ) -> Result<(), SemanticError> {
        let Some(pack) = self.pack_types.get(name).cloned() else {
            return Err(SemanticError {
                kind: SemanticErrorKind::UnknownType { name: name.to_owned() },
                span,
            });
        };
        let storage = self.validate_pack_literal_fields(name, fields, span)?;
        self.visit_expression_with_expected(&storage.value, Some(pack.storage.type_name()))?;
        self.validate_pack_value(
            (name, "storage"),
            pack.storage.type_name(),
            &storage.value,
            storage.span,
        )
    }

    /// Whether the pack field `field` of `pack`, or its `storage`, of the type `expected` takes
    /// `value`: a value of that type, or a literal that takes it, as a field of a struct does.
    /// REQ-TYPE-0076
    pub(super) fn validate_pack_value(
        &self,
        (pack, field): (&str, &str),
        expected: &TypeName,
        value: &Expr,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        if value.always_leaves() {
            return Ok(());
        }
        let expected_name = canonical_type_name(expected);
        let found = self.expression_type_name(value).unwrap_or_else(|| "unknown".to_owned());
        if found == expected_name || integer_literal_takes_type(&expected_name, value) {
            return self.validate_literal_range(value, expected);
        }
        Err(pack_value_mismatch((pack, field), expected_name, found, span))
    }

    /// Judges the default that the declaration of a field writes as a value that the field
    /// receives. The verbs and the structs of the program are not known here, so a default that uses
    /// one is only told from what is no number. The records of its nodes serve this judgement alone.
    /// REQ-TYPE-0076
    fn validate_pack_defaults(&mut self, pack: &PackDecl) -> Result<(), SemanticError> {
        for field in &pack.fields {
            let Some(value) = &field.default_value else { continue };
            let place = (pack.name.as_str(), field.name.as_str());
            if !needs_declarations(value) {
                self.visit_expression_with_expected(value, Some(&field.ty))?;
                self.validate_pack_value(place, &field.ty, value, expression_span(value))?;
                continue;
            }
            let Some(found) = self.expression_type_name(value) else { continue };
            if !is_integer_type_name(&found) {
                let expected = canonical_type_name(&field.ty);
                return Err(pack_value_mismatch(place, expected, found, field.span));
            }
        }
        Ok(())
    }

    fn validate_pack_literal_fields<'a>(
        &self,
        name: &str,
        fields: &'a [crate::ast::StructFieldInit],
        span: crate::lexer::SourceSpan,
    ) -> Result<&'a crate::ast::StructFieldInit, SemanticError> {
        let storage =
            fields.iter().find(|field| field.name == "storage").ok_or_else(|| SemanticError {
                kind: SemanticErrorKind::MissingStructField {
                    struct_name: name.to_owned(),
                    field: "storage".to_owned(),
                },
                span,
            })?;
        if fields.iter().filter(|field| field.name == "storage").count() != 1 {
            return Err(SemanticError {
                kind: SemanticErrorKind::DuplicateStructField {
                    struct_name: name.to_owned(),
                    field: "storage".to_owned(),
                },
                span: storage.span,
            });
        }
        if let Some(extra) = fields.iter().find(|field| field.name != "storage") {
            return Err(SemanticError {
                kind: SemanticErrorKind::UnknownStructField {
                    struct_name: name.to_owned(),
                    field: extra.name.clone(),
                },
                span: extra.span,
            });
        }
        Ok(storage)
    }

    pub(super) fn pack_field(&self, pack: &str, field: &str) -> Option<&PackField> {
        let pack = pack
            .strip_prefix("abs ")
            .or_else(|| pack.strip_prefix("ins "))
            .or_else(|| pack.strip_prefix("erg "))
            .or_else(|| pack.strip_prefix("dat "))
            .unwrap_or(pack);
        self.pack_types.get(pack)?.fields.iter().find(|candidate| candidate.name == field)
    }
}

/// The fault of a value that a pack field or a `storage` does not take, at the place.
/// REQ-TYPE-0076
fn pack_value_mismatch(
    (pack, field): (&str, &str),
    expected: String,
    found: String,
    span: SourceSpan,
) -> SemanticError {
    SemanticError {
        kind: SemanticErrorKind::StructFieldTypeMismatch {
            struct_name: pack.to_owned(),
            field: field.to_owned(),
            expected,
            found,
        },
        span,
    }
}

fn resolve_pack_offsets(
    pack: &mut PackDecl,
    constants: &BTreeMap<String, Expr>,
) -> Result<(), SemanticError> {
    for field in &mut pack.fields {
        let Some(name) = field.offset_name.as_deref() else { continue };
        let Some(value) = evaluate_constant_name(name, constants, &mut Vec::new())
            .and_then(|value| u16::try_from(value).ok())
        else {
            return Err(SemanticError {
                kind: SemanticErrorKind::Constant(ConstantError::RuntimeDependency {
                    name: name.to_owned(),
                }),
                span: field.span,
            });
        };
        field.offset = value;
    }
    Ok(())
}

pub(super) fn evaluate_constant_name(
    name: &str,
    constants: &BTreeMap<String, Expr>,
    path: &mut Vec<String>,
) -> Option<i128> {
    if path.iter().any(|entry| entry == name) {
        return None;
    }
    let expression = constants.get(name)?;
    path.push(name.to_owned());
    let value = crate::ast::evaluate_constant_expression(expression, &mut |inner| {
        evaluate_constant_name(inner, constants, path)
    });
    path.pop();
    value
}

fn validate_pack(pack: &PackDecl) -> Result<PackLayoutContract, SemanticError> {
    let capacity = storage_capacity(pack)?;
    let (coverage, reserved) = validate_pack_fields(pack, capacity)?;
    validate_full_coverage(pack, &coverage, &reserved)?;
    let storage_bytes = pack.storage.byte_capacity().ok_or_else(|| SemanticError {
        kind: SemanticErrorKind::PackLayout(PackLayoutError::InvalidPackStorage {
            pack: pack.name.clone(),
            ty: pack.storage.type_name().name.clone(),
        }),
        span: pack.storage.span(),
    })?;
    let fields = pack
        .fields
        .iter()
        .map(|field| {
            let width = field_width(pack, field)?;
            Ok(PackFieldContract {
                name: field.name.clone(),
                role: role_name(&field.role).to_owned(),
                ty: field.ty.spelling_key(),
                offset: field.offset,
                width,
                indexed_count: indexed_field_count(field),
                has_default: field.default_value.is_some(),
            })
        })
        .collect::<Result<Vec<_>, SemanticError>>()?;
    Ok(PackLayoutContract {
        name: pack.name.clone(),
        identity: pack.layout_identity(),
        storage: pack.storage.type_name().spelling_key(),
        storage_bytes,
        storage_bits: u64::from(capacity),
        alignment_bytes: pack.storage.alignment_bytes().unwrap_or(1),
        endianness: format!("{:?}", pack.endianness).to_lowercase(),
        fields,
    })
}

fn validate_pack_fields(pack: &PackDecl, capacity: u16) -> Result<PackCoverage, SemanticError> {
    let mut intervals: Vec<(String, u16, u16)> = Vec::new();
    let mut coverage = vec![false; capacity as usize];
    let mut reserved = Vec::new();

    for field in &pack.fields {
        validate_pack_field(pack, field, capacity, &mut intervals, &mut coverage, &mut reserved)?;
    }
    Ok((coverage, reserved))
}

fn validate_pack_field(
    pack: &PackDecl,
    field: &PackField,
    capacity: u16,
    intervals: &mut Vec<(String, u16, u16)>,
    coverage: &mut [bool],
    reserved: &mut Vec<(u16, u16)>,
) -> Result<(), SemanticError> {
    let width = field_width(pack, field)?;
    let end = field
        .offset
        .checked_add(width)
        .ok_or_else(|| out_of_bounds(pack, field, width, capacity))?;
    if end > capacity {
        return Err(out_of_bounds(pack, field, width, capacity));
    }
    validate_pack_overlap(pack, field, end, intervals)?;
    for bit in field.offset..end {
        coverage[bit as usize] = true;
    }
    if field.name == "_reserved" {
        reserved.push((field.offset, end));
    }
    intervals.push((field.name.clone(), field.offset, end));
    Ok(())
}

fn validate_pack_overlap(
    pack: &PackDecl,
    field: &PackField,
    end: u16,
    intervals: &[(String, u16, u16)],
) -> Result<(), SemanticError> {
    let Some((other, start, overlap_end)) =
        intervals.iter().find_map(|(name, start, other_end)| {
            let overlap_start = field.offset.max(*start);
            let overlap_end = end.min(*other_end);
            (overlap_start < overlap_end).then(|| (name.clone(), overlap_start, overlap_end))
        })
    else {
        return Ok(());
    };
    Err(SemanticError {
        kind: SemanticErrorKind::PackLayout(PackLayoutError::PackFieldOverlap {
            pack: pack.name.clone(),
            field: field.name.clone(),
            other,
            start,
            end: overlap_end,
        }),
        span: field.span,
    })
}

fn storage_capacity(pack: &PackDecl) -> Result<u16, SemanticError> {
    if let PackStorage::ByteArray { element, capacity, .. } = &pack.storage {
        if primitive_type(&element.name) != Some(PrimitiveType::Integer { signed: false, width: 8 })
        {
            return Err(SemanticError {
                kind: SemanticErrorKind::PackLayout(PackLayoutError::InvalidPackStorage {
                    pack: pack.name.clone(),
                    ty: element.name.clone(),
                }),
                span: pack.storage.span(),
            });
        }
        let bits = capacity.checked_mul(8).filter(|bits| *bits > 0 && *bits <= u64::from(u16::MAX));
        return bits.map(|bits| bits as u16).ok_or_else(|| SemanticError {
            kind: SemanticErrorKind::PackLayout(PackLayoutError::InvalidPackStorage {
                pack: pack.name.clone(),
                ty: format!("Array[u8, {capacity}]"),
            }),
            span: pack.storage.span(),
        });
    }
    match primitive_type(&pack.storage.type_name().name) {
        Some(PrimitiveType::Integer { signed: false, width })
            if matches!(width, 8 | 16 | 32 | 64 | 128) =>
        {
            Ok(width as u16)
        }
        _ => Err(SemanticError {
            kind: SemanticErrorKind::PackLayout(PackLayoutError::InvalidPackStorage {
                pack: pack.name.clone(),
                ty: pack.storage.type_name().name.clone(),
            }),
            span: pack.storage.span(),
        }),
    }
}

fn field_width(pack: &PackDecl, field: &PackField) -> Result<u16, SemanticError> {
    if let Some(PrimitiveType::Integer { width, .. }) = primitive_type(&field.ty.name) {
        return Ok(width as u16);
    }
    if field.ty.name == "Array" && field.ty.arguments.len() == 2 {
        let Some(PrimitiveType::Integer { width, .. }) =
            primitive_type(&field.ty.arguments[0].name)
        else {
            return Err(invalid_pack_field_type(pack, field));
        };
        let Ok(count) = field.ty.arguments[1].name.parse::<u16>() else {
            return Err(invalid_pack_field_type(pack, field));
        };
        return (width as u16)
            .checked_mul(count)
            .ok_or_else(|| invalid_pack_field_type(pack, field));
    }
    Err(invalid_pack_field_type(pack, field))
}

/// Whether a part of `value` is a call, whatever it performs, or a value of a declared struct.
fn needs_declarations(value: &Expr) -> bool {
    let mut needs = false;
    value.for_each_node(|node| {
        needs |= matches!(
            node,
            Node::Expression(
                Expr::Call { .. }
                    | Expr::DottedCall { .. }
                    | Expr::Constructor { .. }
                    | Expr::StructLit { .. }
            )
        );
    });
    needs
}

fn indexed_field_count(field: &PackField) -> Option<u32> {
    (field.ty.name == "Array" && field.ty.arguments.len() == 2)
        .then(|| field.ty.arguments[1].name.parse::<u32>().ok())
        .flatten()
}

fn invalid_pack_field_type(pack: &PackDecl, field: &PackField) -> SemanticError {
    SemanticError {
        kind: SemanticErrorKind::PackLayout(PackLayoutError::InvalidPackFieldType {
            pack: pack.name.clone(),
            field: field.name.clone(),
            ty: field.ty.name.clone(),
        }),
        span: field.ty.span,
    }
}

fn out_of_bounds(pack: &PackDecl, field: &PackField, width: u16, capacity: u16) -> SemanticError {
    SemanticError {
        kind: SemanticErrorKind::PackLayout(PackLayoutError::PackFieldOutOfBounds {
            pack: pack.name.clone(),
            field: field.name.clone(),
            offset: field.offset,
            width,
            capacity,
        }),
        span: field.span,
    }
}

fn validate_full_coverage(
    pack: &PackDecl,
    coverage: &[bool],
    reserved: &[(u16, u16)],
) -> Result<(), SemanticError> {
    let mut bit = 0;
    while bit < coverage.len() {
        if coverage[bit] {
            bit += 1;
            continue;
        }
        let start = bit as u16;
        while bit < coverage.len() && !coverage[bit] {
            bit += 1;
        }
        let end = bit as u16;
        if !reserved
            .iter()
            .any(|(reserved_start, reserved_end)| *reserved_start <= start && *reserved_end >= end)
        {
            return Err(SemanticError {
                kind: SemanticErrorKind::PackLayout(PackLayoutError::PackUncoveredBits {
                    pack: pack.name.clone(),
                    start,
                    end,
                }),
                span: pack.span,
            });
        }
    }
    Ok(())
}

fn role_name(role: &Role) -> &'static str {
    match role {
        Role::Erg => "erg",
        Role::Abs => "abs",
        Role::Dat => "dat",
        Role::Ins => "ins",
    }
}
