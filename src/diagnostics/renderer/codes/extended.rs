use crate::semantic::{
    BranchConstruct, DeclaredPlace, HeldBranchMismatch, ReturnFault, RoleMethodError,
    SemanticErrorKind, VoidPlaceFault,
};

use super::{
    arenas, console_form, constants, dotted_call, duplicate_performance, packing, scalar_view,
};

pub(super) fn extended_semantic_message(kind: &SemanticErrorKind) -> Option<String> {
    dynamic_role_message(kind)
        .or_else(|| constants::message(kind))
        .or_else(|| enum_semantic_message(kind))
        .or_else(|| guard_semantic_message(kind))
        .or_else(|| struct_semantic_message(kind))
        .or_else(|| packing::message(kind))
        .or_else(|| super::branch_release::message(kind))
        .or_else(|| scalar_view::message(kind))
        .or_else(|| console_form::message(kind))
        .or_else(|| dotted_call::message(kind))
        .or_else(|| duplicate_performance::message(kind))
        .or_else(|| serialization_message(kind))
        .or_else(|| arenas::message(kind))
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
        SemanticErrorKind::MixedIntegerOperands { operator, left, right } => format!(
            "operands of `{operator}` must have the same integer type, found `{left}` and `{right}`; convert one side explicitly with `as`"
        ),
        SemanticErrorKind::VoidValue { callee } => format!(
            "`{callee}` returns nothing, so its call has no value to bind or use; call it as a statement on its own"
        ),
        SemanticErrorKind::VoidPlace(fault) => void_place_message(fault),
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
            format!("type `{element}` has no fixed size, which `Region` and `size_of` need")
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
        SemanticErrorKind::EnumVariantWithoutParentheses(enum_type, variant) => {
            format!(
                "variant `{enum_type}.{variant}` has a payload that takes no argument; \
                 write `{enum_type}.{variant}()`"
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

/// REQ-OWN-0011: the message of a guard that does more than observe a participant held outside
/// it says what the guard does to which participant.
fn guard_semantic_message(kind: &SemanticErrorKind) -> Option<String> {
    let message = match kind {
        SemanticErrorKind::InvalidGuardAccess { name } => format!(
            "case guard `{name}` must be read-only: a guard may read bindings and call verbs whose parameters are all `abs`; bind anything else before the `case`"
        ),
        SemanticErrorKind::Guard(fault) => format!(
            "this guard {}, which is held outside it; a guard only observes: do it before the \
             `case` or in the arm",
            fault.action.applied_to(&fault.name)
        ),
        SemanticErrorKind::GuardNeverAnswers(guard) => format!(
            "this guard leaves on every path of this `{}` and never answers with a `Bool`",
            guard.construct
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
        SemanticErrorKind::HeldBranchMismatch(HeldBranchMismatch { name, construct }) => format!(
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
        SemanticErrorKind::TypesOfOneName(name, [first, second]) => {
            format!("`{name}` is declared as {first} and as {second}")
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
        SemanticErrorKind::FrozenStructField { struct_name, field } => {
            format!("cannot mutate read-only `abs` field `{field}` on struct `{struct_name}`")
        }
        SemanticErrorKind::ObservedElement(array) => {
            format!("cannot change what an element of `{array}` only observes")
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
        SemanticErrorKind::RoleMethod(RoleMethodError::LanguageDropContract { type_name }) => {
            format!(
                "`{type_name}` is a type of the language, which says how its value ends, so it has no drop contract; write the contract for a struct that owns the value"
            )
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
        SemanticErrorKind::Return(ReturnFault::MissingValue) => {
            "verb must return a value on every path".to_owned()
        }
        SemanticErrorKind::Return(ReturnFault::InVerbWithoutResult) => {
            crate::diagnostics::renderer::render::RETURN_WITHOUT_RESULT_MESSAGE.to_owned()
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

/// E1061 for a binding that a loop body assigns before any use and then moves
/// or drops: no iteration uses the moved value, but the loop entry and the end
/// of an iteration leave the binding in two states (REQ-OWN-0050, BUG-0246).
/// So do they for one that held nothing and is given a value (REQ-OWN-0104).
pub(super) fn loop_iteration_message(kind: &SemanticErrorKind) -> Option<String> {
    let SemanticErrorKind::BranchStateMismatch {
        name,
        construct: BranchConstruct::LoopIteration,
        expected,
        found,
    } = kind
    else {
        return None;
    };
    let remedy = match found.as_str() {
        "still owned" => {
            format!("move or drop `{name}` later in the body, or give it its value before the loop")
        }
        _ => format!(
            "give `{name}` a new value later in the body, after it is {found}, or declare it \
             inside the loop"
        ),
    };
    Some(format!(
        "this loop leaves `{name}` in different states: {expected} when the loop is entered, \
         {found} at the end of an iteration, so its state after the loop depends on how many \
         iterations run and is not known from the text; {remedy}"
    ))
}

/// REQ-DIAG-0031, REQ-DIAG-0032, REQ-DIAG-0033, REQ-DIAG-0034: the messages of `E1141` for a
/// place of the type `Void`, which holds nothing.
fn void_place_message(fault: &VoidPlaceFault) -> String {
    match fault {
        VoidPlaceFault::Declared(place) => {
            let (place, remedy) = match place {
                DeclaredPlace::Parameter(name) => {
                    (format!("parameter `{name}` is"), "remove this parameter")
                }
                DeclaredPlace::Binding(name) => {
                    (format!("binding `{name}` is"), "remove this binding")
                }
                DeclaredPlace::Field { structure, field } => {
                    (format!("field `{field}` of `{structure}` is"), "remove this field")
                }
                DeclaredPlace::Constant(name) => {
                    (format!("constant `{name}` is"), "remove this constant")
                }
                DeclaredPlace::Elements => (
                    "the elements of this array are".to_owned(),
                    "give the array an element type that holds something",
                ),
            };
            format!("{place} declared with the type `Void`, which holds nothing; {remedy}")
        }
        VoidPlaceFault::SlotArgument { constructor, slot } => format!(
            "payload `{slot}` of `{constructor}` has the type `Void` and holds nothing, so no argument is written for it; remove this argument"
        ),
        VoidPlaceFault::SlotPattern { variant, slot } => format!(
            "payload `{slot}` of `{variant}` has the type `Void` and holds nothing, so a pattern has nothing to observe, bind or take there; remove this sub-pattern"
        ),
        VoidPlaceFault::Read => "this place has the type `Void` and holds nothing, so there is no value here to bind, hand over or use".to_owned(),
    }
}
