//! The cleanup that code generation emits is decided by the program text alone (ADR-0125): no
//! drop flag and no other hidden run-time ownership state. A release runs unconditionally, or
//! under the variant tag of the value it releases, which is part of that value; nothing else
//! decides whether a release runs. Nor does cleanup need an allocation, a thread or a
//! registration at run time.

use actus::codegen::{BackendFunction, BackendInstruction, BackendValueId, lower_scalar_program};
use actus::runtime::BUFFER_DROP_SYMBOL;

const VIEWS: &str = "verb sub(abs input: Buffer) -> abs Buffer { return input; } ";

/// Accepted programs whose ownership differs between paths only where the text writes it: a
/// move on every branch, a move on a path that leaves the verb, a loop exit, an enum whose
/// payload only one variant owns, and `abs` bindings of `if` and `case` values whose branches
/// all make a fresh owner or all yield a view. The number says how many choices of the verb its
/// text writes.
const PROGRAMS: [(&str, usize, &str); 7] = [
    (
        "a move on every branch",
        1,
        "verb pick(erg flag: Bool) { erg b = Buffer[1]; \
         if flag { drop(b); } else { drop(b); } }",
    ),
    (
        "a move on a path that returns",
        1,
        "verb early(erg flag: Bool) -> Int { erg b = Buffer[1]; \
         if flag { drop(b); return 1; } return 0; }",
    ),
    (
        "a loop exit",
        1,
        "verb looped(erg stop: Int) { erg kept = Buffer[2]; \
         loop { erg inner = Buffer[1]; if stop == 0 { break; } } }",
    ),
    (
        "an enum payload",
        1,
        "verb maybe(erg flag: Bool) { erg held = Option[Buffer].Some(Buffer[1]); \
         if flag { drop(held); } else { drop(held); } }",
    ),
    (
        "an abs binding of fresh branches",
        1,
        "verb fresh(erg flag: Bool) -> Int { abs view = ref if flag { Buffer[2] } \
         else { Buffer[1] }; return buffer_length(buffer: abs view); }",
    ),
    (
        "an abs binding of fresh case arms in a loop",
        3,
        "verb arms(erg mode: Int) -> Int { loop { \
         abs view = ref case mode { 0 => Buffer[5], _ => Buffer[1], }; \
         if mode == 1 { return 1; } if mode == 2 { continue; } break; } return 0; }",
    ),
    (
        "an abs binding of view branches",
        1,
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

/// The instructions of `function`, block after block.
fn made_in(function: &BackendFunction) -> Vec<&BackendInstruction> {
    function.blocks.iter().flat_map(|block| &block.instructions).collect()
}

/// How many instructions of `function` go one of two ways.
fn choices(function: &BackendFunction) -> usize {
    let is_choice = |made: &&&BackendInstruction| matches!(made, BackendInstruction::Branch { .. });
    made_in(function).iter().filter(is_choice).count()
}

/// Whether `function` makes its only choice by the word that it reads at the beginning of the value
/// that it ends: the tag of the variant.
fn chooses_by_the_tag_of_its_value(function: &BackendFunction) -> bool {
    let instructions = made_in(function);
    let tag = instructions.iter().find_map(|made| match made {
        BackendInstruction::AggregateFieldLoad {
            result,
            base: BackendValueId(0),
            offset: 0,
            ..
        } => Some(*result),
        _ => None,
    });
    let condition = instructions.iter().find_map(|made| match made {
        BackendInstruction::Branch { condition, .. } => Some(*condition),
        _ => None,
    });
    let compared = instructions.iter().any(|made| {
        matches!(made, BackendInstruction::IntegerCompare { result, left, right, .. }
            if Some(*result) == condition && (Some(*left) == tag || Some(*right) == tag))
    });
    choices(function) == 1 && tag.is_some() && compared
}

/// A verb makes the choices that its text writes, and no other one, so nothing decides at run time
/// whether an owner is still there. The function that ends an enum asks for its variant.
///
/// REQ-CLEAN-0024, REQ-CLEAN-0082, BUG-0207
#[test]
fn no_release_depends_on_a_hidden_run_time_flag() {
    let (mut releases, mut variant_releases) = (0, 0);
    for (label, written, source) in PROGRAMS {
        let functions = lowered(label, source);
        let (ends, verbs): (Vec<_>, Vec<_>) =
            functions.iter().partition(|function| function.symbol.as_str().contains("__cleanup_"));
        let chosen = verbs.iter().map(|verb| choices(verb)).sum::<usize>();
        assert_eq!(chosen, written, "{label}: {verbs:#?}");
        for end in ends {
            assert!(chooses_by_the_tag_of_its_value(end), "{label}: {end:#?}");
            variant_releases += 1;
        }
        let is_release = |made: &&BackendInstruction| matches!(made, BackendInstruction::Call { callee, .. } if callee.as_str() == BUFFER_DROP_SYMBOL);
        let released = functions.iter().flat_map(made_in).filter(is_release).count();
        assert!(released > 0, "{label}: nothing is released");
        releases += released;
    }
    assert!(releases > 0 && variant_releases > 0, "{releases} releases, {variant_releases} tagged");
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
