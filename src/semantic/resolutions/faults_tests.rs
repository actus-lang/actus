//! The faults of what the calls and the variants of a program name, each made by changing one record
//! by hand (REQ-CG-0093, REQ-CG-0094).

use std::collections::BTreeSet;

use crate::ast::{NodeId, Role, TopLevelDecl, TypeId, VerbInstance};

use super::recorded_tests::{CALLEES, Judged, VARIANTS, judged};
use super::{
    BodyResolutions, CallableId, Callee, ProgramResolutions, Resolution, ResolutionFaultKind,
    ResolvedVariant,
};

/// Changes the record of the node `text` of the owner `name` with `change`; `None` takes it away.
fn changed(
    judged: &Judged,
    node: (&str, NodeId),
    record: Option<Resolution>,
) -> ProgramResolutions {
    let mut resolutions = ProgramResolutions::default();
    for owner in judged.analysis.program().owners() {
        let mut body = BodyResolutions::default();
        let kept = judged.analysis.resolutions().body(owner.id);
        for given in owner.node_ids.given() {
            let kept = kept.and_then(|kept| kept.of_node(given)).cloned();
            let of_node = (*owner.name == *node.0 && given == node.1).then(|| record.clone());
            of_node.unwrap_or(kept).into_iter().for_each(|record| body.record(given, record));
        }
        resolutions.keep(&owner, body);
    }
    resolutions
}

/// The one fault of `CALLEES` when `change` changes what the node `text` of `owner` names.
fn fault_of(owner: &str, text: &str, change: impl FnOnce(&mut Resolution)) -> ResolutionFaultKind {
    fault_in(judged(CALLEES), (owner, text), change)
}

/// The one fault of `judged` when `change` changes what the node `text` of `owner` names.
fn fault_in(
    mut judged: Judged,
    (owner, text): (&str, &str),
    change: impl FnOnce(&mut Resolution),
) -> ResolutionFaultKind {
    let mut record = judged.named(owner, text);
    change(&mut record);
    let node = judged.node(owner, text);
    judged.analysis.resolutions = changed(&judged, (owner, node), Some(record));
    let mut faults = judged.analysis.resolution_faults();
    assert_eq!(faults.len(), 1, "{faults:?}");
    let fault = faults.remove(0);
    assert_eq!((fault.owner.as_str(), fault.node), (owner, Some(node)));
    fault.kind
}

fn callee(record: &mut Resolution) -> &mut Callee {
    match record {
        Resolution::Call(call) => &mut call.callee,
        Resolution::Variant(_) => panic!("the fixture has no variant"),
    }
}

fn parameters(record: &mut Resolution) -> &mut Vec<usize> {
    match record {
        Resolution::Call(call) => &mut call.parameters,
        Resolution::Variant(_) => panic!("the fixture has no variant"),
    }
}

const SAY: &str = "say(self: abs page, by: 1, to: 2)";

/// REQ-CG-0093
#[test]
fn the_records_of_an_accepted_program_have_no_fault() {
    assert_eq!(judged(CALLEES).analysis.resolution_faults(), Vec::new());
}

/// REQ-CG-0093
#[test]
fn a_call_without_a_record_and_a_record_without_a_call_are_faults() {
    let mut judged = judged(CALLEES);
    let call = judged.node("main", SAY);
    let literal = judged.node("main", "3");
    let record = judged.named("main", SAY);
    let kinds = |judged: &Judged| {
        let faults = judged.analysis.resolution_faults();
        faults.into_iter().map(|fault| (fault.node, fault.kind)).collect::<Vec<_>>()
    };
    judged.analysis.resolutions = changed(&judged, ("main", call), None);
    assert_eq!(kinds(&judged), [(Some(call), ResolutionFaultKind::Missing)]);
    judged.analysis.resolutions = changed(&judged, ("main", call), Some(record.clone()));
    judged.analysis.resolutions = changed(&judged, ("main", literal), Some(record));
    assert_eq!(kinds(&judged), [(Some(literal), ResolutionFaultKind::Misplaced)]);
}

/// REQ-CG-0050, REQ-CG-0093
#[test]
fn a_second_record_that_differs_is_a_fault() {
    let mut judged = judged(CALLEES);
    let node = judged.node("main", SAY);
    let recorded = judged.named("main", SAY);
    let mut offered = recorded.clone();
    parameters(&mut offered).swap(1, 2);
    let mut again = BodyResolutions::default();
    again.record(node, recorded.clone());
    again.record(node, offered.clone());
    let owner = judged.owner("main");
    let mut resolutions = judged.analysis.resolutions().clone();
    resolutions.keep(&owner, again);
    judged.analysis.resolutions = resolutions;
    let faults = judged.analysis.resolution_faults();
    let kinds = faults.into_iter().map(|fault| fault.kind).collect::<Vec<_>>();
    assert_eq!(kinds, [ResolutionFaultKind::Contradicts { recorded, offered }]);
}

/// `Card` performs no `more`.
/// REQ-CG-0093
#[test]
fn a_callee_that_nothing_declares_is_a_fault() {
    let card = card();
    let fault = fault_of("main", "more(self: abs page)", |record| {
        let Callee::Callable(CallableId::Performed { target, .. }) = callee(record) else {
            panic!("a performed method")
        };
        *target = card;
    });
    assert_eq!(fault, ResolutionFaultKind::Undeclared);
}

/// The type `Card` of the fixture.
fn card() -> TypeId {
    let judged = judged(CALLEES);
    let call = judged.call("main", "say(self: abs card, to: 1, by: 2)");
    let Callee::Callable(CallableId::Performed { target, .. }) = call.callee else {
        panic!("a performed method")
    };
    target
}

/// REQ-CG-0093
#[test]
fn arguments_that_do_not_pair_with_the_parameters_are_a_fault() {
    let twice = fault_of("main", SAY, |record| parameters(record)[2] = 1);
    assert_eq!(twice, ResolutionFaultKind::Unpaired);
    let past = fault_of("main", SAY, |record| parameters(record)[2] = 3);
    assert_eq!(past, ResolutionFaultKind::Unpaired);
    let missing = fault_of("main", SAY, |record| {
        parameters(record).pop();
    });
    assert_eq!(missing, ResolutionFaultKind::Unpaired);
}

/// REQ-CG-0093
#[test]
fn a_callee_that_gives_another_type_is_a_fault() {
    let card = card();
    let fault = fault_of("main", "pass(w: Card { n: 3, })", |record| {
        let Callee::Callable(CallableId::Verb { type_arguments, .. }) = callee(record) else {
            panic!("a verb")
        };
        let given = type_arguments[0].ty;
        assert_eq!(given, card);
        type_arguments[0].ty = TypeId::intern(given.declaration(), &[type_arguments[0]]);
    });
    assert!(matches!(fault, ResolutionFaultKind::Disagreement { .. }), "{fault:?}");
}

/// REQ-CG-0094
#[test]
fn an_argument_in_another_role_than_its_parameter_is_a_fault() {
    let fault = fault_of("main", "say(self: abs card, to: 1, by: 2)", |record| {
        // `to` is taken with `erg`, and `card` is observed.
        parameters(record).swap(0, 2);
    });
    assert_eq!(fault, ResolutionFaultKind::OtherRole { argument: 0, written: Some(Role::Abs) });
}

fn variant_fault(text: &str, change: impl FnOnce(&mut ResolvedVariant)) -> ResolutionFaultKind {
    fault_in(judged(VARIANTS), ("main", text), |record| match record {
        Resolution::Variant(variant) => change(variant),
        Resolution::Call(_) => panic!("`{text}` is no call"),
    })
}

/// REQ-CG-0093
#[test]
fn a_variant_and_a_slot_that_the_enum_does_not_declare_are_faults() {
    let constructor = "Shape.Box(high: 1, wide: 2)";
    let variant = variant_fault(constructor, |named| named.variant = 3);
    assert_eq!(variant, ResolutionFaultKind::Undeclared);
    let slot = variant_fault(constructor, |named| named.slots[0] = 2);
    assert_eq!(slot, ResolutionFaultKind::Unpaired);
    let twice = variant_fault("Option.Some(v)", |named| named.slots.push(0));
    assert_eq!(twice, ResolutionFaultKind::Unpaired);
}

/// REQ-CG-0093
#[test]
fn a_variant_of_another_enum_type_than_the_node_has_is_a_fault() {
    let shape = judged(VARIANTS).variant("main", "Shape.Pair(3)").enum_type;
    for text in ["Option[Int].Some(5)", "Option.Some(v)"] {
        let fault = variant_fault(text, |named| (named.enum_type, named.variant) = (shape, 1));
        // `Shape.Box` has two slots; the one that is written stands for the first.
        assert!(matches!(fault, ResolutionFaultKind::Disagreement { .. }), "{text}: {fault:?}");
    }
}

const BOUND: &str = "struct Page { n: Int, }
role Say { verb say(abs self: Self, erg by: Int, erg to: Int) -> Int; }
perform Say for Page {
    verb say(abs self: Page, erg by: Int, erg to: Int) -> Int { return self.n + by; }
}
verb inner[V: Say](abs v: V) -> Int { return say(self: abs v, by: 1, to: 2); }
verb main() -> Int { erg page = Page { n: 1, }; return inner(v: abs page); }";

/// REQ-CG-0093
#[test]
fn a_method_of_a_bound_in_an_instance_is_a_fault() {
    let mut analysis = judged(BOUND).analysis;
    assert_eq!(analysis.resolution_faults(), Vec::new());
    for declaration in &mut analysis.program.declarations {
        // The body of `inner` as it is written, as if it were the one of an instance.
        if let TopLevelDecl::Verb(verb) = declaration
            && verb.name == "inner"
        {
            let instance =
                VerbInstance { type_arguments: Vec::new(), void_values: BTreeSet::new() };
            verb.instance = Some(instance);
        }
    }
    let faults = analysis.resolution_faults();
    let kinds = faults.into_iter().map(|fault| fault.kind).collect::<Vec<_>>();
    assert_eq!(kinds, [ResolutionFaultKind::BoundInAnInstance]);
}

/// REQ-CG-0093
#[test]
#[cfg(debug_assertions)]
#[should_panic(expected = "break their rules (REQ-CG-0093, REQ-CG-0094)")]
fn the_gate_stops_at_a_record_of_what_a_node_names_that_breaks_its_rules() {
    let mut judged = judged(CALLEES);
    let call = judged.node("main", SAY);
    judged.analysis.resolutions = changed(&judged, ("main", call), None);
    judged.analysis.assert_records_agree();
}
