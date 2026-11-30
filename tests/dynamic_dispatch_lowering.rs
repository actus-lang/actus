//! The backend-neutral lowering of the calls on `abs dynamic` role objects
//! (ADR-0017, REQ-CG-0012): the vtable symbol and its slot order are the same
//! however the program declares its performances and methods, and a call
//! names the slot of its method.

use actus::codegen::{BackendInstruction, BackendModule, lower_scalar_program};

/// The program with its performances and the methods of each in the order
/// `reversed` selects.
fn program(reversed: bool) -> String {
    let performers = |name: &str, base: u32| {
        let speak = format!("verb speak(abs self: {name}) -> Int {{ return self.n + {base}; }} ");
        let add = format!("verb add(abs self: {name}, ins total: Int) {{ total += self.n; }} ");
        if reversed { format!("{add}{speak}") } else { format!("{speak}{add}") }
    };
    let a = format!("perform Speaker for A {{ {} }} ", performers("A", 10));
    let b = format!("perform Speaker for B {{ {} }} ", performers("B", 20));
    let (first, second) = if reversed { (b, a) } else { (a, b) };
    format!(
        "role Speaker {{ verb speak(abs self: Self) -> Int; \
         verb add(abs self: Self, ins total: Int); }} \
         struct A {{ n: Int, }} struct B {{ n: Int, }} {first}{second}\
         verb say(abs who: dynamic Speaker) -> Int {{ return speak(self: abs who); }} \
         verb accumulate(abs who: dynamic Speaker, ins total: Int) {{ add(self: abs who, total: ins total); }} \
         verb main() -> Int {{ erg a = A {{ n: 1, }}; erg b = B {{ n: 2, }}; \
         erg total: Int = 0; accumulate(who: abs b, total: ins total); \
         return say(who: abs a) + say(who: abs b); }}"
    )
}

fn lower(source: &str) -> BackendModule {
    let (tokens, errors) = actus::lexer::scan(source);
    assert!(errors.is_empty(), "fixture should lex: {errors:?}");
    let program = actus::parser::parse(tokens).expect("fixture should parse");
    lower_scalar_program("actus_root", &program, None).expect("dynamic calls should lower")
}

fn instructions(module: &BackendModule) -> Vec<&BackendInstruction> {
    module
        .functions
        .iter()
        .flat_map(|function| function.blocks.iter())
        .flat_map(|block| block.instructions.iter())
        .collect()
}

/// The vtable symbol and the slot symbols of a dynamic object built in a
/// module.
type ObjectFact = (String, Vec<String>);

/// The method and the slot of a dynamic call in a module.
type CallFact = (String, u32);

/// The vtable symbol and the slot symbols of every dynamic object built in
/// the module, and the slot of every dynamic call, sorted for comparison.
fn dispatch_facts(module: &BackendModule) -> (Vec<ObjectFact>, Vec<CallFact>) {
    let mut objects = Vec::new();
    let mut calls = Vec::new();
    for instruction in instructions(module) {
        match instruction {
            BackendInstruction::DynamicObjectConstruct { vtable, slots, .. } => objects.push((
                vtable.as_str().to_owned(),
                slots.iter().map(|slot| slot.as_str().to_owned()).collect(),
            )),
            BackendInstruction::DynamicCall { callee, slot, .. } => {
                let method = callee.as_str().split("__").nth(1).unwrap_or_default();
                calls.push((method.to_owned(), *slot));
            }
            _ => {}
        }
    }
    objects.sort();
    objects.dedup();
    calls.sort();
    calls.dedup();
    (objects, calls)
}

/// REQ-CG-0012
#[test]
fn a_vtable_symbol_follows_the_role_and_the_type() {
    let (objects, _) = dispatch_facts(&lower(&program(false)));
    let names = objects.iter().map(|(symbol, _)| symbol.as_str()).collect::<Vec<_>>();
    assert_eq!(names, ["actus_root__vtable_Speaker__A", "actus_root__vtable_Speaker__B"]);
}

/// REQ-CG-0012
#[test]
fn the_slots_of_a_vtable_are_in_the_canonical_order_of_the_performances() {
    let (objects, _) = dispatch_facts(&lower(&program(false)));
    for (_, slots) in &objects {
        let mut sorted = slots.clone();
        sorted.sort();
        assert_eq!(slots, &sorted);
        assert_eq!(slots.len(), 2);
        assert!(slots[0].contains("performance_add_"), "{slots:?}");
        assert!(slots[1].contains("performance_speak_"), "{slots:?}");
    }
}

/// REQ-CG-0012
#[test]
fn the_symbols_and_the_slots_do_not_depend_on_the_declaration_order() {
    let declared = dispatch_facts(&lower(&program(false)));
    let reversed = dispatch_facts(&lower(&program(true)));
    assert_eq!(declared, reversed);
}

/// REQ-CG-0012
#[test]
fn a_call_names_the_slot_of_its_method() {
    let (_, calls) = dispatch_facts(&lower(&program(false)));
    assert_eq!(calls, [("performance_add".to_owned(), 0), ("performance_speak".to_owned(), 1)]);
}
