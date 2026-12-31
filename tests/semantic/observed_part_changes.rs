//! A part that only observes leads to a participant that another owner keeps, so no action changes
//! it on that way (ADR-0046).
//! GitHub issue #324: an element hid the `abs` field before it, and `append` asked for none.
use crate::explicit_receiver_parity::assert_outcome;

const PRELUDE: &str = "struct Cell { n: Int, } \
     struct Page { n: Int, b: Buffer, nums: Array[Int, 2], cell: Cell, cells: Array[Cell, 2], } \
     struct Holder { ROLEpage: Page, } struct Holders { ROLEpages: Array[Page, 2], } \
     struct Outer { holder: Holder, } struct Hold[T] { erg v: T, } \
     role Bump { verb bump(ins self: Self); } \
     perform Bump for Cell { verb bump(ins self: Cell) { self.n = 9; } } \
     verb set_page(ins p: Page) { p.n = 3; } verb set_cell(ins c: Cell) { c.n = 3; } \
     verb set_nums(ins a: Array[Int, 2]) { a[0] = 2; } verb set_number(ins n: Int) { n = 3; } \
     verb fill(ins b: Buffer) { append(handle: ins b, byte: 1); } ";

/// The participant that is lent, and the page that it holds behind the slot `ROLE`.
const PLACES: [(&str, &str); 11] = [
    ("Holder", "h.page"),
    ("Holders", "h.pages[1]"),
    ("Outer", "h.holder.page"),
    ("Array[Holder, 2]", "h[1].page"),
    ("Boxed[Holder]", "h.page"),
    ("Boxed[Holders]", "h.pages[0]"),
    ("Array[ROLEPage, 2]", "h[0]"),
    ("Array[Array[ROLEPage, 2], 2]", "h[0][1]"),
    ("Hold[ROLEPage]", "h.v"),
    ("Hold[Array[ROLEPage, 2]]", "h.v[0]"),
    ("Array[Hold[ROLEPage], 2]", "h[0].v"),
];

/// Every action that changes a page or a part of one.
const CHANGES: [&str; 18] = [
    "PAGE.n = 5;",
    "PAGE.n += 5;",
    "PAGE.nums[0] = 3;",
    "PAGE.nums[0] += 1;",
    "PAGE.cell.n = 1;",
    "PAGE.cell = Cell { n: 2, };",
    "PAGE.cells[0].n = 1;",
    "PAGE.cells[0].n += 1;",
    "PAGE.cells[0] = Cell { n: 1, };",
    "PAGE.b[0] = 7;",
    "PAGE.b = Buffer[2];",
    "append(handle: ins PAGE.b, byte: 7);",
    "fill(b: ins PAGE.b);",
    "set_page(p: ins PAGE);",
    "set_cell(c: ins PAGE.cells[1]);",
    "set_nums(a: ins PAGE.nums);",
    "set_number(n: ins PAGE.n);",
    "bump(self: ins PAGE.cell);",
];

fn program(role: &str, holder: &str, page: &str, change: &str) -> String {
    let source = format!(
        "{PRELUDE} verb act(ins h: {holder}) {{ {} }} verb main() -> Int {{ return 0; }}",
        change.replace("PAGE", page)
    );
    source.replace("ROLE", role)
}

/// REQ-VIEW-0014, REQ-VIEW-0122
#[test]
fn no_action_changes_a_participant_through_a_part_that_observes_it() {
    for (holder, page) in PLACES {
        for change in CHANGES {
            let source = program("abs ", holder, page, change);
            assert_outcome(&source, &source, "E1095");
        }
    }
}

/// REQ-VIEW-0122
#[test]
fn every_action_changes_a_page_that_the_part_owns() {
    for (holder, page) in PLACES {
        for change in CHANGES {
            let source = program("", holder, page, change);
            assert_outcome(&source, &source, "accepted");
        }
    }
}

/// An owner of the verb that holds the view is no other case than one that was lent.
/// REQ-VIEW-0014
#[test]
fn the_owner_of_a_holder_changes_nothing_through_it() {
    for (role, code) in [("abs ", "E1095"), ("", "accepted")] {
        for change in CHANGES {
            let change = change.replace("PAGE", "own.pages[1]");
            let source = format!(
                "{PRELUDE} verb act(dat h: Holders) {{ erg own = h; {change} }} \
                 verb main() -> Int {{ return 0; }}"
            );
            let source = source.replace("ROLE", role);
            assert_outcome(&source, &source, code);
        }
    }
}

/// The message names the part that observes.
/// REQ-VIEW-0122
#[test]
fn the_message_names_the_part_that_observes() {
    for (holder, page, expected) in [
        (
            "Holders",
            "h.pages[1]",
            "cannot mutate read-only `abs` field `pages` on struct `Holders`",
        ),
        (
            "Hold[ROLEPage]",
            "h.v",
            "cannot mutate read-only `abs` field `v` on struct `Hold[abs Page]`",
        ),
        ("Array[ROLEPage, 2]", "h[0]", "cannot change what an element of `h` only observes"),
    ] {
        let source = program("abs ", holder, page, "PAGE.n = 5;");
        let (tokens, errors) = actus::lexer::scan(&source);
        assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
        let program = actus::parser::parse(tokens).expect("the program should parse");
        let error = actus::semantic::analyze(&program).expect_err("the program is rejected");
        let diagnostic = actus::diagnostics::semantic_diagnostic(&error);
        assert_eq!(diagnostic.message(), expected);
    }
}
