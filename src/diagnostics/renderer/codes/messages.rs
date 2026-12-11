use crate::ast::IntrinsicVerb;
use crate::semantic::{
    ArrayCopyError, BoxedFormError, BranchConstruct, EscapingFieldView, IntrinsicDeclarationError,
    RealtimeError, RoleMethodError, SemanticErrorKind, ZeroedElementsError, ZeroedPart,
};

use super::extended;

pub(crate) fn semantic_message(kind: &SemanticErrorKind) -> String {
    if let SemanticErrorKind::CollidingReceiverCall { cause, verb, role_methods } = kind {
        let methods =
            role_methods.iter().map(|method| format!("`{method}`")).collect::<Vec<_>>().join(", ");
        return format!(
            "{}; `{verb}(self: ...)` may call the verb `{verb}` or the role method {methods}",
            semantic_message(cause)
        );
    }
    if let SemanticErrorKind::NumericLiteralOutOfRange { ty, literal } = kind {
        return format!("literal `{literal}` is outside the range of `{ty}`");
    }
    if let Some(message) = ownership_semantic_message(kind) {
        return message;
    }
    if let Some(message) = extended::extended_semantic_message(kind) {
        return message;
    }
    unreachable!("extended semantic message was not rendered")
}

fn ownership_semantic_message(kind: &SemanticErrorKind) -> Option<String> {
    ownership_core_message(kind)
        .or_else(|| ownership_call_message(kind))
        .or_else(|| loop_iteration_message(kind))
}

/// E1061 for a binding that a loop body assigns before any use and then moves
/// or drops: no iteration uses the moved value, but the loop entry and the end
/// of an iteration leave the binding in two states (REQ-OWN-0050, BUG-0246).
fn loop_iteration_message(kind: &SemanticErrorKind) -> Option<String> {
    let SemanticErrorKind::BranchStateMismatch {
        name,
        construct: BranchConstruct::LoopIteration,
        expected,
        found,
    } = kind
    else {
        return None;
    };
    Some(format!(
        "this loop leaves `{name}` in different states: {expected} when the loop is entered, \
         {found} at the end of an iteration, so its state after the loop depends on how many \
         iterations run and is not known from the text; give `{name}` a new value later in the \
         body, after it is {found}, or declare it inside the loop"
    ))
}

fn array_copy_message(error: &ArrayCopyError) -> String {
    match error {
        ArrayCopyError::UseAfterMove { name, element, in_turn_before } => {
            let (moved, inside) = match in_turn_before {
                true => (
                    format!("use of binding `{name}` moved in a previous loop iteration"),
                    ", or declare the array inside the loop",
                ),
                false => (format!("use of moved binding `{name}`"), ""),
            };
            let when = element.as_ref().map_or_else(String::new, |element| {
                format!(" once `{element}` is declared `meta copy`")
            });
            format!(
                "{moved}: an array moves where it is stored or given away; store a copy with \
                 `copy(value: abs {name})`{when}{inside}"
            )
        }
        ArrayCopyError::Elements { element } => format!(
            "invalid `value` argument in intrinsic `copy`: the elements of the array, of the type \
             `{element}`, cannot be copied"
        ),
    }
}

fn ownership_core_message(kind: &SemanticErrorKind) -> Option<String> {
    Some(match kind {
        SemanticErrorKind::DuplicateBinding { name } => format!("duplicate binding `{name}`"),
        SemanticErrorKind::ShadowedBinding { name } => format!("shadowed binding `{name}`"),
        SemanticErrorKind::UndeclaredIdentifier { name } => {
            format!("undeclared identifier `{name}`")
        }
        SemanticErrorKind::InvalidBorrowTarget { name } => {
            format!("invalid borrow target `{name}`")
        }
        SemanticErrorKind::UseAfterMove { name } => format!("use of moved binding `{name}`"),
        SemanticErrorKind::MovedInPreviousIteration { name } => format!(
            "use of binding `{name}` moved in a previous loop iteration; this move runs again on \
             the next iteration, so leave the loop with `break` or `return` after it or declare \
             the value inside the loop"
        ),
        SemanticErrorKind::ArrayCopy(error) => array_copy_message(error),
        SemanticErrorKind::UseAfterDrop { name } => format!("use of dropped binding `{name}`"),
        SemanticErrorKind::DoubleDrop { name } => format!("binding `{name}` was dropped twice"),
        SemanticErrorKind::DropBorrow { name } => format!("cannot drop borrow `{name}` directly"),
        SemanticErrorKind::DropFrozen { name, .. } => {
            format!("cannot drop frozen binding `{name}`")
        }
        SemanticErrorKind::InvalidDatArgument { name } => format!("invalid dat argument `{name}`"),
        SemanticErrorKind::MoveOutOfView { path, loan, copyable } => {
            let view = if *loan { "an `ins` loan" } else { "an `abs` view" };
            let fix = if *copyable {
                format!("write `copy(value: abs {path})` to duplicate it, or borrow it with `abs`")
            } else {
                "borrow it with `abs`, or take ownership of the owner".to_owned()
            };
            format!(
                "cannot read `{path}` by value through {view}: it is not an owner, so the value \
                 would be shared silently; {fix}"
            )
        }
        SemanticErrorKind::MoveOutOfElement(path, copyable) => {
            let fix = if *copyable {
                format!("write `copy(value: abs {path})` to duplicate it, or borrow it with `abs`")
            } else {
                "borrow it with `abs`, or assign a new value to the element in place".to_owned()
            };
            format!(
                "cannot move `{path}` out of an array element: moves of single elements are \
                 not tracked, so the array would still release it; {fix}"
            )
        }
        SemanticErrorKind::ZeroOnDropFieldMove { owner, field } => {
            format!("cannot move field `{field}` out of zero_on_drop owner `{owner}`")
        }
        SemanticErrorKind::MoveFrozen { name, .. } => {
            format!("cannot move frozen binding `{name}`")
        }
        SemanticErrorKind::MutateFrozen { name, .. } => format!(
            "cannot assign to frozen binding `{name}`: it is borrowed by a live `abs` view and cannot change until the view ends"
        ),
        _ => return None,
    })
}

fn ownership_call_message(kind: &SemanticErrorKind) -> Option<String> {
    capability_message(kind)
        .or_else(|| ownership_argument_message(kind))
        .or_else(|| ownership_state_message(kind))
}

fn capability_message(kind: &SemanticErrorKind) -> Option<String> {
    Some(match kind {
        SemanticErrorKind::UndeclaredCapability { callee, capability } => {
            format!("call to `{callee}` requires undeclared capability `{}`", capability.name())
        }
        SemanticErrorKind::UnsupportedCapability { capability, target } => {
            format!("capability `{capability}` is not available for target `{target}`")
        }
        SemanticErrorKind::RoleMethod(RoleMethodError::CapabilityMismatch {
            role, method, ..
        }) => {
            format!("role method `{role}::{method}` must preserve its capability contract")
        }
        _ => return None,
    })
}

fn ownership_argument_message(kind: &SemanticErrorKind) -> Option<String> {
    ownership_argument_core_message(kind).or_else(|| ownership_contract_message(kind))
}

/// REQ-DIAG-0023: a move out of a value field names the path, the struct and the declaration
/// that would hand the field on.
fn ownership_argument_core_message(kind: &SemanticErrorKind) -> Option<String> {
    Some(match kind {
        SemanticErrorKind::MoveOutOfValueField(moved) => format!(
            "`{}` is a value field of `{}`: it leaves only with the whole `{}`; declare it \
             `erg {}: {}` to hand it on",
            moved.path, moved.owner_type, moved.owner_type, moved.field, moved.field_type
        ),
        SemanticErrorKind::UnknownParameter { callee, name } => {
            format!("unknown parameter `{name}` in call to `{callee}`")
        }
        SemanticErrorKind::UnknownVerb { name } => format!("unknown verb `{name}`"),
        SemanticErrorKind::DuplicateArgument { name } => format!("duplicate argument `{name}`"),
        SemanticErrorKind::MixedArgumentModes { callee } => {
            format!("cannot mix named and positional arguments in `{callee}`")
        }
        SemanticErrorKind::WrongArgumentCount { callee } => {
            format!("wrong argument count in `{callee}`")
        }
        SemanticErrorKind::InvalidArgumentRole { callee, parameter } => {
            format!("argument does not satisfy role of `{parameter}` in `{callee}`")
        }
        SemanticErrorKind::MisplacedTry(place) => format!(
            "`?` in {place} cannot return early from there; bind the value first with \
             `erg value = ...?;` and use the binding"
        ),
        SemanticErrorKind::InvalidAbsReturnOrigin { reason } => {
            format!("invalid abs return origin: {reason}")
        }
        _ => return None,
    })
}

fn ownership_contract_message(kind: &SemanticErrorKind) -> Option<String> {
    Some(match kind {
        SemanticErrorKind::MustUseIgnored { callee, reason } => {
            format!("must-use result from `{callee}` was ignored: {reason}")
        }
        SemanticErrorKind::UnhandledValueIgnored(value) => value.message(),
        SemanticErrorKind::UndeclaredEffect { callee, effect } => {
            format!("call to `{callee}` requires undeclared effect `{}`", effect.name())
        }
        SemanticErrorKind::NondeterministicCall { callee, effect } => {
            format!("deterministic code cannot call `{callee}` with effect `{}`", effect.name())
        }
        SemanticErrorKind::DeterministicFloatingPoint => {
            "deterministic code cannot use floating-point types, literals, or operations".to_owned()
        }
        SemanticErrorKind::Realtime(RealtimeError::Effect { callee, effect }) => {
            format!("realtime code cannot call `{callee}` with effect `{}`", effect.name())
        }
        SemanticErrorKind::Realtime(RealtimeError::UnboundedLoop) => {
            "realtime code cannot contain an unbounded `loop`; use a statically bounded range or array loop".to_owned()
        }
        SemanticErrorKind::Realtime(RealtimeError::FloatingPoint) => {
            "realtime code cannot use floating-point literals or operations".to_owned()
        }
        SemanticErrorKind::Realtime(RealtimeError::UnboundedRecursion) => {
            "realtime code cannot recursively call itself without a static bound".to_owned()
        }
        SemanticErrorKind::StackLimitRecursion => {
            "stack_limit contract cannot contain a reachable recursive call path".to_owned()
        }
        SemanticErrorKind::MissingStackLimitClaim { callee } => {
            format!("stack_limit call to unsafe extern `{callee}` requires a stack_limit claim")
        }
        SemanticErrorKind::MissingImportedStackLimitClaim { callee } => {
            format!("stack_limit call to imported `{callee}` requires a stack_limit claim")
        }
        SemanticErrorKind::UnsupportedStackLimitTarget { backend, target } => {
            format!("stack_limit proof is not supported by backend `{backend}` for target `{target}`")
        }
        SemanticErrorKind::OpenStackLimitDispatch { method } => {
            format!("stack_limit dynamic call `{method}` has no closed implementation set")
        }
        SemanticErrorKind::BoundedBudgetExceeded { dimension, limit, required } => {
            bounded_budget_message(dimension, *limit, required)
        }
        SemanticErrorKind::Boxed(error) => boxed_message(error),
        SemanticErrorKind::ZeroedElements(error) => zeroed_elements_message(error),
        SemanticErrorKind::OversizedValue(error) => oversized_value_message(error),
        SemanticErrorKind::EndlessInstances(error) => endless_instances_message(error),
        SemanticErrorKind::Intrinsic(error) => intrinsic_message(error),
        _ => return role_contract_message(kind),
    })
}

/// A call whose instances of a generic verb have no end (REQ-TYPE-0037).
fn endless_instances_message(error: &crate::semantic::EndlessInstances) -> String {
    let crate::semantic::EndlessInstances { verb, type_name, parameter } = error;
    format!(
        "this call gives `{verb}` the type `{type_name}`, which holds the type parameter \
         `{parameter}`, and `{verb}` leads to this call again: each call would make one more \
         instance of the verb, for a larger type, without end"
    )
}

/// A value with more bytes than a value can have (REQ-TYPE-0038).
fn oversized_value_message(error: &crate::semantic::OversizedValue) -> String {
    let crate::semantic::OversizedValue { type_name, bytes, verb } = error;
    let made = verb.as_ref().map_or_else(String::new, |verb| format!(" that {verb} makes"));
    format!(
        "a value of the type `{type_name}`{made} takes {bytes} bytes, and a value can take at \
         most 2147483647 bytes; hold the data in several values"
    )
}

/// A view that outlives what it observes (REQ-DIAG-0001, REQ-VIEW-0104).
fn escaping_view_message(escape: &EscapingFieldView) -> String {
    let origin = &escape.origin;
    let holder = if escape.field_path.is_empty() {
        "the value".to_owned()
    } else {
        format!("field `{}`", escape.field_path)
    };
    let (viewed, end) = if escape.is_temporary() {
        ("a temporary value".to_owned(), "its statement")
    } else {
        (format!("`{origin}`"), "the block that declares it")
    };
    let kept = match &escape.left_in {
        Some(lent) => {
            format!("and `{lent}`, which is lent with `ins`, keeps it after the call")
        }
        None => format!("which ends with {end}"),
    };
    format!("borrow `{origin}` cannot escape its scope: {holder} holds a view of {viewed}, {kept}")
}

/// An array constructor that has no zeroed elements (REQ-VIEW-0108, REQ-STD-0021).
fn zeroed_elements_message(error: &ZeroedElementsError) -> String {
    let part = match error.part {
        ZeroedPart::View => "a view of nothing",
        ZeroedPart::Box => "a box without a block",
        ZeroedPart::Arena => "an arena without storage",
    };
    let element = &error.element;
    match &error.array {
        None => format!(
            "an array constructor zeroes its elements, and an element of `{element}` would hold {part}"
        ),
        Some((verb, parameter)) => format!(
            "`{verb}` makes an array that zeroes values of its type parameter `{parameter}`, and \
             a zeroed `{element}` would hold {part}"
        ),
    }
}

/// A form of `Boxed[T]` or `box` that is rejected (REQ-STD-0019, REQ-STD-0021).
fn boxed_message(error: &BoxedFormError) -> String {
    match error {
        BoxedFormError::ArgumentNotInPlace { found } => format!(
            "`box` builds its value directly in the block, so its argument is a struct literal \
             or an array constructor, not {found}"
        ),
        BoxedFormError::HoldsItself { type_name } => format!(
            "the type `{type_name}` holds itself through a box: the release of a box ends its \
             contents, so the release of a `{type_name}` would have no fixed depth"
        ),
        BoxedFormError::DropContract { contents } => format!(
            "a box has no drop contract of its own: its release ends its contents and frees \
             the block, so write the contract for `{contents}`"
        ),
        BoxedFormError::ViewContents { role, contents } => {
            let role = match role {
                crate::ast::Role::Abs => "abs",
                crate::ast::Role::Ins => "ins",
                crate::ast::Role::Erg => "erg",
                crate::ast::Role::Dat => "dat",
            };
            format!(
                "`Boxed[T]` owns its contents, so `T` is a type without a role, not `{role} \
                 {contents}`"
            )
        }
    }
}

/// A declaration of an intrinsic verb that is rejected (REQ-TYPE-0045, REQ-TYPE-0046).
fn intrinsic_message(error: &IntrinsicDeclarationError) -> String {
    match error {
        IntrinsicDeclarationError::OutsideStandardLibrary { verb } => format!(
            "`{verb}` is declared as an intrinsic, an action that the language performs; only \
             the standard library declares one"
        ),
        IntrinsicDeclarationError::SignatureMismatch { intrinsic, part } => {
            let action = match intrinsic {
                IntrinsicVerb::Box => {
                    "`verb box[T](dat value: T) -> Result[Boxed[T], E]` with the effect \
                     `allocation`, where `E` is an enum whose one variant is `AllocationFailure`"
                }
            };
            format!(
                "the language performs the intrinsic `{}` as {action}; {part} of this \
                 declaration say otherwise",
                intrinsic.name()
            )
        }
    }
}

/// The contract of a role method: what its implementation preserves from the role's declaration,
/// and the receiver the declaration writes (REQ-TYPE-0032).
fn role_contract_message(kind: &SemanticErrorKind) -> Option<String> {
    Some(match kind {
        SemanticErrorKind::RoleMethod(RoleMethodError::MustUseMismatch {
            role, method, ..
        }) => {
            format!("role method `{role}::{method}` must preserve its must-use contract")
        }
        SemanticErrorKind::RoleMethod(RoleMethodError::RealtimeMismatch { role, method }) => {
            format!("role method `{role}::{method}` must preserve its realtime contract")
        }
        SemanticErrorKind::RoleMethod(RoleMethodError::DeterministicMismatch { role, method }) => {
            format!("role method `{role}::{method}` must preserve its deterministic contract")
        }
        SemanticErrorKind::RoleMethod(RoleMethodError::PerformedReceiver {
            role,
            method,
            target,
            found,
        }) => {
            format!(
                "the receiver of method `{method}` is written `self: {found}`, and `{role}` is \
                 performed for `{target}` here: write `self: {target}`"
            )
        }
        SemanticErrorKind::RoleMethod(RoleMethodError::ConcreteReceiver {
            role,
            method,
            found,
        }) => {
            format!(
                "the receiver of method `{method}` in role `{role}` is written `self: {found}`; \
                 in a role declaration the receiver is any type that performs the role: write `self: Self`"
            )
        }
        _ => return None,
    })
}

fn ownership_state_message(kind: &SemanticErrorKind) -> Option<String> {
    ownership_scope_message(kind).or_else(|| ownership_loan_message(kind))
}

fn ownership_scope_message(kind: &SemanticErrorKind) -> Option<String> {
    Some(match kind {
        SemanticErrorKind::ViewOfReplaced(place) => {
            let message = format!(
                "cannot assign this value to `{place}`: it may observe a part of the value that the assignment ends"
            );
            match place.contains('[') {
                true => message,
                false => {
                    format!("{message}; give the old value to the action with `dat {place}`")
                }
            }
        }
        SemanticErrorKind::InvalidIntrinsicArgument { callee, parameter } => {
            format!("invalid `{parameter}` argument in intrinsic `{callee}`")
        }
        SemanticErrorKind::AmbiguousPositionalCall { callee } => {
            format!("positional call to `{callee}` is ambiguous")
        }
        SemanticErrorKind::FreshOwnerInViewField(owner) => format!(
            "{} only observes a value that another owner keeps, but {} makes a fresh owner: no \
             participant would own it, so nothing would release it",
            owner.holder, owner.value
        ),
        _ => return None,
    })
}

fn ownership_loan_message(kind: &SemanticErrorKind) -> Option<String> {
    Some(match kind {
        SemanticErrorKind::BorrowedReturn { name } => {
            format!("borrow `{name}` cannot escape its scope")
        }
        SemanticErrorKind::EscapingFieldView(escape) => escaping_view_message(escape),
        SemanticErrorKind::EscapingLoan { name } => {
            format!("exclusive loan `{name}` cannot escape its call scope")
        }
        SemanticErrorKind::ReenteredDropContract(type_name, place) => format!(
            "the drop contract of `{type_name}` creates an owner of `{type_name}` {place}; that \
             owner's release runs the same drop contract again, so the cleanup never ends"
        ),
        SemanticErrorKind::InvalidOwnerInitializer { name } => {
            format!("invalid owner initializer `{name}`")
        }
        SemanticErrorKind::LoopControlOutsideLoop { keyword } => {
            format!("`{keyword}` is only valid inside a loop")
        }
        SemanticErrorKind::ReservedIntrinsicName { name } => {
            format!("`{name}` is reserved for a built-in intrinsic")
        }
        SemanticErrorKind::ReservedDropName { cleanup_type } => {
            let ty = cleanup_type.as_deref().unwrap_or("T");
            format!(
                "`drop` is reserved for the cleanup intrinsic; write the cleanup as `perform Drop for {ty} {{ verb drop(ins self: {ty}) {{ ... }} }}`"
            )
        }
        SemanticErrorKind::ExclusiveLoanAlias { name } => {
            format!("exclusive loan aliases resource `{name}` more than once")
        }
        SemanticErrorKind::ObservedAndHandedOver(name, role) => format!(
            "`{name}` is observed with `abs` and handed over with `{role}` in the same call; \
             a participant cannot be both in one action"
        ),
        _ => return None,
    })
}

/// A numeric overrun states the limit and the requirement; any other cause
/// (a recursive call path, an unbounded loop, a callee without a contract)
/// is a bound the compiler cannot prove, and is said in words.
fn bounded_budget_message(dimension: &str, limit: u64, required: &str) -> String {
    if required.parse::<u64>().is_ok() {
        return format!(
            "bounded contract for `{dimension}` allows {limit}, but the body requires {required}"
        );
    }
    let cause = match required {
        "recursive call path" => "the body has a recursive call path",
        "an unbounded path" => "the body has an unbounded path",
        other => other,
    };
    format!("bounded contract for `{dimension}` cannot be proven: {cause}")
}
