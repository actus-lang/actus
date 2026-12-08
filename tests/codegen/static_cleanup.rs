//! The cleanup that code generation emits is decided by the program text alone (ADR-0125): no
//! drop flag and no other hidden run-time ownership state. A release runs unconditionally, or
//! under the variant tag of the value it releases, which is part of that value; nothing else
//! decides whether a release runs.

use std::collections::BTreeMap;

use actus::codegen::{
    BackendFunction, BackendInstruction, BackendValueId, LoweredCleanupInstruction,
    lower_scalar_program,
};

const VIEWS: &str = "verb sub(abs input: Buffer) -> abs Buffer { return input; } ";

/// Accepted programs whose ownership differs between paths only where the text writes it: a
/// move on every branch, a move on a path that leaves the verb, a loop exit, an enum whose
/// payload only one variant owns, and `abs` bindings of `if` and `case` values whose branches
/// all make a fresh owner or all yield a view.
const PROGRAMS: [(&str, &str); 7] = [
    (
        "a move on every branch",
        "verb pick(erg flag: Bool) { erg b = Buffer[1]; \
         if flag { drop(b); } else { drop(b); } }",
    ),
    (
        "a move on a path that returns",
        "verb early(erg flag: Bool) -> Int { erg b = Buffer[1]; \
         if flag { drop(b); return 1; } return 0; }",
    ),
    (
        "a loop exit",
        "verb looped(erg stop: Int) { erg kept = Buffer[2]; \
         loop { erg inner = Buffer[1]; if stop == 0 { break; } } }",
    ),
    (
        "an enum payload",
        "verb maybe(erg flag: Bool) { erg held = Option[Buffer].Some(Buffer[1]); \
         if flag { drop(held); } else { drop(held); } }",
    ),
    (
        "an abs binding of fresh branches",
        "verb fresh(erg flag: Bool) -> Int { abs view = ref if flag { Buffer[2] } \
         else { Buffer[1] }; return buffer_length(buffer: abs view); }",
    ),
    (
        "an abs binding of fresh case arms in a loop",
        "verb arms(erg mode: Int) -> Int { loop { \
         abs view = ref case mode { 0 => Buffer[5], _ => Buffer[1], }; \
         if mode == 1 { return 1; } if mode == 2 { continue; } break; } return 0; }",
    ),
    (
        "an abs binding of view branches",
        "verb views(erg flag: Bool) -> Int { erg a = Buffer[2]; erg b = Buffer[3]; \
         abs view = ref if flag { sub(input: abs a) } else { sub(input: abs b) }; \
         return buffer_length(buffer: abs view); }",
    ),
];

fn lowered(label: &str, source: &str) -> Vec<BackendFunction> {
    let source = format!("{VIEWS}{source}");
    let (tokens, errors) = actus::lexer::scan(&source);
    assert!(errors.is_empty(), "{label}: {errors:?}");
    let program = actus::parser::parse(tokens).expect("the program should parse");
    lower_scalar_program("actus_root", &program, None)
        .unwrap_or_else(|error| panic!("{label} should lower: {error:?}"))
        .functions
}

/// The instruction of `function` that produces each value.
fn producers(function: &BackendFunction) -> BTreeMap<BackendValueId, &BackendInstruction> {
    let mut producers = BTreeMap::new();
    for instruction in function.blocks.iter().flat_map(|block| &block.instructions) {
        let result = match instruction {
            BackendInstruction::Constant { result, .. }
            | BackendInstruction::IntegerCompare { result, .. }
            | BackendInstruction::ScalarSelect { result, .. }
            | BackendInstruction::AggregateFieldLoad { result, .. } => *result,
            _ => continue,
        };
        producers.insert(result, instruction);
    }
    producers
}

/// Whether `condition` is computed only from constants and from loads out of `released`, the
/// value that the release addresses: its variant tags. A load from any other storage, such as a
/// flag slot, is hidden ownership state.
fn reads_only_the_released_value(
    producers: &BTreeMap<BackendValueId, &BackendInstruction>,
    condition: BackendValueId,
    released: BackendValueId,
) -> bool {
    match producers.get(&condition) {
        Some(BackendInstruction::Constant { .. }) => true,
        Some(BackendInstruction::AggregateFieldLoad { base, .. }) => *base == released,
        Some(BackendInstruction::IntegerCompare { left, right, .. }) => [left, right]
            .iter()
            .all(|operand| reads_only_the_released_value(producers, **operand, released)),
        Some(BackendInstruction::ScalarSelect { condition, then_value, else_value, .. }) => {
            [condition, then_value, else_value]
                .iter()
                .all(|operand| reads_only_the_released_value(producers, **operand, released))
        }
        _ => false,
    }
}

/// REQ-CLEAN-0024, REQ-CLEAN-0082, BUG-0207
#[test]
fn no_release_depends_on_a_hidden_run_time_flag() {
    let (mut releases, mut variant_releases, mut held_releases) = (0, 0, 0);
    for (label, source) in PROGRAMS {
        for function in lowered(label, source) {
            let producers = producers(&function);
            for instruction in function.blocks.iter().flat_map(|block| &block.instructions) {
                match instruction {
                    BackendInstruction::Cleanup { action, .. } => {
                        releases += 1;
                        held_releases += usize::from(matches!(
                            action,
                            LoweredCleanupInstruction::ReleaseHeldValue { .. }
                        ));
                    }
                    BackendInstruction::CleanupWhen { condition, action, operand, .. } => {
                        assert!(
                            !matches!(action, LoweredCleanupInstruction::ReleaseHeldValue { .. }),
                            "{label}: the release of a held value is conditional: {action:?}"
                        );
                        assert!(
                            reads_only_the_released_value(&producers, *condition, operand.value),
                            "{label}: `{:?}` releases under a condition that is not the variant \
                             tag of the released value: {action:?}",
                            function.symbol
                        );
                        variant_releases += 1;
                    }
                    _ => {}
                }
            }
        }
    }
    assert!(releases > 0 && variant_releases > 0, "{releases} releases, {variant_releases} tagged");
    assert!(held_releases >= 2, "the held fresh owners are released: {held_releases}");
}
