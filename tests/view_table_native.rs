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
use std::path::Path;

use actus::lexer::scan;
use actus::modules::{ModuleResolver, analyze_with_imports};
use actus::parser::parse;
use actus::semantic::analyze;

/// A kind of value that a view observes. `VALUE` is its type; `make` makes
/// one for which `see` gives 5, and `again` another.
struct Kind {
    name: &'static str,
    value: &'static str,
    declarations: &'static str,
    home: Holder,
}

/// What holds a value in its field `part`: its type, how it is made, and the
/// effect of a verb that makes it.
struct Holder {
    value: &'static str,
    made: &'static str,
    effect: &'static str,
}

const HOME: Holder = Holder { value: "Home", made: "home()", effect: "" };

const KINDS: [Kind; 5] = [
    Kind {
        name: "struct",
        value: "Thing",
        declarations: "struct Thing { erg b: Buffer, n: Int, }
verb make() -> Thing { return Thing { b: Buffer[3], n: 2, }; }
verb again() -> Thing { return Thing { b: Buffer[40], n: 1, }; }
verb see(abs x: Thing) -> Int { return buffer_length(buffer: abs x.b) + x.n; }",
        home: HOME,
    },
    Kind {
        name: "large",
        value: "Thing",
        declarations: "struct Thing { pad: Array[u8, 70000], erg b: Buffer, n: Int, }
verb make() -> Thing { return Thing { pad: Array[u8, 70000](), b: Buffer[3], n: 2, }; }
verb again() -> Thing { return Thing { pad: Array[u8, 70000](), b: Buffer[40], n: 1, }; }
verb see(abs x: Thing) -> Int { return buffer_length(buffer: abs x.b) + x.n; }",
        home: HOME,
    },
    Kind {
        name: "enum",
        value: "Thing",
        declarations: "struct Inner { erg b: Buffer, n: Int, }
enum Thing { Full(Inner), Bare(Int), }
verb make() -> Thing { return Thing.Full(Inner { b: Buffer[3], n: 2, }); }
verb again() -> Thing { return Thing.Bare(1); }
verb see(abs x: Thing) -> Int { return case abs x { Thing.Full(i) => buffer_length(buffer: abs i.b) + i.n, Thing.Bare(n) => n, }; }",
        home: HOME,
    },
    Kind {
        name: "buffer",
        value: "Buffer",
        declarations: "verb make() -> Buffer { return Buffer[5]; }
verb again() -> Buffer { return Buffer[40]; }
verb see(abs x: Buffer) -> Int { return buffer_length(buffer: abs x); }",
        home: HOME,
    },
    Kind {
        name: "contract",
        value: "Thing",
        declarations: "struct Thing { erg b: Buffer, n: Int, }
perform Drop for Thing { verb drop(ins self: Thing) { self.n = buffer_length(buffer: abs self.b); } }
verb make() -> Thing { return Thing { b: Buffer[3], n: 2, }; }
verb again() -> Thing { return Thing { b: Buffer[40], n: 1, }; }
verb see(abs x: Thing) -> Int { return buffer_length(buffer: abs x.b) + x.n; }",
        home: HOME,
    },
];

/// A value in a field of the contents of a box, which is made again when there
/// is no block for it.
const BOXED: Kind = Kind {
    name: "boxed",
    value: "Thing",
    declarations: "import { open std::boxed, };
struct Thing { erg b: Buffer, n: Int, }
verb make() -> Thing { return Thing { b: Buffer[3], n: 2, }; }
verb again() -> Thing { return Thing { b: Buffer[40], n: 1, }; }
verb see(abs x: Thing) -> Int { return buffer_length(buffer: abs x.b) + x.n; }
meta effect(\"allocation\")
verb boxed_home() -> Boxed[Home] {
    erg made = box(value: dat Home { part: make(), other: make(), n: 1, });
    return case dat made { Result.Ok(home) => home, Result.Err(_) => boxed_home(), };
}
",
    home: Holder {
        value: "Boxed[Home]",
        made: "boxed_home()",
        effect: "meta effect(\"allocation\")\n",
    },
};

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
verb tried(abs x: VALUE) -> Result[abs VALUE, Int] { return Result[abs VALUE, Int].Ok(x); }
verb handed(erg v: View) -> View { v.n += 1; return v; }
verb view(abs x: VALUE) -> View { return View { seen: x, n: 1, }; }
verb seen(abs x: VALUE) -> Seen { return Seen.Named(it: x, n: 1); }
verb see_option(abs o: Option[abs VALUE]) -> Int { return case abs o { Option.Some(x) => see(x: abs x), Option.None => 0, }; }
verb see_seen(abs o: Seen) -> Int { return case abs o { Seen.One(x) => see(x: abs x), Seen.Named(it: x, n: _) => see(x: abs x), Seen.Nobody => 0, }; }
verb first[T: Look](abs x: T) -> Int { abs v = ref shown(self: abs x); return see(x: abs v); }
verb change(ins x: VALUE) { x = again(); }
verb change_home(ins x: HOME) { x.part = again(); }
verb change_more(ins x: HOME, abs y: Int) { change_home(x: ins x); }
verb end(dat x: VALUE) { }
verb end_home(dat x: HOME) { }
verb keep(erg x: VALUE) { }
verb keep_home(erg x: HOME) { }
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
    held(
        "a branch",
        "erg v = Option[abs VALUE].None; if k == 1 { v = some(x: abs PLACE); } else { v = some(x: abs spare); }",
        OPTION,
    ),
    held(
        "a branch of a case",
        "erg v = some(x: abs spare); case k { 1 => { v = some(x: abs PLACE); }, _ => { }, };",
        OPTION,
    ),
    held(
        "a holder that is given another",
        "erg v = view(x: abs spare); v = view(x: abs PLACE);",
        "see(x: abs v.seen)",
    ),
    held(
        "an earlier turn",
        "erg v = Option[abs VALUE].None; erg u = Option[abs VALUE].None; for erg i in 0..2 { v = u; u = some(x: abs PLACE); }",
        OPTION,
    ),
    held(
        "a pattern that an arm yields",
        "erg w = some(x: abs PLACE); abs v = ref case abs w { Option.Some(y) => y, Option.None => spare, };",
        "see(x: abs v)",
    ),
    held(
        "a pattern of a result",
        "erg w = tried(x: abs PLACE); erg v = case dat w { Result.Ok(y) => some(x: abs y), Result.Err(_) => Option[abs VALUE].None, };",
        OPTION,
    ),
    held(
        "a field of a holder",
        "erg w = view(x: abs PLACE); erg v = View { seen: w.seen, n: 1, };",
        "see(x: abs v.seen)",
    ),
    held(
        "a field of a conditional",
        "erg v = View { seen: if k == 1 { PLACE } else { spare }, n: 1, };",
        "see(x: abs v.seen)",
    ),
    held(
        "a holder that is handed back",
        "erg v = handed(v: view(x: abs PLACE));",
        "see(x: abs v.seen)",
    ),
    Making {
        name: "a slice that a value holds",
        statements: "erg v = Option[abs VALUE].None; for erg i in 0..2 { if i == 0 { v = Option[abs VALUE].Some(raw_slice(buffer: abs PLACE, start: i, length: 5)); } abs w = ref raw_slice(buffer: abs PLACE, start: 0, length: i); }",
        sees: OPTION,
        held: true,
        kinds: &["buffer"],
    },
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
    Place { name: "field", owner: "HOME", made: "MADE_HOME", place: "o.part" },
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
    deed("o = MADE_HOME;", ALL_OWNERS, &["field"]),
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
    deed("change(x: ins o.other);", ALL_OWNERS, &["field"]),
    deed("o.n = 4; k = o.n - 3;", ALL_OWNERS, &["field"]),
    deed("erg moved = o.other;", OWNERS_THAT_HAND_OVER, &["field"]),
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
    let fill = |text: &str| fill(kind, &text.replace("PLACE", place.place));
    let verb = fill(&format!(
        "EFFECTverb {name}({parameter}erg start: Int) -> Int {{ erg k = start; {local} erg spare = make(); {body} }}\n"
    ));
    let call = match owner {
        "ins" => format!("lent_{name}()"),
        _ => {
            format!("{name}({}start: 1)", argument.replace("OWNED", &format!("dat {}", place.made)))
        }
    };
    let lender = match owner {
        "ins" => format!(
            "EFFECTverb lent_{name}() -> Int {{ erg o = {}; return {name}(o: ins o, start: 1); }}\n",
            place.made
        ),
        _ => String::new(),
    };
    Row { verb: verb + &fill(&lender), call: fill(&call) }
}

/// `text` for the values of `kind`.
fn fill(kind: &Kind, text: &str) -> String {
    text.replace("VALUE", kind.value)
        .replace("MADE_HOME", kind.home.made)
        .replace("HOME", kind.home.value)
        .replace("EFFECT", kind.home.effect)
}

/// The code of the first error of `source`, or `None`.
fn rejection(source: &str) -> Option<String> {
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "{errors:?} in {source}");
    let program = parse(tokens).unwrap_or_else(|error| panic!("{error:?} in {source}"));
    if source.starts_with("import ") {
        let std = Path::new(env!("CARGO_MANIFEST_DIR")).join("library/std/src");
        let modules = BTreeMap::from([("boxed".to_owned(), std.join("boxed"))]);
        let resolver = ModuleResolver::with_dependencies_and_runtime(
            "src",
            &BTreeMap::new(),
            Some(&std),
            &modules,
        );
        let error = analyze_with_imports(&program, &resolver).err()?;
        return Some(actus::diagnostics::module_diagnostic(&error).code().to_owned());
    }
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
    format!("{}{}", kind.declarations, fill(kind, VERBS))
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
            format!("EFFECTverb part{index}() -> Int {{ erg n = 0; {calls} return n; }}\n"),
        )
    });
    let (sums, parts): (Vec<_>, Vec<_>) = calls.unzip();
    let sums = sums.iter().map(|sum| format!("n += {sum}; ")).collect::<String>();
    let main =
        format!("EFFECTverb main() -> Int {{ erg n = 0; {sums} println(int: n); return 0; }}\n");
    let source = format!("{declarations}{verbs}{}", fill(kind, &(parts.concat() + &main)));
    let (label, expected) = (format!("views-{}", kind.name), (rows.len() * 5).to_string());
    match source.starts_with("import ") {
        true => {
            checked_runs::assert_project_prints(&label, &[("src/main.act", &source)], &expected)
        }
        false => checked_runs::assert_prints(&label, &source, &expected),
    }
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

/// REQ-VIEW-0102, REQ-VIEW-0105, REQ-VIEW-0110
#[test]
fn a_view_of_a_struct_with_a_drop_contract_lasts_exactly_as_long_as_its_place_stays() {
    assert_table(&KINDS[4]);
}

/// The places of a part that an assignment replaces: the owner, and the part.
const PARTS: [(&str, &str); 3] = [
    ("erg o = Pair { one: both(x: abs spare), two: fresh(), n: 1, };", "o.one"),
    (
        "erg o = Deep { pair: Pair { one: both(x: abs spare), two: fresh(), n: 1, }, };",
        "o.pair.one",
    ),
    (
        "erg o = Deep { pair: Pair { one: fresh(), two: both(x: abs spare), n: 1, }, };",
        "o.pair.two",
    ),
];

/// The values that view the part which they replace, or may.
const SELF_VIEWS: [&str; 8] = [
    "renew(x: abs PART)",
    "renewed(self: abs PART)",
    "renew_any(x: abs PART)",
    "both(x: abs PART.own)",
    "Both { own: make(), seen: Option[abs VALUE].Some(PART.own), n: 1, }",
    "Both { own: make(), seen: some(x: abs PART.own), n: 1, }",
    "if k == 1 { renew(x: abs PART) } else { fresh() }",
    "case k { 1 => fresh(), _ => both(x: abs PART.own), }",
];

/// The values that view what lasts, which is 5.
const OTHER_VIEWS: [&str; 4] = [
    "both(x: abs spare)",
    "Both { own: make(), seen: PART.seen, n: 1, }",
    "Both { own: make(), seen: if k == 1 { some(x: abs spare) } else { Option[abs VALUE].None }, n: 1, }",
    "case k { 1 => both(x: abs spare), _ => fresh(), }",
];

/// An assignment ends the value that a part had, so the new value does not view it.
/// REQ-VIEW-0114
#[test]
fn a_value_does_not_view_the_part_that_it_replaces() {
    for kind in &KINDS {
        let verbs = "struct Both { erg own: VALUE, erg seen: Option[abs VALUE], n: Int, }
struct Pair { erg one: Both, erg two: Both, n: Int, }
struct Deep { erg pair: Pair, }
role Renew { verb renewed(abs self: Self) -> Both; }
perform Renew for Both { verb renewed(abs self: Both) -> Both { return both(x: abs self.own); } }
verb both(abs x: VALUE) -> Both { return Both { own: make(), seen: some(x: abs x), n: 1, }; }
verb fresh() -> Both { return Both { own: make(), seen: Option[abs VALUE].None, n: 1, }; }
verb renew(abs x: Both) -> Both { return both(x: abs x.own); }
verb renew_any[T](abs x: T) -> T { loop { } }
";
        let declarations = declarations(kind) + &verbs.replace("VALUE", kind.value);
        let mut accepted = Vec::new();
        for (owner, part) in PARTS {
            let values = SELF_VIEWS.map(|value| (value, true)).into_iter();
            for (value, views) in values.chain(OTHER_VIEWS.map(|value| (value, false))) {
                let name = format!("replaced{}", accepted.len());
                let value = value.replace("PART", part).replace("VALUE", kind.value);
                let verb = format!(
                    "verb {name}(erg start: Int) -> Int {{ erg k = start; erg spare = make(); {owner} \
                     {part} = {value}; return see_option(o: abs {part}.seen); }}\n"
                );
                let source = format!("{declarations}{verb}verb main() -> Int {{ return 0; }}\n");
                let expected = views.then(|| "E1011".to_owned());
                assert_eq!(rejection(&source), expected, "{}: {part} = {value}", kind.name);
                if !views {
                    accepted.push(Row { verb, call: format!("{name}(start: 1)") });
                }
            }
        }
        run(kind, &declarations, &accepted);
    }
}

/// REQ-VIEW-0102, REQ-STD-0020
#[test]
fn a_view_of_the_contents_of_a_box_lasts_exactly_as_long_as_its_place_stays() {
    assert_table(&BOXED);
}
