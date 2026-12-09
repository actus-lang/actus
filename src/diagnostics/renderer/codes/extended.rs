use crate::semantic::{
    ArenaHolderError, ConstantError, LocalArenaEscape, RoleMethodError, ScalarViewTypeError,
    SemanticErrorKind,
};

use super::{console_form, dotted_call, duplicate_performance, packing};

pub(super) fn extended_semantic_message(kind: &SemanticErrorKind) -> Option<String> {
    dynamic_role_message(kind)
        .or_else(|| constant_message(kind))
        .or_else(|| enum_semantic_message(kind))
        .or_else(|| guard_semantic_message(kind))
        .or_else(|| struct_semantic_message(kind))
        .or_else(|| packing::message(kind))
        .or_else(|| console_form::message(kind))
        .or_else(|| dotted_call::message(kind))
        .or_else(|| duplicate_performance::message(kind))
        .or_else(|| serialization_message(kind))
        .or_else(|| arena_semantic_message(kind))
        .or_else(|| array_semantic_message(kind))
        .or_else(|| operator_semantic_message(kind))
        .or_else(|| type_semantic_message(kind))
}

fn dynamic_role_message(kind: &SemanticErrorKind) -> Option<String> {
    let message = match kind {
        SemanticErrorKind::DynamicRequiresAbs { parameter } => {
            format!("dynamic parameter `{parameter}` must use the `abs` role")
        }
        SemanticErrorKind::InvalidBindingRole { name, role } => {
            format!(
                "`{name}` cannot be declared with the `{role}` role: `{role}` is an instrument lent for one call, so it is valid only on a parameter and at a call site; declare a local binding with `erg`"
            )
        }
        SemanticErrorKind::AmbiguousReceiverCall { callee, candidates } => {
            format!(
                "call of `{callee}` is ambiguous: more than one verb or role method takes the type of its `self` argument: {}",
                candidates.join("; ")
            )
        }
        SemanticErrorKind::UnknownDynamicRole { name } => format!("unknown dynamic role `{name}`"),
        SemanticErrorKind::DynamicRoleMismatch { role, found } => {
            format!("type `{found}` has no performance implementation for dynamic role `{role}`")
        }
        _ => return None,
    };
    Some(message)
}

fn constant_message(kind: &SemanticErrorKind) -> Option<String> {
    let message = match kind {
        SemanticErrorKind::DuplicateConstantName { name } => {
            format!("duplicate constant declaration `{name}`")
        }
        SemanticErrorKind::Constant(ConstantError::Cycle { name }) => {
            format!("constant `{name}` participates in a cyclic initializer")
        }
        SemanticErrorKind::AssignToConstant { name } => format!(
            "cannot assign to constant `{name}`: constants are fixed at compile time; declare an `erg` binding for a value that changes"
        ),
        _ => return None,
    };
    Some(message)
}

fn serialization_message(kind: &SemanticErrorKind) -> Option<String> {
    let SemanticErrorKind::InvalidSerializationContract { contract, reason } = kind else {
        return None;
    };
    Some(format!("invalid serialization contract `{contract}`: {reason}"))
}

fn operator_semantic_message(kind: &SemanticErrorKind) -> Option<String> {
    let message = match kind {
        SemanticErrorKind::PrintIntegerTooWide { callee, type_name } => format!(
            "`{callee}(int:)` prints integers up to 64 bits; `{type_name}` is wider, cast it to a 64-bit type first"
        ),
        SemanticErrorKind::InvalidPrimitiveCast { source, target } => {
            format!("cannot cast `{source}` to `{target}`; casts convert between integer types")
        }
        SemanticErrorKind::PrimitiveCastOutOfRange { target, literal } => {
            format!("literal `{literal}` is outside the range of `{target}` in a cast")
        }
        SemanticErrorKind::Constant(ConstantError::RemainderByZero) => {
            "constant remainder divisor is zero".to_owned()
        }
        SemanticErrorKind::Constant(ConstantError::ArithmeticOverflow { operator, ty })
            if operator == "/" =>
        {
            format!("constant `/` overflows `{ty}`; the minimum value divided by `-1` does not fit")
        }
        SemanticErrorKind::Constant(ConstantError::ArithmeticOverflow { operator, ty }) => format!(
            "constant `{operator}` overflows `{ty}`; use `{operator}%` to wrap or `{operator}|` to saturate"
        ),
        SemanticErrorKind::MixedIntegerOperands { operator, left, right } => format!(
            "operands of `{operator}` must have the same integer type, found `{left}` and `{right}`; convert one side explicitly with `as`"
        ),
        SemanticErrorKind::VoidValue { callee } => format!(
            "`{callee}` returns nothing, so its call has no value to bind or use; call it as a statement on its own"
        ),
        SemanticErrorKind::Constant(ConstantError::ShiftCountOutOfRange { count, width }) => {
            format!("constant shift count `{count}` is outside the valid range `0..{width}`")
        }
        SemanticErrorKind::Constant(ConstantError::RuntimeDependency { name }) => {
            format!("constant `{name}` must use a compile-time expression")
        }
        _ => return None,
    };
    Some(message)
}

/// The E1077 message for an arena a verb created that leaves the verb: it
/// names the arena, the holder that holds it and the place it is stored into.
fn local_arena_escape_message(escape: &LocalArenaEscape) -> String {
    let arena = &escape.arena;
    let subject = match &escape.holder {
        Some(holder) => format!("`{holder}` holds arena `{arena}`, which is local to this verb"),
        None => format!("arena `{arena}` is local to this verb"),
    };
    match &escape.destination {
        Some(destination) => {
            format!("{subject}, and cannot be stored into `{destination}`, which the caller owns")
        }
        None => format!("{subject}, and cannot be returned"),
    }
}

fn arena_semantic_message(kind: &SemanticErrorKind) -> Option<String> {
    let message = match kind {
        SemanticErrorKind::InvalidArenaCapacity { capacity } => {
            format!("arena capacity `{capacity}` must be a positive compile-time byte count")
        }
        SemanticErrorKind::ArenaReferenceEscape { name } => {
            format!("arena-derived reference `{name}` cannot escape its arena scope")
        }
        SemanticErrorKind::ArenaHolder(ArenaHolderError::LocalArena(escape)) => {
            local_arena_escape_message(escape)
        }
        SemanticErrorKind::CrossArenaReference { name } => {
            format!("value `{name}` belongs to a different arena provenance")
        }
        SemanticErrorKind::ArenaReferenceLive { arena, reference } => {
            format!("cannot move or drop arena `{arena}` while reference `{reference}` is live")
        }
        SemanticErrorKind::ArenaReferenceReleased { arena, reference } => {
            format!("`{reference}` is used after arena `{arena}` was moved or dropped")
        }
        SemanticErrorKind::ArenaHolder(ArenaHolderError::FieldRole { struct_name, field }) => {
            format!(
                "field `{field}` of `{struct_name}` holds an arena, so it must be declared `erg`"
            )
        }
        SemanticErrorKind::ArenaHolder(ArenaHolderError::SelfReference { holder, field }) => {
            format!(
                "field `{field}` of `{holder}` cannot hold a value placed in the arena of `{holder}` or a view of one"
            )
        }
        _ => return None,
    };
    Some(message)
}

fn array_semantic_message(kind: &SemanticErrorKind) -> Option<String> {
    let message = match kind {
        SemanticErrorKind::InvalidArrayCapacity { capacity } => {
            format!("array capacity `{capacity}` must be a positive compile-time integer")
        }
        SemanticErrorKind::InvalidRegionElementType { element } => {
            format!("region element type `{element}` must have a fixed native size")
        }
        SemanticErrorKind::InvalidIndexType { found } => {
            format!("array index must be an integer, found `{found}`")
        }
        SemanticErrorKind::IndexOutOfBounds { index, capacity } => {
            format!("array index `{index}` is outside capacity `{capacity}`")
        }
        SemanticErrorKind::NonIndexableTarget { found } => {
            format!("cannot index value of type `{found}`")
        }
        SemanticErrorKind::IndexedElementTypeMismatch { expected, found } => {
            format!("indexed element type mismatch: expected `{expected}`, found `{found}`")
        }
        _ => return None,
    };
    Some(message)
}

fn enum_semantic_message(kind: &SemanticErrorKind) -> Option<String> {
    enum_declaration_message(kind).or_else(|| enum_pattern_message(kind))
}

fn enum_declaration_message(kind: &SemanticErrorKind) -> Option<String> {
    enum_type_message(kind).or_else(|| enum_variant_message(kind))
}

fn enum_type_message(kind: &SemanticErrorKind) -> Option<String> {
    let message = match kind {
        SemanticErrorKind::EmptyEnum { name } => {
            format!("enum `{name}` must declare at least one variant")
        }
        SemanticErrorKind::RecursiveType { name } => {
            format!("recursive type `{name}` requires indirection")
        }
        _ => return None,
    };
    Some(message)
}

fn enum_variant_message(kind: &SemanticErrorKind) -> Option<String> {
    let message = match kind {
        SemanticErrorKind::UnknownEnumVariant { enum_name, variant } => {
            format!("unknown variant `{variant}` for enum `{enum_name}`")
        }
        SemanticErrorKind::EnumVariantArgumentCount { enum_name, variant, expected, found } => {
            format!(
                "wrong argument count for `{enum_name}.{variant}`: expected {expected}, found {found}"
            )
        }
        SemanticErrorKind::EnumVariantArgumentName { enum_name, variant, name } => {
            format!("unknown field `{name}` for variant `{enum_name}.{variant}`")
        }
        SemanticErrorKind::EnumVariantArgumentUnnamed { enum_name, variant } => {
            format!(
                "variant `{enum_name}.{variant}` takes named fields; write each argument as `name: value`"
            )
        }
        SemanticErrorKind::EnumVariantArgumentTypeMismatch {
            variant,
            parameter,
            expected,
            found,
        } => {
            format!(
                "type mismatch for variant `{variant}` field `{parameter}`: expected `{expected}`, found `{found}`"
            )
        }
        _ => return None,
    };
    Some(message)
}

fn enum_pattern_message(kind: &SemanticErrorKind) -> Option<String> {
    let message = match kind {
        SemanticErrorKind::NonExhaustiveMatch { subject, missing } => {
            format!("non-exhaustive match on `{subject}`; missing: {}", missing.join(", "))
        }
        SemanticErrorKind::UnreachablePattern { pattern } => {
            format!("unreachable pattern `{pattern}`")
        }
        SemanticErrorKind::DuplicatePattern { pattern } => format!("duplicate pattern `{pattern}`"),
        SemanticErrorKind::PatternTypeMismatch { expected, found } => {
            format!("pattern type mismatch: expected `{expected}`, found `{found}`")
        }
        SemanticErrorKind::InvalidCaseRole { mode, subject } => {
            format!("cannot use `{mode}` case deconstruction on `{subject}`")
        }
        SemanticErrorKind::InvalidMutation { name } => {
            format!("cannot mutate read-only binding `{name}`")
        }
        _ => return None,
    };
    Some(message)
}

fn guard_semantic_message(kind: &SemanticErrorKind) -> Option<String> {
    let message = match kind {
        SemanticErrorKind::InvalidGuardAccess { name } => format!(
            "case guard `{name}` must be read-only: a guard may read bindings and call verbs whose parameters are all `abs`; bind anything else before the `case`"
        ),
        SemanticErrorKind::GuardTypeMismatch { found } => {
            format!("case guard must return `Bool`, found `{found}`")
        }
        SemanticErrorKind::ConditionTypeMismatch { found } => {
            format!("`if` condition must be `Bool`, found `{found}`")
        }
        SemanticErrorKind::BranchStateMismatch { name, construct, expected, found } => {
            format!(
                "{} leave `{name}` in different states: {expected} on one path, {found} on another",
                construct.paths()
            )
        }
        SemanticErrorKind::HeldBranchMismatch { name, construct } => format!(
            "{} leave `{name}` in different states: on one path it holds a fresh value that only \
             `{name}` holds and that its scope releases, on another it only observes a value \
             another owner holds; write the difference, for example an `erg` binding that owns \
             the fresh value and an `abs` binding for the view",
            construct.paths()
        ),
        _ => return None,
    };
    Some(message)
}

fn struct_semantic_message(kind: &SemanticErrorKind) -> Option<String> {
    struct_declaration_message(kind).or_else(|| struct_field_message(kind))
}

fn struct_declaration_message(kind: &SemanticErrorKind) -> Option<String> {
    let message = match kind {
        SemanticErrorKind::DuplicateStructName { name } => {
            format!("duplicate struct declaration `{name}`")
        }
        SemanticErrorKind::DuplicatePackName { name } => {
            format!("duplicate pack declaration `{name}`")
        }
        SemanticErrorKind::InvalidReprC { declaration, address_type: Some(address), .. } => {
            format!(
                "`{declaration}` cannot be the target of `{address}`; declare it `meta volatile`"
            )
        }
        SemanticErrorKind::InvalidReprC { declaration, reason, .. } => {
            format!("invalid `repr(C)` declaration `{declaration}`: {reason}")
        }
        SemanticErrorKind::InvalidCopyType { declaration, reason } => {
            format!("`meta copy` on `{declaration}` is invalid: {reason}")
        }
        _ => return None,
    };
    Some(message)
}

fn struct_field_message(kind: &SemanticErrorKind) -> Option<String> {
    let message = match kind {
        SemanticErrorKind::DuplicateStructField { struct_name, field } => {
            format!("duplicate field `{field}` in struct `{struct_name}`")
        }
        SemanticErrorKind::UnknownStructField { struct_name, field } => {
            format!("unknown field `{field}` on struct `{struct_name}`")
        }
        SemanticErrorKind::MissingStructField { struct_name, field } => {
            format!("missing field `{field}` in `{struct_name}` initializer")
        }
        SemanticErrorKind::StructFieldTypeMismatch { struct_name, field, expected, found } => {
            format!(
                "type mismatch for field `{field}` in `{struct_name}`: expected `{expected}`, found `{found}`"
            )
        }
        SemanticErrorKind::InvalidStructFieldRole { struct_name, field, role } => {
            format!(
                "struct field `{field}` in `{struct_name}` cannot persist the `{role}` ownership role"
            )
        }
        SemanticErrorKind::ScalarViewField { struct_name, field, type_name } => {
            format!(
                "field `{field}` of `{struct_name}` is an `abs` view of the scalar type `{type_name}`; a scalar is copied, so declare a plain field"
            )
        }
        SemanticErrorKind::ScalarViewType(ScalarViewTypeError::Argument { type_name }) => {
            format!(
                "`abs {type_name}` is not a view: a scalar is a value (ADR-0126); write `{type_name}`"
            )
        }
        SemanticErrorKind::ScalarViewType(ScalarViewTypeError::Instantiation {
            declaration,
            parameter,
            type_name,
        }) => {
            format!(
                "`{declaration}` holds `abs {parameter}`, but `{parameter}` is the scalar `{type_name}`; a scalar is a value, not a view (ADR-0126)"
            )
        }
        SemanticErrorKind::FrozenStructField { struct_name, field } => {
            format!("cannot mutate read-only `abs` field `{field}` on struct `{struct_name}`")
        }
        SemanticErrorKind::SelfAssignment { name } => {
            format!("cannot move aggregate `{name}` onto itself")
        }
        SemanticErrorKind::InvalidFieldAssignmentTarget { field } => {
            format!("field `{field}` can only be assigned through an erg owner")
        }
        SemanticErrorKind::FieldBorrowConflict { owner, field, .. } => {
            format!("cannot mutate or move field `{field}` because owner `{owner}` is frozen")
        }
        _ => return None,
    };
    Some(message)
}

fn type_semantic_message(kind: &SemanticErrorKind) -> Option<String> {
    type_contract_message(kind)
        .or_else(|| type_role_message(kind))
        .or_else(|| type_result_message(kind))
}

fn type_role_message(kind: &SemanticErrorKind) -> Option<String> {
    type_role_declaration_message(kind).or_else(|| type_signature_message(kind))
}

fn type_role_declaration_message(kind: &SemanticErrorKind) -> Option<String> {
    let message = match kind {
        SemanticErrorKind::DuplicateRoleName { name } => {
            format!("duplicate role declaration `{name}`")
        }
        SemanticErrorKind::UnknownRole { name } => format!("unknown role `{name}`"),
        SemanticErrorKind::DuplicateRoleMethod { role, method } => {
            format!("duplicate method `{method}` in role `{role}`")
        }
        SemanticErrorKind::MissingRoleMethod { role, method } => {
            format!("performance for role `{role}` is missing method `{method}`")
        }
        SemanticErrorKind::RoleMethod(RoleMethodError::Mismatch { role, method }) => {
            format!("method `{method}` does not satisfy role `{role}`")
        }
        SemanticErrorKind::RoleMethod(RoleMethodError::EffectMismatch {
            role,
            method,
            expected,
            found,
        }) => {
            format!(
                "method `{method}` effects do not match role `{role}`: the role allows {}, the implementation declares {}",
                effect_list(expected),
                effect_list(found),
            )
        }
        SemanticErrorKind::InvalidRoleReceiver { role, method } => {
            format!("method `{method}` in role `{role}` must declare an explicit `self` receiver")
        }
        _ => return None,
    };
    Some(message)
}

fn type_signature_message(kind: &SemanticErrorKind) -> Option<String> {
    let message = match kind {
        SemanticErrorKind::DuplicateVerbName { name } => {
            format!("duplicate verb declaration `{name}`")
        }
        SemanticErrorKind::TypeMismatch { callee, parameter, expected, found } => format!(
            "type mismatch for `{parameter}` in `{callee}`: expected `{expected}`, found `{found}`"
        ),
        SemanticErrorKind::UnresolvedResultConstructor { constructor } => {
            format!("cannot infer `{constructor}` here; use `Result[T, E].{constructor}(...)`")
        }
        SemanticErrorKind::ReturnTypeMismatch { expected, found } => {
            format!("return type mismatch: expected `{expected}`, found `{found}`")
        }
        SemanticErrorKind::BindingTypeMismatch { binding, expected, found } => {
            format!("type mismatch for `{binding}`: expected `{expected}`, found `{found}`")
        }
        SemanticErrorKind::UnknownMethod { method } => format!("unknown method `{method}`"),
        SemanticErrorKind::InvalidReceiver { method } => {
            format!("invalid receiver for method `{method}`")
        }
        _ => return None,
    };
    Some(message)
}

fn type_result_message(kind: &SemanticErrorKind) -> Option<String> {
    let message = match kind {
        SemanticErrorKind::ReceiverTypeMismatch { method, expected, found } => {
            format!("receiver type mismatch for `{method}`: expected `{expected}`, found `{found}`")
        }
        SemanticErrorKind::MissingReturnValue => {
            "verb must return a value on every path".to_owned()
        }
        _ => return None,
    };
    Some(message)
}

fn type_contract_message(kind: &SemanticErrorKind) -> Option<String> {
    let message = match kind {
        SemanticErrorKind::UnknownType { name } => format!("unknown type `{name}`"),
        SemanticErrorKind::UnknownTypeParameter { name } => {
            format!("undeclared generic type parameter `{name}`")
        }
        SemanticErrorKind::UninferredTypeParameter { verb, parameter, call } => {
            format!("type parameter `{parameter}` of `{verb}` cannot be inferred; write `{call}`")
        }
        SemanticErrorKind::GenericArityMismatch { name, expected, found } => {
            format!(
                "wrong number of type arguments for `{name}`: expected {expected}, found {found}"
            )
        }
        SemanticErrorKind::GenericConstraintMismatch { parameter, constraint, argument } => {
            format!("generic parameter `{parameter}` requires `{constraint}`, found `{argument}`")
        }
        SemanticErrorKind::TypeMismatch { callee, parameter, expected, found } => format!(
            "type mismatch for `{parameter}` in `{callee}`: expected `{expected}`, found `{found}`"
        ),
        SemanticErrorKind::ReturnTypeMismatch { expected, found } => {
            format!("return type mismatch: expected `{expected}`, found `{found}`")
        }
        SemanticErrorKind::BindingTypeMismatch { binding, expected, found } => {
            format!("type mismatch for `{binding}`: expected `{expected}`, found `{found}`")
        }
        _ => return None,
    };
    Some(message)
}

/// Effect names as quoted words (`filesystem`, `network`), or `none`.
fn effect_list(effects: &[crate::ast::Effect]) -> String {
    if effects.is_empty() {
        return "none".to_owned();
    }
    effects.iter().map(|effect| format!("`{}`", effect.name())).collect::<Vec<_>>().join(", ")
}
