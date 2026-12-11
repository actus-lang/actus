//! Every way to make a view against every way to change the place that it
//! observes (ADR-0046 2.3, ADR-0146).
//!
//! The rule has three parts, and each row of the table is one of them: while a
//! view lives, what changes its place is rejected at `check`; while it lives,
//! what only reads its place is accepted; and once it has ended, what changes
//! the place is accepted. The accepted rows of a kind of value are built into
//! one program, which runs on every back end under valgrind, so a view that
//! reads a place that has ended, moved or been written again fails the test.
#![cfg(unix)]

#[path = "codegen/checked_runs.rs"]
mod checked_runs;
#[path = "codegen/cli_objects.rs"]
mod cli_objects;

use std::collections::BTreeMap;

use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::analyze;

/// A kind of value that a view observes. `VALUE` is its type; `make` makes
/// one for which `see` gives 5, and `again` another.
struct Kind {
    name: &'static str,
    value: &'static str,
    declarations: &'static str,
}

const KINDS: [Kind; 4] = [
    Kind {
        name: "struct",
        value: "Thing",
        declarations: "struct Thing { erg b: Buffer, n: Int, }
verb make() -> Thing { return Thing { b: Buffer[3], n: 2, }; }
verb again() -> Thing { return Thing { b: Buffer[40], n: 1, }; }
verb see(abs x: Thing) -> Int { return buffer_length(buffer: abs x.b) + x.n; }",
    },
    Kind {
        name: "large",
        value: "Thing",
        declarations: "struct Thing { pad: Array[u8, 70000], erg b: Buffer, n: Int, }
verb make() -> Thing { return Thing { pad: Array[u8, 70000](), b: Buffer[3], n: 2, }; }
verb again() -> Thing { return Thing { pad: Array[u8, 70000](), b: Buffer[40], n: 1, }; }
verb see(abs x: Thing) -> Int { return buffer_length(buffer: abs x.b) + x.n; }",
    },
    Kind {
        name: "enum",
        value: "Thing",
        declarations: "struct Inner { erg b: Buffer, n: Int, }
enum Thing { Full(Inner), Bare(Int), }
verb make() -> Thing { return Thing.Full(Inner { b: Buffer[3], n: 2, }); }
verb again() -> Thing { return Thing.Bare(1); }
verb see(abs x: Thing) -> Int { return case abs x { Thing.Full(i) => buffer_length(buffer: abs i.b) + i.n, Thing.Bare(n) => n, }; }",
    },
    Kind {
        name: "buffer",
        value: "Buffer",
        declarations: "verb make() -> Buffer { return Buffer[5]; }
verb again() -> Buffer { return Buffer[40]; }
verb see(abs x: Buffer) -> Int { return buffer_length(buffer: abs x); }",
    },
];

/// What every kind of value does: verbs that view it and verbs that change it.
const VERBS: &str = "
struct Home { erg part: VALUE, erg other: VALUE, n: Int, }
struct View { abs seen: VALUE, n: Int, }
struct Store { erg views: Array[Option[abs VALUE], 2], n: Int, }
struct Taken { erg part: VALUE, n: Int, }
enum Seen { One(abs VALUE), Named { it: abs VALUE, n: Int, }, Nobody, }
role Look { verb shown(abs self: Self) -> abs VALUE; verb held(abs self: Self) -> Option[abs VALUE]; verb renew(ins self: Self); }
perform Look for VALUE {
    verb shown(abs self: VALUE) -> abs VALUE { return self; }
    verb held(abs self: VALUE) -> Option[abs VALUE] { return Option[abs VALUE].Some(self); }
    verb renew(ins self: VALUE) { self = again(); }
}
verb home() -> Home { return Home { part: make(), other: make(), n: 1, }; }
verb same(abs x: VALUE) -> abs VALUE { return x; }
verb one(abs x: VALUE, erg n: Int) -> abs VALUE { return ref x; }
verb any[T](abs x: T) -> abs T { return x; }
verb some[T](abs x: T) -> Option[abs T] { return Option[abs T].Some(x); }
verb view(abs x: VALUE) -> View { return View { seen: x, n: 1, }; }
verb seen(abs x: VALUE) -> Seen { return Seen.Named(it: x, n: 1); }
verb see_option(abs o: Option[abs VALUE]) -> Int { return case abs o { Option.Some(x) => see(x: abs x), Option.None => 0, }; }
verb see_seen(abs o: Seen) -> Int { return case abs o { Seen.One(x) => see(x: abs x), Seen.Named(it: x, n: _) => see(x: abs x), Seen.Nobody => 0, }; }
verb first[T: Look](abs x: T) -> Int { abs v = ref shown(self: abs x); return see(x: abs v); }
verb change(ins x: VALUE) { x = again(); }
verb change_home(ins x: Home) { x.part = again(); }
verb change_more(ins x: Home, abs y: Int) { change_home(x: ins x); }
verb end(dat x: VALUE) { }
verb end_home(dat x: Home) { }
verb keep(erg x: VALUE) { }
verb keep_home(erg x: Home) { }
";

/// A way to make a view of the place `PLACE`: the statements that make it, and
/// what it sees, which is 5.
struct Making {
    name: &'static str,
    statements: &'static str,
    sees: &'static str,
    /// Whether a value holds the view; no value holds a view of a participant
    /// that the caller lent (ADR-0046 2.4).
    held: bool,
    /// The kinds of value that it makes a view of; none names all of them.
    kinds: &'static [&'static str],
}

/// A view that a binding is.
const fn seen(name: &'static str, statements: &'static str) -> Making {
    Making { name, statements, sees: "see(x: abs v)", held: false, kinds: ALL }
}

/// A view that a value holds.
const fn held(name: &'static str, statements: &'static str, sees: &'static str) -> Making {
    Making { name, statements, sees, held: true, kinds: ALL }
}

const OPTION: &str = "see_option(o: abs v)";

const MAKINGS: &[Making] = &[
    seen("a binding", "abs v = ref PLACE;"),
    held("an option of a binding", "abs w = ref PLACE; erg v = some(x: abs w);", OPTION),
    seen("a verb", "abs v = ref same(x: abs PLACE);"),
    seen("a verb with a number", "abs v = ref one(x: abs PLACE, n: k);"),
    seen("a view of a view", "abs w = ref same(x: abs PLACE); abs v = ref one(x: abs w, n: 1);"),
    seen("a role method", "abs v = ref shown(self: abs PLACE);"),
    seen("a generic verb", "abs v = ref any(x: abs PLACE);"),
    seen("a generic verb with its type", "abs v = ref any[VALUE](x: abs PLACE);"),
    seen("an if", "abs v = ref if k == 1 { PLACE } else { spare };"),
    seen(
        "an if of calls",
        "abs v = ref if k == 1 { same(x: abs PLACE) } else { shown(self: abs spare) };",
    ),
    seen("a case", "abs v = ref case k { 1 => PLACE, _ => spare, };"),
    held("an option", "erg v = Option[abs VALUE].Some(PLACE);", OPTION),
    held(
        "a chosen option",
        "erg v = if k == 1 { Option[abs VALUE].Some(PLACE) } else { Option[abs VALUE].None };",
        OPTION,
    ),
    held("an option of a verb", "erg v = some(x: abs PLACE);", OPTION),
    held("an option of a generic verb", "erg v = some[VALUE](x: abs PLACE);", OPTION),
    held("an option of a role method", "erg v = held(self: abs PLACE);", OPTION),
    held("a struct", "erg v = View { seen: PLACE, n: 1, };", "see(x: abs v.seen)"),
    held("a struct of a verb", "erg v = view(x: abs PLACE);", "see(x: abs v.seen)"),
    held("a view of a struct", "erg w = view(x: abs PLACE); abs v = ref w.seen;", "see(x: abs v)"),
    held("a field of a call", "abs v = ref view(x: abs PLACE).seen;", "see(x: abs v)"),
    held("a payload", "erg v = Seen.One(PLACE);", "see_seen(o: abs v)"),
    held("a payload of a verb", "erg v = seen(x: abs PLACE);", "see_seen(o: abs v)"),
    held(
        "a place of another scope",
        "erg v = Option[abs VALUE].None; { if k == 1 { v = Option[abs VALUE].Some(PLACE); } }",
        OPTION,
    ),
    held(
        "an element",
        "erg v = Store { views: Array[Option[abs VALUE], 2](), n: 1, }; v.views[k] = some(x: abs PLACE);",
        "see_option(o: abs v.views[1])",
    ),
    held(
        "a loop",
        "erg v = Option[abs VALUE].None; loop { k += 1; if k == 3 { v = held(self: abs PLACE); k = 1; break; } }",
        OPTION,
    ),
    Making {
        name: "a slice",
        statements: "abs v = ref raw_slice(buffer: abs PLACE, start: 0, length: 5);",
        sees: "see(x: abs v)",
        held: false,
        kinds: &["buffer"],
    },
];

/// Where the place is: the owner that holds it, and its name.
struct Place {
    name: &'static str,
    /// The declaration of the owner `o` as the role makes it.
    owner: &'static str,
    made: &'static str,
    place: &'static str,
}

const PLACES: &[Place] = &[
    Place { name: "whole", owner: "VALUE", made: "make()", place: "o" },
    Place { name: "field", owner: "Home", made: "home()", place: "o.part" },
];

/// What is done with the place or with its owner. `OWNERS` names the roles of
/// the owner that it can be done with.
struct Deed {
    statements: &'static str,
    owners: &'static [&'static str],
    places: &'static [&'static str],
    kinds: &'static [&'static str],
}

const ALL_OWNERS: &[&str] = &["erg", "ins"];
const OWNERS_THAT_HAND_OVER: &[&str] = &["erg", "dat"];
const ALL: &[&str] = &[];

const fn deed(
    statements: &'static str,
    owners: &'static [&'static str],
    places: &'static [&'static str],
) -> Deed {
    Deed { statements, owners, places, kinds: ALL }
}

/// What changes the place.
const CHANGES: &[Deed] = &[
    deed("o = make();", ALL_OWNERS, &["whole"]),
    deed("o = home();", ALL_OWNERS, &["field"]),
    deed("o.part = again();", ALL_OWNERS, &["field"]),
    deed("change(x: ins o);", ALL_OWNERS, &["whole"]),
    deed("change(x: ins o.part);", ALL_OWNERS, &["field"]),
    deed("change_home(x: ins o);", ALL_OWNERS, &["field"]),
    deed("change_more(x: ins o, y: abs k);", ALL_OWNERS, &["field"]),
    deed("renew(self: ins o);", ALL_OWNERS, &["whole"]),
    deed("renew(self: ins o.part);", ALL_OWNERS, &["field"]),
    deed("if k == 1 { o = again(); }", ALL_OWNERS, &["whole"]),
    deed("case k { 1 => { change(x: ins o); }, _ => {}, };", ALL_OWNERS, &["whole"]),
    deed("for erg i in 0..2 { o = again(); }", ALL_OWNERS, &["whole"]),
    deed("{ { o.part = make(); } }", ALL_OWNERS, &["field"]),
    deed("end(x: dat o);", OWNERS_THAT_HAND_OVER, &["whole"]),
    deed("end(x: dat o.part);", OWNERS_THAT_HAND_OVER, &["field"]),
    deed("end_home(x: dat o);", OWNERS_THAT_HAND_OVER, &["field"]),
    deed("keep(x: erg o);", OWNERS_THAT_HAND_OVER, &["whole"]),
    deed("keep_home(x: erg o);", OWNERS_THAT_HAND_OVER, &["field"]),
    deed("drop(o);", OWNERS_THAT_HAND_OVER, ALL),
    deed("erg moved = o;", OWNERS_THAT_HAND_OVER, ALL),
    deed("erg moved = o.part;", OWNERS_THAT_HAND_OVER, &["field"]),
    deed("erg moved = Taken { part: o, n: 1, };", OWNERS_THAT_HAND_OVER, &["whole"]),
    Deed {
        statements: "append(ins o, 1u8);",
        owners: ALL_OWNERS,
        places: &["whole"],
        kinds: &["buffer"],
    },
    Deed {
        statements: "o.n = 4;",
        owners: ALL_OWNERS,
        places: &["whole"],
        kinds: &["struct", "large"],
    },
];

/// What only reads it.
const READS: &[Deed] = &[
    deed("erg read = see(x: abs PLACE); k = k + read - read;", ALL, ALL),
    deed("abs more = ref same(x: abs PLACE); k = k + see(x: abs more) - 5;", ALL, ALL),
    deed("{ erg more = view(x: abs spare); k = k + more.n - 1; }", ALL, ALL),
    deed("k = k + first(x: abs spare) - 5;", ALL, ALL),
    deed("end(x: dat make());", ALL, ALL),
];

impl Deed {
    fn fits(&self, kind: &Kind, owner: &str, place: &Place) -> bool {
        let fits = |list: &[&str], name: &str| list.is_empty() || list.contains(&name);
        fits(self.owners, owner) && fits(self.places, place.name) && fits(self.kinds, kind.name)
    }
}

const OWNERS: [&str; 3] = ["erg", "dat", "ins"];

/// One row: a verb `row` that makes a view, sees it and does a deed, and the
/// expression that calls it, which is 5.
struct Row {
    verb: String,
    call: String,
}

/// The row of `kind` in which `body` runs, where `o` is the owner in the role
/// `owner` of the place `place`.
fn row(kind: &Kind, owner: &str, place: &Place, body: &str, name: &str) -> Row {
    let (parameter, argument, local) = match owner {
        "erg" => (String::new(), String::new(), format!("erg o = {};", place.made)),
        _ => (format!("{owner} o: {}, ", place.owner), "o: OWNED, ".to_owned(), String::new()),
    };
    let fill = |text: &str| text.replace("PLACE", place.place).replace("VALUE", kind.value);
    let verb = fill(&format!(
        "verb {name}({parameter}erg start: Int) -> Int {{ erg k = start; {local} erg spare = make(); {body} }}\n"
    ));
    let call = match owner {
        "ins" => format!("lent_{name}()"),
        _ => {
            format!("{name}({}start: 1)", argument.replace("OWNED", &format!("dat {}", place.made)))
        }
    };
    let lender = match owner {
        "ins" => format!(
            "verb lent_{name}() -> Int {{ erg o = {}; return {name}(o: ins o, start: 1); }}\n",
            place.made
        ),
        _ => String::new(),
    };
    Row { verb: verb + &lender, call }
}

/// The code of the first error of `source`, or `None`.
fn rejection(source: &str) -> Option<String> {
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "{errors:?} in {source}");
    let program = parse(tokens).unwrap_or_else(|error| panic!("{error:?} in {source}"));
    let error = analyze(&program).err()?;
    Some(actus::diagnostics::semantic_diagnostic(&error).code().to_owned())
}

/// The kinds of rows, and what `check` says of each.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Part {
    ChangedWhileItLives,
    ReadWhileItLives,
    ChangedAfterIt,
}

/// The rows of `kind` with what each of them is, and its name.
fn rows(kind: &Kind) -> Vec<(Part, String, Row)> {
    let mut rows = Vec::new();
    for (owner, place, making) in OWNERS.iter().flat_map(|owner| {
        PLACES
            .iter()
            .flat_map(move |place| MAKINGS.iter().map(move |making| (owner, place, making)))
    }) {
        let deeds = CHANGES.iter().map(|deed| (true, deed)).chain(READS.iter().map(|d| (false, d)));
        for (number, (changes, deed)) in deeds.enumerate() {
            // The owner is lent by the caller, which keeps it.
            let makes = making.kinds.is_empty() || making.kinds.contains(&kind.name);
            if !makes || !deed.fits(kind, owner, place) || (*owner == "ins" && making.held) {
                continue;
            }
            let (statements, sees) = (making.statements, making.sees);
            let lives =
                format!("{statements} erg r = {sees}; {} return r + {sees} - 5;", deed.statements);
            let ended = format!(
                "erg r = 0; {{ {statements} r = {sees}; }} k = 1; {} return r;",
                deed.statements
            );
            let label = format!(
                "{} {owner} {} {}: {}",
                kind.name, place.name, making.name, deed.statements
            );
            let name = |part: &str| format!("{part}_{}", rows_name(&label, number));
            let mut add = |part: Part, body: &str, prefix: &str| {
                let row = row(kind, owner, place, body, &name(prefix));
                rows.push((part, format!("{part:?}: {label}"), row));
            };
            if changes {
                add(Part::ChangedWhileItLives, &lives, "live");
                add(Part::ChangedAfterIt, &ended, "ended");
            } else {
                add(Part::ReadWhileItLives, &lives, "read");
            }
        }
    }
    rows
}

/// A name for the row `label`.
fn rows_name(label: &str, number: usize) -> String {
    let letters = label.split(':').next().unwrap_or(label).chars();
    let name = letters.map(|letter| if letter.is_ascii_alphanumeric() { letter } else { '_' });
    format!("{}_{number}", name.collect::<String>())
}

fn declarations(kind: &Kind) -> String {
    format!("{}{}", kind.declarations, VERBS.replace("VALUE", kind.value))
}

/// Judges every row of `kind` and runs the accepted ones.
fn assert_table(kind: &Kind) {
    let declarations = declarations(kind);
    let mut accepted = Vec::new();
    let mut judged = BTreeMap::<Part, usize>::new();
    let mut wrong = Vec::new();
    for (part, label, row) in rows(kind) {
        let source = format!("{declarations}{}verb main() -> Int {{ return 0; }}\n", row.verb);
        let found = rejection(&source);
        if found.is_some() != (part == Part::ChangedWhileItLives) {
            wrong.push(format!("{label}: {found:?}"));
        }
        *judged.entry(part).or_default() += 1;
        if found.is_none() {
            accepted.push(row);
        }
    }
    eprintln!("{}: {judged:?}", kind.name);
    assert!(wrong.is_empty(), "{} rows are wrong:\n{}", wrong.len(), wrong.join("\n"));
    assert!(judged.values().all(|rows| *rows > 100), "{judged:?}");
    run(kind, &declarations, &accepted);
}

/// Runs `rows` in one program: each of them sees 5.
fn run(kind: &Kind, declarations: &str, rows: &[Row]) {
    let verbs = rows.iter().map(|row| row.verb.as_str()).collect::<String>();
    let calls = rows.chunks(20).enumerate().map(|(index, rows)| {
        let calls = rows.iter().map(|row| format!("n += {}; ", row.call)).collect::<String>();
        (
            format!("part{index}()"),
            format!("verb part{index}() -> Int {{ erg n = 0; {calls} return n; }}\n"),
        )
    });
    let (sums, parts): (Vec<_>, Vec<_>) = calls.unzip();
    let sums = sums.iter().map(|sum| format!("n += {sum}; ")).collect::<String>();
    let main = format!("verb main() -> Int {{ erg n = 0; {sums} println(int: n); return 0; }}\n");
    let source = format!("{declarations}{verbs}{}{main}", parts.concat());
    checked_runs::assert_prints(
        &format!("views-{}", kind.name),
        &source,
        &(rows.len() * 5).to_string(),
    );
}

/// REQ-VIEW-0102, REQ-VIEW-0106, REQ-VIEW-0002, REQ-VIEW-0020, REQ-VIEW-0023, REQ-VIEW-0025
#[test]
fn a_view_of_a_struct_lasts_exactly_as_long_as_its_place_stays() {
    assert_table(&KINDS[0]);
}

/// REQ-VIEW-0102, REQ-CG-0043
#[test]
fn a_view_of_a_large_struct_lasts_exactly_as_long_as_its_place_stays() {
    assert_table(&KINDS[1]);
}

/// REQ-VIEW-0102, REQ-VIEW-0103
#[test]
fn a_view_of_an_enum_lasts_exactly_as_long_as_its_place_stays() {
    assert_table(&KINDS[2]);
}

/// REQ-VIEW-0102, REQ-CG-0021
#[test]
fn a_view_of_a_buffer_lasts_exactly_as_long_as_its_place_stays() {
    assert_table(&KINDS[3]);
}
