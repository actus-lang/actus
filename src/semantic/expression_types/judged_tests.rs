//! Unit tests of the records that the analysis makes while it judges a
//! program (REQ-CG-0050 to REQ-CG-0052, REQ-CG-0055), read back from the
//! analysis of whole programs, and of the gate that stops a build with debug
//! assertions at records that break their rules (REQ-CG-0054).

use crate::ast::{HeldType, Holding, Node, NodeId, Owner, Stmt};
use crate::lexer::SourceSpan;
use crate::semantic::{Analysis, analyze_program};

use super::tests::{held, owned, owner, program};
use super::{NodeYield, ProgramTypes};

/// A program that the analysis accepted, with its source.
pub(super) struct Judged {
    source: &'static str,
    analysis: Analysis,
}

pub(super) fn judged(source: &'static str) -> Judged {
    let analysis = analyze_program(&program(source)).expect("the program is accepted");
    Judged { source, analysis }
}

impl Judged {
    pub(super) fn owner(&self, name: &str) -> Owner<'_> {
        owner(self.analysis.program(), name)
    }

    fn record(&self, owner: &Owner<'_>, node: NodeId) -> NodeYield {
        self.analysis.types().yield_of(owner.id, node)
    }

    /// What the first expression of the owner `name` that is written `text`
    /// hands over.
    pub(super) fn handed(&self, name: &str, text: &str) -> NodeYield {
        let owner = self.owner(name);
        let mut found = None;
        owner.for_each_node(|node| {
            if let Node::Expression(expression) = node {
                let span = expression.span();
                if found.is_none() && &self.source[span.start..span.end] == text {
                    found = Some(expression.id());
                }
            }
        });
        self.record(&owner, found.unwrap_or_else(|| panic!("no expression `{text}` in `{name}`")))
    }

    /// The record of the node of the owner `name` that introduces the
    /// participant `participant`: the statement that declares an owner, a
    /// pattern binding or a `for` binding.
    pub(super) fn participant(&self, name: &str, participant: &str) -> NodeYield {
        let owner = self.owner(name);
        let mut found = None;
        owner.for_each_node(|node| {
            let introduced = match node {
                Node::Statement(Stmt::OwnerDecl { name, .. }) => name,
                Node::ForBinding(binding) => &binding.name,
                Node::PatternBinding(binding) => &binding.name,
                _ => return,
            };
            if found.is_none() && introduced == participant {
                found = Some(node.id());
            }
        });
        self.record(&owner, found.unwrap_or_else(|| panic!("no participant `{participant}`")))
    }

    /// The number of records by what they say: a value, nothing, control
    /// leaves.
    fn counts(&self) -> (usize, usize, usize) {
        let mut counts = (0, 0, 0);
        for handed in self.analysis.types().records() {
            match handed {
                NodeYield::Value(_) => counts.0 += 1,
                NodeYield::Nothing => counts.1 += 1,
                NodeYield::Leaves { .. } => counts.2 += 1,
            }
        }
        counts
    }
}

const PARTICIPANTS: &str = "struct Page { erg data: Buffer, n: Int, }
verb note() { println(int: 1); }
verb size(abs page: Page) -> Int { return page.n; }
verb pick(erg flag: Bool) -> Int {
    note();
    case flag { true => { note(); }, false => { note(); }, };
    return case flag { true => { return 1; }, false => { return 2; }, };
}
verb main() -> Int {
    erg page = Page { data: Buffer[4], n: 1, };
    erg total: Int = 0;
    for erg step in 0..3 { total = total + step; }
    erg found: Option[Buffer] = Option[Buffer].Some(Buffer[2]);
    case abs found { Option.Some(inner) => { println(buffer: abs inner); }, Option.None => { note(); }, };
    erg count: Option[Int] = Option[Int].Some(3);
    case abs count { Option.Some(number) => { println(int: number); }, Option.None => { note(); }, };
    page.n = total;
    return size(page: abs page) + pick(flag: true);
}";

/// REQ-CG-0050, REQ-CG-0054
#[test]
fn the_analysis_records_every_node_of_a_program_it_accepts() {
    let judged = judged(PARTICIPANTS);
    assert_eq!(judged.analysis.type_faults(), Vec::new());
    let (values, nothing, leaves) = judged.counts();
    assert!(values >= 30, "only {values} values recorded");
    assert!(nothing >= 5, "only {nothing} nodes recorded as handing over nothing");
    assert!(leaves >= 1, "only {leaves} nodes recorded as left by control");
}

/// REQ-CG-0051
#[test]
fn an_action_without_a_result_and_a_dropped_conditional_hand_over_nothing() {
    let judged = judged(PARTICIPANTS);
    assert_eq!(judged.handed("pick", "note()"), NodeYield::Nothing);
    assert_eq!(judged.handed("note", "println(int: 1)"), NodeYield::Nothing);
    let dropped = "case flag { true => { note(); }, false => { note(); }, }";
    assert_eq!(judged.handed("pick", dropped), NodeYield::Nothing);
}

/// REQ-CG-0051
#[test]
fn control_leaves_a_conditional_whose_arms_all_leave() {
    let judged = judged(PARTICIPANTS);
    let returned = "case flag { true => { return 1; }, false => { return 2; }, }";
    let named = owned("Int").named_type();
    assert_eq!(judged.handed("pick", returned), NodeYield::Leaves { named });
    assert_eq!(judged.handed("pick", "1"), owned("Int"));
}

const LEAVING: &str = "struct Page { data: Buffer, n: Int, }
verb size(erg n: Int) -> u8 { return 3u8; }
verb call(erg c: Bool) -> Int { erg x = size(n: if c { return 1; } else { return 2; }); return 3; }
verb negated(erg c: Bool) -> Int { erg x = -(if c { return 1; } else { return 2; }); return 3; }
verb sum(erg c: Bool) -> Int { erg x: Int = 1 + (if c { return 1; } else { return 2; }); return 3; }
verb page(erg c: Bool) -> Int {
    erg x = Page { data: Buffer[4], n: (if c { return 1; } else { return 2; }), }; return 3; }
verb main() -> Int { return 0; }";

/// Where control leaves, a call names its result, a struct value its struct, an operator what
/// its operand names, and a conditional whose arms all leave the type that its place expects.
/// REQ-CG-0051
#[test]
fn a_leaving_node_keeps_the_type_that_its_form_names() {
    let judged = judged(LEAVING);
    let leaves = "if c { return 1; } else { return 2; }";
    let named = |verb: &str, text: &str| match judged.handed(verb, text) {
        NodeYield::Leaves { named } => {
            named.map(|held| (held.type_name(SourceSpan::new(0, 0)).name, held.holding))
        }
        other => panic!("control leaves `{text}`: {other:?}"),
    };
    let owned = |name: &str| Some((name.to_owned(), Holding::Owned));
    assert_eq!(named("call", &format!("size(n: {leaves})")), owned("u8"));
    assert_eq!(named("call", leaves), owned("Int"));
    assert_eq!(named("negated", &format!("-({leaves})")), None);
    assert_eq!(named("negated", leaves), None);
    assert_eq!(named("sum", &format!("1 + ({leaves})")), owned("Int"));
    assert_eq!(
        named("page", &format!("Page {{ data: Buffer[4], n: ({leaves}), }}")),
        owned("Page")
    );
}

/// REQ-CG-0052
#[test]
fn a_made_value_is_owned_and_a_participant_is_recorded_with_its_role() {
    let judged = judged(PARTICIPANTS);
    let page = judged.handed("main", "Page { data: Buffer[4], n: 1, }");
    let NodeYield::Value(made) = page else { panic!("a struct value is a value: {page:?}") };
    assert_eq!(made.holding, Holding::Owned);
    // The statement that declares an owner records the participant; its name is a read of it.
    assert_eq!(judged.participant("main", "page"), page);
    assert_eq!(judged.handed("main", "page"), page);
    assert_eq!(judged.participant("main", "step"), owned("Int"));
    assert_eq!(judged.handed("main", "total + step"), owned("Int"));
    // `case abs` gives the binding of the payload as a view: it observes.
    assert_eq!(judged.participant("main", "inner"), held("Buffer", Holding::Observed));
    // A scalar is a value: the binding of a scalar payload owns it in every role.
    assert_eq!(judged.participant("main", "number"), owned("Int"));
    assert_eq!(judged.handed("main", "Buffer[2]"), owned("Buffer"));
}

/// REQ-CG-0050, REQ-CG-0052
#[test]
fn a_place_has_the_record_of_the_value_read_from_it() {
    let judged = judged(PARTICIPANTS);
    let owner = judged.owner("main");
    let mut places = Vec::new();
    owner.for_each_node(|node| {
        if let Node::Place(_) = node {
            places.push(judged.record(&owner, node.id()));
        }
    });
    // `total = ...` writes the binding `total`; `page.n = total` writes the field and names `page`.
    assert!(places.contains(&owned("Int")), "{places:?}");
    assert_eq!(places.len(), 3, "{places:?}");
    assert_eq!(judged.handed("size", "page.n"), owned("Int"));
}

const LITERALS: &str = "verb take(erg n: u32) -> u32 { return n; }
verb main() -> Int {
    erg a: u8 = 5;
    erg b = 6;
    erg c: u16 = 7;
    erg d: u16 = c + 8;
    erg e: i32 = -9;
    erg f: u64 = 10 as u64;
    erg g: u32 = take(n: 11);
    erg h: u8 = case b { 0 => 12, _ => 13, };
    erg i = case b { 0 => 14, _ => 15, };
    erg j: Bool = b == 16;
    17;
    return 0;
}";

/// REQ-CG-0055
#[test]
fn an_unsuffixed_literal_takes_the_type_of_the_place_that_receives_it() {
    let judged = judged(LITERALS);
    assert_eq!(judged.analysis.type_faults(), Vec::new());
    for (literal, type_name) in [
        ("5", "u8"),
        ("7", "u16"),
        ("8", "u16"),
        ("-9", "i32"),
        ("9", "i32"),
        ("10", "u64"),
        ("11", "u32"),
        ("12", "u8"),
        ("13", "u8"),
    ] {
        assert_eq!(judged.handed("main", literal), owned(type_name), "the literal `{literal}`");
    }
}

/// REQ-CG-0055
#[test]
fn an_unsuffixed_literal_is_an_int_where_the_place_gives_no_type() {
    let judged = judged(LITERALS);
    for literal in ["6", "14", "15", "16", "17", "0"] {
        assert_eq!(judged.handed("main", literal), owned("Int"), "the literal `{literal}`");
    }
    assert_eq!(judged.participant("main", "b"), owned("Int"));
    assert_eq!(judged.participant("main", "i"), owned("Int"));
}

/// REQ-CG-0050, REQ-OWN-0111, REQ-CG-0055
#[test]
fn an_if_that_ends_an_arm_as_its_value_hands_over_the_value_of_its_conditional() {
    let judged = judged(
        "verb main() -> Int {
    erg k: Int = 2;
    erg n: u8 = case k {
        0 => { if k == 1 { 21; } else if k == 2 { 22; } else { 23; } },
        _ => 24,
    };
    return n as Int;
}",
    );
    assert_eq!(judged.analysis.type_faults(), Vec::new());
    assert_eq!(judged.handed("main", "if k == 2 { 22; } else { 23; }"), owned("u8"));
    for literal in ["21", "22", "23", "24"] {
        assert_eq!(judged.handed("main", literal), owned("u8"), "the literal `{literal}`");
    }
}

/// REQ-CG-0049, REQ-CG-0050
#[test]
fn a_type_named_in_the_index_of_an_inner_place_has_its_identity() {
    let judged = judged(
        "struct Cell { flags: u8, }
struct Row { cells: Array[Cell, 4], }
struct Table { rows: Array[Row, 2], }
verb mark(ins table: Table, erg row: u8) {
    table.rows[row as Usize].cells[0].flags = 1u8;
}
verb main() -> Int { return 0; }",
    );
    assert_eq!(judged.handed("mark", "row as Usize"), owned("Usize"));
    assert_eq!(judged.analysis.type_faults(), Vec::new());
}

/// REQ-CG-0049
#[test]
fn a_declared_type_named_in_the_index_of_an_inner_place_is_resolved() {
    // Before, the name `Cell` reached the analysis unresolved and ended the compiler.
    let judged = judged(
        "struct Cell { flags: u8, }
struct Row { cells: Array[Cell, 4], }
struct Table { rows: Array[Row, 2], }
verb mark(ins table: Table) {
    table.rows[size_of[Cell]() as Usize].cells[0].flags = 1u8;
}
verb main() -> Int { return 0; }",
    );
    assert_eq!(judged.handed("mark", "size_of[Cell]()"), owned("u64"));
    assert_eq!(judged.analysis.type_faults(), Vec::new());
}

/// REQ-TYPE-0057, REQ-CG-0054
#[test]
fn a_constructor_writes_no_argument_for_a_slot_of_the_type_void() {
    let judged = judged(
        "enum Pair { Both(Void, Int), One(Int), }
verb finish() -> Result[Void, String] { return Result[Void, String].Ok(); }
verb pair() -> Pair { return Pair.Both(3); }
verb main() -> Int { return 0; }",
    );
    assert!(matches!(judged.handed("finish", "Result[Void, String].Ok()"), NodeYield::Value(_)));
    // The one argument fills the slot that takes one and has the type of that slot.
    assert_eq!(judged.handed("pair", "3"), owned("Int"));
    assert_eq!(judged.analysis.type_faults(), Vec::new());
}

/// What an operator or a copy computes from a value of a type parameter has the identity of
/// that parameter.
///
/// REQ-TYPE-0047, REQ-CG-0049, REQ-CG-0054
#[test]
fn a_value_computed_from_a_type_parameter_has_the_type_parameter() {
    let judged = judged(
        "verb g[T: Numeric](dat x: T, abs y: T, erg c: Bool) -> T {
    erg r: T = if c { -x } else { copy(value: abs y) };
    return r;
}
verb main() -> Int { return 0; }",
    );
    assert_eq!(judged.analysis.type_faults(), Vec::new());
    let parameter = judged.handed("g", "x");
    assert_eq!(judged.handed("g", "-x"), parameter);
    assert_eq!(judged.handed("g", "copy(value: abs y)"), parameter);
    assert_eq!(judged.participant("g", "r"), parameter);
}

/// A literal in an arm that has left is received by no place, and a view of a conditional is
/// what the conditional is.
/// REQ-CG-0050, REQ-CG-0054, REQ-CG-0055, REQ-OWN-0097
#[test]
fn an_unreached_literal_is_typed_by_itself_and_a_view_by_what_it_observes() {
    let judged = judged(
        "verb unreached(erg a: Bool) -> Int { \
            erg v = if a { return 1; 5 } else { true }; return 0; } \
         verb main() -> Int { erg a = true; \
            abs seen: u8 = ref (if a { 3 } else { 4 }); return 0; }",
    );
    assert_eq!(judged.handed("unreached", "5"), owned("Int"));
    assert_eq!(judged.participant("unreached", "v"), owned("Bool"));
    assert_eq!(judged.handed("main", "3"), owned("u8"));
    assert_eq!(judged.handed("main", "if a { 3 } else { 4 }"), owned("u8"));
    judged.analysis.assert_records_agree();
}

/// REQ-CG-0054
#[test]
#[cfg(debug_assertions)]
#[should_panic(expected = "break their rules (REQ-CG-0054)")]
fn the_gate_stops_at_records_that_break_their_rules() {
    let judged = judged("verb main() -> Int { return 1; }");
    let Analysis { program, model, resolutions, bodies, callees, .. } = judged.analysis;
    // The same program with no record at all: every node that has a record misses it.
    let types = ProgramTypes::default();
    let unrecorded = Analysis { program, model, types, resolutions, bodies, callees };
    unrecorded.assert_records_agree();
}

/// REQ-CG-0054
#[test]
fn the_gate_passes_the_records_that_the_analysis_made() {
    let judged = judged(PARTICIPANTS);
    judged.analysis.assert_records_agree();
}

/// The byte of `append` takes a number of every type, so a literal in it is an `Int`: a number
/// that is no byte stops the program and is never cut.
/// REQ-CG-0055, REQ-CG-0079
#[test]
fn a_literal_that_is_appended_is_an_int() {
    let judged = judged(
        "verb main() -> Int { erg b: Buffer = Buffer[4]; append(handle: ins b, byte: 300); \
         append(handle: ins b, byte: if true { 256 } else { 1 }); return 0; }",
    );
    for literal in ["300", "256", "if true { 256 } else { 1 }"] {
        assert_eq!(judged.handed("main", literal), owned("Int"), "{literal}");
    }
}

/// A conditional that ends an arm hands over what the place receives, as a literal there does.
/// REQ-CG-0055, REQ-CG-0050
#[test]
fn a_conditional_in_an_arm_takes_the_type_of_the_place() {
    let judged = judged(
        "verb act(erg c: Bool, erg p: u8) -> Int { erg x: u8 = if c { if c { 1 } else { 2 } } \
         else { p }; erg y: u8 = case c { true => if c { 3 } else { 4 }, false => p, }; return 0; } \
         verb main() -> Int { return 0; }",
    );
    for conditional in [
        "if c { 1 } else { 2 }",
        "if c { if c { 1 } else { 2 } } else { p }",
        "case c { true => if c { 3 } else { 4 }, false => p, }",
    ] {
        assert_eq!(judged.handed("act", conditional), owned("u8"), "{conditional}");
    }
}

const CALLS: &str = "struct Cell { n: Int, }
role Sized { verb size(abs self: Self) -> u16; }
perform Sized for Cell { verb size(abs self: Cell) -> u16 { return 2u16; } }
verb same[T](dat v: T) -> T { return v; }
verb quiet() { }
verb narrow(erg n: Int) -> Result[u8, Bool] { if n > 9 { return Err(false); } return Ok(3u8); }
verb act() -> Int {
    quiet();
    print(int: 1);
    flush();
    erg room = Arena[64]();
    erg cells = Array[Cell, 2]();
    erg held = place(arena: ins room, value: Cell { n: 4, });
    erg b = Buffer[4];
    append(handle: ins b, byte: 1);
    abs part = ref raw_slice(buffer: abs b, start: 0, length: 1);
    erg length = buffer_length(buffer: abs b);
    erg check = crc32(buffer: abs b, start: 0, end: 1);
    erg right = crc32_matches(buffer: abs b, start: 0, end: 1, expected: 0);
    erg one = 7u8;
    erg copied = copy(value: abs one);
    erg wide = same[u32](v: 5);
    erg cell = Cell { n: 1, };
    erg size = size(self: abs cell);
    erg bytes = size_of[Cell]();
    erg r = narrow(n: 1);
    case dat r { Result.Ok(_) => { }, Result.Err(_) => { }, };
    return 0;
}
verb main() -> Int { return 0; }";

/// The action of a call says what the call hands over: the result of the verb with the types of
/// the call, the value that an action of the language makes, or nothing.
/// REQ-CG-0080, REQ-CG-0051
#[test]
fn a_call_hands_over_what_its_action_says() {
    let judged = judged(CALLS);
    for quiet in ["quiet()", "print(int: 1)", "flush()"] {
        assert_eq!(judged.handed("act", quiet), NodeYield::Nothing, "{quiet}");
    }
    for (call, name) in [
        ("append(handle: ins b, byte: 1)", "Int"),
        ("buffer_length(buffer: abs b)", "Int"),
        ("crc32(buffer: abs b, start: 0, end: 1)", "Int"),
        ("crc32_matches(buffer: abs b, start: 0, end: 1, expected: 0)", "Int"),
        ("copy(value: abs one)", "u8"),
        ("same[u32](v: 5)", "u32"),
        ("size(self: abs cell)", "u16"),
        ("size_of[Cell]()", "u64"),
    ] {
        assert_eq!(judged.handed("act", call), owned(name), "{call}");
    }
    let placed = judged.handed("act", "Cell { n: 4, }");
    assert_eq!(judged.handed("act", "place(arena: ins room, value: Cell { n: 4, })"), placed);
    assert_eq!(judged.participant("act", "room"), judged.handed("act", "Arena[64]()"));
    assert_eq!(judged.participant("act", "cells"), judged.handed("act", "Array[Cell, 2]()"));
    let result = judged.handed("act", "narrow(n: 1)");
    assert_eq!(judged.handed("narrow", "Err(false)"), result);
    assert_eq!(judged.handed("narrow", "Ok(3u8)"), result);
}

/// A call that is declared `-> abs` lends a participant, and a number that it gives is a value. A
/// conditional with an arm that lends one is only observed.
/// REQ-CG-0085, REQ-CG-0081
#[test]
fn a_call_that_lends_a_participant_hands_over_a_view() {
    let judged = judged(
        "struct Page { n: Int, } verb seen(abs p: Page) -> abs Page { return p; } \
         verb page(abs p: Page) -> Page { return Page { n: p.n, }; } \
         verb same[T](abs v: T) -> abs T { return v; } \
         verb act(abs p: Page, abs b: Buffer, erg c: Bool) -> Int { \
         abs x = ref if c { seen(p: abs p) } else { page(p: abs p) }; \
         abs y = ref if c { page(p: abs p) } else { p }; \
         abs z = ref raw_slice(buffer: abs b, start: 0, length: 1); \
         abs w = ref same[Page](v: abs p); return x.n + y.n + w.n + buffer_length(buffer: abs z); } \
         verb main() -> Int { return 0; }",
    );
    let made = judged.handed("act", "page(p: abs p)");
    let NodeYield::Value(page) = made else { panic!("{made:?}") };
    let lent = NodeYield::Value(HeldType { holding: Holding::Observed, ..page });
    assert_eq!(made, NodeYield::Value(HeldType { holding: Holding::Owned, ..page }));
    for (text, expected) in [
        ("seen(p: abs p)", lent),
        ("same[Page](v: abs p)", lent),
        ("if c { seen(p: abs p) } else { page(p: abs p) }", lent),
        ("if c { page(p: abs p) } else { p }", made),
        ("raw_slice(buffer: abs b, start: 0, length: 1)", held("Buffer", Holding::Observed)),
    ] {
        assert_eq!(judged.handed("act", text), expected, "{text}");
    }
}
