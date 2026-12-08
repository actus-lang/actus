//! The cleanup that code generation emits is decided by the program text alone (ADR-0125): no
//! drop flag and no other hidden run-time ownership state. A release runs unconditionally, or
//! under the variant tag of the value it releases, which is part of that value; nothing else
//! decides whether a release runs. Nor does cleanup need an allocation, a thread or a
//! registration at run time.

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

/// A verb whose owners carry only `Drop` contracts and leave by an explicit `drop`, a `continue`,
/// a `break`, a failing `?`, a `return` and the end of their scopes. Its `Drop` contract prints,
/// so the object needs the print bridge and nothing else.
const CLEANUP_ONLY: &str = "struct Tracker { id: Int, } \
perform Drop for Tracker { verb drop(ins self: Tracker) { println(int: self.id); } } \
enum Fail { Bad, } \
verb check(erg ok: Bool) -> Result[Int, Fail] { if ok { return Result[Int, Fail].Ok(1); } \
return Result[Int, Fail].Err(Fail.Bad); } \
verb work(erg ok: Bool) -> Result[Int, Fail] { erg kept: Tracker = Tracker { id: 1, }; \
erg gone: Tracker = Tracker { id: 2, }; drop(gone); erg i: Int = 0; \
loop { i += 1; erg t: Tracker = Tracker { id: 3, }; if i == 1 { continue; } if i > 2 { break; } } \
erg n: Int = check(ok: ok)?; if n > 0 { return Result[Int, Fail].Ok(n); } \
return Result[Int, Fail].Ok(0); } \
verb main() -> Int { erg yes: Bool = true; erg r: Result[Int, Fail] = work(ok: yes); \
case dat r { Result.Ok(n) => { return n; }, Result.Err(e) => { return 0; }, }; return 5; }";

/// Whether the external `symbol` could allocate memory, start a thread or register work to run
/// later: the runtime support a deferred or collected cleanup would need.
fn is_deferred_cleanup_support(symbol: &str) -> bool {
    let symbol = symbol.to_ascii_lowercase();
    ["alloc", "thread", "thrd", "clone", "fork", "spawn", "atexit", "register", "drop"]
        .iter()
        .any(|word| symbol.contains(word))
}

/// The native object of a program whose only cleanup is the release of its owners at every exit
/// refers to no allocator, thread or registration symbol: cleanup runs in line, on the exit
/// edge, and keeps no drop record. A buffer added to the same verb shows that the check sees an
/// allocation where there is one.
///
/// REQ-CLEAN-0016
#[test]
fn cleanup_allocates_nothing_and_starts_nothing_at_run_time() {
    crate::cli_objects::on_every_backend(|backend| {
        let object = crate::cli_objects::object_of_valid("cleanup-only", backend, CLEANUP_ONLY);
        let external = crate::cli_objects::undefined_symbol_names(&object);
        assert!(
            external.iter().all(|symbol| !is_deferred_cleanup_support(symbol)),
            "{backend}: {external:?}"
        );
        assert!(
            external
                .iter()
                .any(|symbol| crate::cli_objects::symbol_matches(symbol, "actus_print_int")),
            "{backend}: the Drop contract prints: {external:?}"
        );
        let with_buffer = CLEANUP_ONLY.replace(
            "erg kept: Tracker = Tracker { id: 1, };",
            "erg kept: Tracker = Tracker { id: 1, }; erg b: Buffer = Buffer[1];",
        );
        let object = crate::cli_objects::object_of_valid("cleanup-buffer", backend, &with_buffer);
        let external = crate::cli_objects::undefined_symbol_names(&object);
        assert!(
            external.iter().any(|symbol| is_deferred_cleanup_support(symbol)),
            "{backend}: a buffer allocates: {external:?}"
        );
    });
}
