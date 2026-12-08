//! The cleanup of a `meta zero_on_drop` owner (ADR-0102) as the shared lowering gives it to
//! both back ends: every exit that releases the owner runs its `Drop` contract, then the
//! contracts of its fields, then the secure zeroing of its storage, and nothing else zeroes it.

use actus::codegen::{
    BackendCleanupBridge, BackendFunction, BackendInstruction, lower_scalar_program,
};

/// `Secret` is a `zero_on_drop` owner with a `Drop` contract and a field `Part` that has one too.
/// `peek` and `bump` borrow a secret; each other verb releases its secret through one kind of
/// exit: the end of its scope after borrows, an explicit `drop`, an early `return`, a `continue`
/// and a `break`, a transfer to the `dat` parameter of `keep`, and an assignment that replaces
/// the value of a live owner.
const SECRETS: &str = "meta repr(C) struct Part { word: u64, } \
perform Drop for Part { verb drop(ins self: Part) { println(int: self.word as Int); } } \
meta repr(C) meta zero_on_drop struct Secret { key: u64, part: Part, } \
perform Drop for Secret { verb drop(ins self: Secret) { println(int: self.key as Int); } } \
verb make(erg key: u64) -> Secret { return Secret { key: key, part: Part { word: 3u64, }, }; } \
verb peek(abs s: Secret) -> Int { return s.key as Int; } \
verb bump(ins s: Secret) { s.key = s.key + 1u64; } \
verb keep(dat s: Secret) { println(int: 40); } \
verb ending() { erg s: Secret = make(key: 1u64); println(int: peek(s: abs s)); bump(s: ins s); \
abs v = ref s; println(int: v.key as Int); } \
verb dropped() { erg s: Secret = make(key: 2u64); drop(s); println(int: 41); } \
verb early(erg flag: Bool) -> Int { erg s: Secret = make(key: 3u64); if flag { return 1; } \
return 0; } \
verb looped() { erg i: Int = 0; loop { i += 1; erg s: Secret = make(key: 4u64); \
if i == 1 { continue; } break; } } \
verb handed() { erg s: Secret = make(key: 5u64); keep(s: dat s); } \
verb replaced() { erg s: Secret = make(key: 6u64); s = make(key: 7u64); } \
verb main() -> Int { return 5; }";

/// A step of the lowered code of a verb that matters here.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Step {
    /// The `Drop` contract of `Secret` runs.
    SecretDrop,
    /// The `Drop` contract of `Part` runs.
    PartDrop,
    /// The storage of the released secret is zeroed.
    Zero,
    /// A verb or a bridge is called.
    Call,
}

fn lowered() -> Vec<BackendFunction> {
    let (tokens, errors) = actus::lexer::scan(SECRETS);
    assert!(errors.is_empty(), "{errors:?}");
    let program = actus::parser::parse(tokens).expect("the program should parse");
    lower_scalar_program("actus_root", &program, None).expect("the program should lower").functions
}

/// The steps of the verb `name`, block after block, in the order of the instructions.
fn steps(functions: &[BackendFunction], name: &str) -> Vec<Step> {
    let suffix = format!("__verb_{name}");
    let function = functions
        .iter()
        .find(|function| function.symbol.as_str().ends_with(&suffix))
        .unwrap_or_else(|| panic!("the verb {name} is lowered"));
    let mut steps = Vec::new();
    for instruction in function.blocks.iter().flat_map(|block| &block.instructions) {
        match instruction {
            BackendInstruction::Call { .. } => steps.push(Step::Call),
            BackendInstruction::Cleanup { operand: Some(operand), .. } => {
                let contract = operand.performance_symbol.as_ref().map(|symbol| symbol.as_str());
                steps.push(match (operand.bridge, contract) {
                    (BackendCleanupBridge::SecureZero { .. }, _) => Step::Zero,
                    (_, Some(symbol)) if symbol.ends_with("Drop_Secret") => Step::SecretDrop,
                    (_, Some(symbol)) if symbol.ends_with("Drop_Part") => Step::PartDrop,
                    (bridge, _) => panic!("{name}: unexpected cleanup {bridge:?}"),
                });
            }
            BackendInstruction::CleanupWhen { .. } => panic!("{name}: no release is conditional"),
            _ => {}
        }
    }
    steps
}

fn zeroings(steps: &[Step]) -> usize {
    steps.iter().filter(|step| **step == Step::Zero).count()
}

/// A secret lent as `abs` and `ins`, and viewed by an `abs` binding, is zeroed only by the one
/// cleanup of its owner, after every borrow; the verbs that borrow it never zero it.
///
/// REQ-CLEAN-0078
#[test]
fn a_secret_is_zeroed_only_when_its_owner_is_cleaned_up() {
    let functions = lowered();
    for borrower in ["peek", "bump"] {
        assert_eq!(zeroings(&steps(&functions, borrower)), 0, "{borrower} borrows the secret");
    }
    let ending = steps(&functions, "ending");
    assert_eq!(zeroings(&ending), 1, "{ending:?}");
    let last_call = ending.iter().rposition(|step| *step == Step::Call);
    let zero = ending.iter().position(|step| *step == Step::Zero);
    assert!(zero > last_call, "the owner is zeroed after every borrow: {ending:?}");
}

/// Every exit that releases a secret zeroes it once: the end of its scope, an explicit `drop`
/// (before the statement that follows it), each of two `return`s, a `continue` and a `break`,
/// the end of the callee that received it as `dat` (never the caller that handed it over), and
/// an assignment that replaces the value of a live owner, then the end of that owner's scope.
///
/// REQ-CLEAN-0079
#[test]
fn every_cleanup_path_of_a_secret_zeroes_it() {
    let functions = lowered();
    for (verb, expected) in [
        ("ending", 1),
        ("dropped", 1),
        ("early", 2),
        ("looped", 2),
        ("keep", 1),
        ("handed", 0),
        ("replaced", 2),
    ] {
        let steps = steps(&functions, verb);
        assert_eq!(zeroings(&steps), expected, "{verb}: {steps:?}");
    }
    let dropped = steps(&functions, "dropped");
    let zero = dropped.iter().position(|step| *step == Step::Zero);
    let print = dropped.iter().rposition(|step| *step == Step::Call);
    assert!(zero < print, "the explicit drop zeroes before the next statement: {dropped:?}");
}

/// Each release of a secret runs the secret's own `Drop`, then the `Drop` of its field, and
/// zeroes the storage last, on every exit of every verb.
///
/// REQ-CLEAN-0080
#[test]
fn a_secret_is_zeroed_after_the_cleanup_of_its_parts() {
    let functions = lowered();
    for verb in ["ending", "dropped", "early", "looped", "keep", "replaced"] {
        let releases = steps(&functions, verb)
            .into_iter()
            .filter(|step| *step != Step::Call)
            .collect::<Vec<_>>();
        assert!(!releases.is_empty(), "{verb} releases a secret");
        for release in releases.chunks(3) {
            assert_eq!(
                release,
                [Step::SecretDrop, Step::PartDrop, Step::Zero],
                "{verb}: {releases:?}"
            );
        }
    }
}
