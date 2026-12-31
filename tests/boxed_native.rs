//! `Boxed[T]`, the owner of one value in a block of its own (ADR-0147), in
//! programs that run. Every program is a project with the standard library. It
//! is built on every back end that is built in and runs under valgrind when
//! it is installed, so a block that is leaked, freed twice or used after it
//! was freed fails the test.
#![cfg(unix)]

use std::fs;
use std::process::Command;

#[path = "boxed/support.rs"]
mod support;

use support::{MAIN, assert_page_runs, assert_project_runs, assert_run_prints, build};

/// The contents are read, written, lent and observed in place, and the box is
/// handed over.
///
/// REQ-STD-0018, REQ-STD-0019, REQ-STD-0020
#[test]
fn a_box_holds_a_value_larger_than_a_frame() {
    assert_run_prints(
        "holds",
        "    erg page = make(count: 10)?;
    fill(page: ins page);
    page.count += 20;
    page.bytes[3] = 9;
    println(int: look(page: abs page));
    println(int: (page.bytes[3] as Int) + (page.bytes[4] as Int));
    println(int: end(page: dat page));",
        "38 9 12 11 31",
    );
}

/// The contents end before the block is freed, as a struct releases its
/// fields: its own drop contract, then the last declared field first.
///
/// REQ-STD-0018
#[test]
fn the_release_of_a_box_ends_its_contents_in_the_order_of_a_struct() {
    let source = r#"
struct Sheet { erg first: Node, erg page: Boxed[Page], erg last: Node, pad: Array[u8, 70000], }

perform Drop for Sheet {
    verb drop(ins self: Sheet) { println(string: "sheet"); }
}

meta effect("allocation")
verb run() -> Result[Int, BoxedError] {
    erg page = make(count: 10)?;
    erg sheet = box(value: dat Sheet {
        first: Node { id: 1, },
        page: page,
        last: Node { id: 2, },
        pad: Array[u8, 70000](),
    })?;
    println(int: sheet.page.count);
    return Ok(0);
}
"#;
    assert_page_runs("order", source, "10 sheet 2 12 11 1");
}

/// An assignment releases the box it replaces, in a loop and on one path of a
/// branch.
///
/// REQ-STD-0018, REQ-CLEAN-0024
#[test]
fn an_assignment_releases_the_box_it_replaces() {
    assert_run_prints(
        "replace",
        "    erg page = make(count: 10)?;
    erg round = 0;
    loop {
        if round == 2 { break; }
        erg next = make(count: 20 + round * 10)?;
        page = next;
        round += 1;
    }
    println(string: \"branch\");
    erg other = make(count: 50)?;
    if page.count == 30 { page = other; } else { println(int: end(page: dat other)); }
    println(int: page.count);",
        "12 11 22 21 branch 32 31 50 52 51",
    );
}

/// An early `return` and the failure of a `?` release the boxes that are
/// still owned.
///
/// REQ-STD-0018
#[test]
fn an_early_exit_releases_the_boxes_that_are_owned() {
    let source = r#"
meta effect("allocation")
verb early(erg stop: Bool) -> Result[Int, BoxedError] {
    erg first = make(count: 10)?;
    if stop { return Ok(first.count); }
    erg second = make(count: 20)?;
    erg failed = fail()?;
    return Ok(failed + second.count);
}

verb fail() -> Result[Int, BoxedError] {
    return Err(BoxedError.AllocationFailure);
}

meta effect("allocation")
verb run() -> Result[Int, BoxedError] {
    erg stopped = early(stop: true)?;
    println(int: stopped);
    erg failed = early(stop: false);
    println(int: case dat failed { Result.Ok(_) => 1, Result.Err(_) => 2, });
    return Ok(0);
}
"#;
    assert_page_runs("early", source, "12 11 10 22 21 12 11 2");
}

/// An owner field that moved out is not released with the box, and one that
/// was given a value again is.
///
/// REQ-STD-0023
#[test]
fn a_partly_moved_box_releases_the_rest_and_its_block() {
    assert_run_prints(
        "partial",
        "    erg page = make(count: 10)?;
    erg kept = page.last;
    erg title = page.title;
    println(int: page.count + buffer_length(buffer: abs title));
    erg whole = make(count: 20)?;
    erg out = whole.first;
    whole.first = Node { id: 90, };
    println(int: look(page: abs whole));
    println(int: kept.id + out.id);",
        "13 20 33 21 22 90 12 11",
    );
}

/// A box in a field, in an `Option` and in an element is released by the
/// owner that holds it.
///
/// REQ-STD-0018, REQ-STD-0021
#[test]
fn a_box_in_a_field_an_option_or_an_element_is_released_by_its_holder() {
    let source = r#"
struct Slot { erg page: Boxed[Page], n: Int, }

verb count(abs held: Option[Boxed[Page]]) -> Int {
    return case abs held { Option.Some(page) => look(page: abs page), Option.None => -1, };
}

verb take(dat held: Option[Boxed[Page]]) -> Int {
    return case dat held { Option.Some(page) => page.count, Option.None => 0, };
}

meta effect("allocation")
verb run() -> Result[Int, BoxedError] {
    erg a = make(count: 10)?;
    erg slot = Slot { page: a, n: 1, };
    fill(page: ins slot.page);
    erg b = make(count: 20)?;
    slot.page = b;
    erg pages = Array[Option[Boxed[Page]], 3]();
    erg c = make(count: 30)?;
    pages[1] = Option[Boxed[Page]].Some(c);
    println(int: count(held: abs pages[0]) + count(held: abs pages[1]));
    erg d = make(count: 40)?;
    pages[1] = Option[Boxed[Page]].Some(d);
    erg e = make(count: 50)?;
    println(int: take(held: dat Option[Boxed[Page]].Some(e)));
    println(int: take(held: dat Option[Boxed[Page]].None));
    println(int: slot.page.count);
    return Ok(0);
}
"#;
    assert_page_runs("holders", source, "12 11 29 32 31 52 51 50 0 20 42 41 22 21");
}

/// A box that holds an `Option` of a box reads the inner block only when the
/// outer one exists.
///
/// REQ-CG-0046
#[test]
fn boxes_inside_options_of_boxes_are_released_once() {
    let source = r#"
struct Grid { pad: Array[u8, 66000], slots: Array[Option[Inner], 3], last: Int, }
struct Inner { erg page: Boxed[Page], erg spare: Option[Boxed[Page]], }

verb keep(dat grid: Option[Boxed[Grid]]) {}

meta effect("allocation")
verb run() -> Result[Int, BoxedError] {
    erg grid = box(value: dat Grid {
        pad: Array[u8, 66000](),
        slots: Array[Option[Inner], 3](),
        last: 4,
    })?;
    erg a = make(count: 10)?;
    grid.slots[1] = Option[Inner].Some(Inner { page: a, spare: Option[Boxed[Page]].None, });
    erg b = make(count: 20)?;
    erg c = make(count: 30)?;
    grid.slots[2] = Option[Inner].Some(Inner { page: b, spare: Option[Boxed[Page]].Some(c), });
    keep(grid: dat Option[Boxed[Grid]].None);
    keep(grid: dat Option[Boxed[Grid]].Some(grid));
    return Ok(0);
}
"#;
    assert_page_runs("nested", source, "32 31 22 21 12 11");
}

/// An `ins` parameter of a box takes the place that holds it, so the box that
/// the callee leaves there is the one the caller owns.
///
/// REQ-STD-0020
#[test]
fn a_box_lent_with_ins_can_be_replaced() {
    let source = r#"
struct Slot { erg page: Boxed[Page], n: Int, }

verb swap(ins page: Boxed[Page], dat next: Boxed[Page]) {
    page.count += 5;
    println(int: page.count);
    page = next;
    page.count += 1;
}

meta effect("allocation")
verb renew(ins page: Boxed[Page], erg early: Bool) -> Result[Int, BoxedError] {
    erg next = make(count: 30)?;
    if early {
        swap(page: ins page, next: dat next);
        return Ok(page.count);
    }
    page = next;
    return Ok(0);
}

meta effect("allocation")
verb run() -> Result[Int, BoxedError] {
    erg page = make(count: 10)?;
    erg next = make(count: 20)?;
    swap(page: ins page, next: dat next);
    println(int: page.count);
    erg first = renew(page: ins page, early: true)?;
    erg second = renew(page: ins page, early: false)?;
    println(int: first + second + page.count);
    erg slot = Slot { page: page, n: 1, };
    erg last = make(count: 40)?;
    swap(page: ins slot.page, next: dat last);
    println(int: slot.page.count);
    return Ok(0);
}
"#;
    let expected = "15 12 11 21 26 22 21 32 31 61 35 32 31 41 42 41";
    assert_page_runs("lent", source, expected);
}

/// The parts of the value are written into the block wherever they come from.
///
/// REQ-STD-0019
#[test]
fn every_part_of_a_literal_reaches_the_block() {
    let source = r#"
struct Point { x: Int, y: Int, }
struct Pair { erg left: Node, erg right: Node, }
struct View { abs bytes: Buffer, n: Int, }
struct Sheet {
    pad: Array[u8, 70000], n: Int, point: Point, erg pair: Pair, erg held: Node,
    points: Array[Point, 3], erg maybe: Option[Node], small: u8, wide: u64, flag: Bool,
}

verb pair(erg id: Int) -> Pair {
    return Pair { left: Node { id: id, }, right: Node { id: id + 1, }, };
}

verb point() -> Point { return Point { x: 8, y: 9, }; }

meta effect("allocation")
verb sheet(erg choose: Bool, dat spare: Pair) -> Result[Boxed[Sheet], BoxedError] {
    return box(value: dat Sheet {
        pad: Array[u8, 70000](), n: if choose { 1 } else { 2 }, point: point(),
        pair: pair(id: 10), held: spare.right, points: Array[Point, 3](),
        maybe: Option[Node].Some(Node { id: 33, }), small: 200, wide: 5000000000u64,
        flag: choose && true,
    });
}

meta effect("allocation")
verb run() -> Result[Int, BoxedError] {
    erg sheet = sheet(choose: true, spare: dat pair(id: 20))?;
    println(int: sheet.n + sheet.point.x + sheet.point.y + sheet.points[1].x);
    println(int: (sheet.small as Int) + ((sheet.wide / 1000000000u64) as Int));
    if sheet.flag { println(string: "flag"); }
    erg buffer = Buffer[6];
    erg view = box(value: dat View { bytes: ref buffer, n: 2, })?;
    println(int: buffer_length(buffer: abs view.bytes) + view.n);
    return Ok(0);
}
"#;
    assert_page_runs("parts", source, "20 18 205 flag 8 33 21 11 10");
}

const LIBRARY: &str = r#"
import { open std::boxed, };

"""A page of the library."""
open struct Page {
    """Its bytes."""
    bytes: Array[u8, 70000],
    """Its number."""
    count: Int,
    """What it owns."""
    erg title: Buffer,
}

"""Says that a page ends."""
perform Drop for Page {
    """Prints the number."""
    verb drop(ins self: Page) { println(int: 500 + self.count); }
}

"""Makes a page."""
meta effect("allocation")
open verb make(erg count: Int) -> Result[Boxed[Page], BoxedError] {
    return box(value: dat Page { bytes: Array[u8, 70000](), count: count, title: Buffer[4], });
}

"""Counts a page."""
open verb count(abs page: Page) -> Int { return page.count; }

"""Ends a page."""
open verb end(dat page: Boxed[Page]) { println(int: page.count); }

"""Holds a value."""
open struct Holder[T] {
    """The value."""
    erg value: T,
    """A number."""
    n: Int,
}

"""Boxes a value in a holder."""
meta effect("allocation")
open verb hold[T](dat value: T, erg n: Int) -> Result[Boxed[Holder[T]], BoxedError] {
    return box(value: dat Holder[T] { value: value, n: n, });
}

"""Ends a value."""
open verb consume[T](dat value: T) {}
"#;

/// A box of a type of another module, and a generic verb of another module
/// that builds or ends one.
///
/// REQ-STD-0018, REQ-STD-0019, REQ-STD-0020
#[test]
fn a_box_crosses_modules_and_generic_verbs() {
    let main = r#"
import { pages, open std::boxed, };

struct Node { erg id: Int, }

perform Drop for Node {
    verb drop(ins self: Node) { println(int: self.id); }
}

struct Page { erg node: Node, n: Int, }

meta effect("allocation")
verb run() -> Result[Int, BoxedError] {
    erg page = pages::make(count: 3)?;
    println(int: pages::count(page: abs page));
    page.count = 8;
    erg other = pages::make(count: 4)?;
    pages::end(page: dat other);
    erg held = pages::hold[Node](value: dat Node { id: 70, }, n: 5)?;
    println(int: held.n);
    pages::consume[Boxed[pages::Page]](value: dat page);
    erg own = boxed::box(value: dat Page { node: Node { id: 80, }, n: 1, })?;
    pages::consume(value: dat own);
    println(string: "end");
    return Ok(0);
}
"#;
    let main = format!("{main}{MAIN}");
    let files = [
        ("src/main.act", main.as_str()),
        ("src/pages/pages.act", "\"\"\"Facade.\"\"\"\nopen library;\n"),
        ("src/pages/library.act", LIBRARY),
    ];
    assert_project_runs("modules", &files, "3 4 504 5 508 80 end 70");
}

/// A program that declares its own `Boxed` and `box` keeps them.
///
/// REQ-STD-0018
#[test]
fn a_program_keeps_its_own_boxed_and_box() {
    let main = r#"
struct Boxed[T] { erg value: T, n: Int, }
struct Pair { x: Int, y: Int, }

verb box[T](dat value: T) -> Boxed[T] { return Boxed[T] { value: value, n: 3, }; }

verb main() -> Int {
    erg pair = box(value: dat Pair { x: 1, y: 2, });
    erg all = Array[Boxed[Pair], 2]();
    all[1] = box(value: dat Pair { x: 4, y: 5, });
    println(int: pair.value.y + pair.n + all[1].value.x + all[0].n);
    return 0;
}
"#;
    assert_project_runs("own", &[("src/main.act", main)], "9");
}

/// The receiver tells a role method named `box` from the verb `box`.
///
/// REQ-STD-0018, REQ-TYPE-0041
#[test]
fn a_role_method_has_the_name_of_box() {
    let main = r#"import { open std::boxed, };
struct Stone { n: Int, }
role Weigh { verb box(abs self: Self) -> Int; }
perform Weigh for Stone { verb box(abs self: Stone) -> Int { return self.n + 100; } }
meta effect("allocation")
verb run() -> Result[Int, BoxedError] {
    erg held = box(value: dat Stone { n: 3, })?;
    erg stone = Stone { n: 1, };
    println(int: box(self: abs stone));
    return Ok(held.n);
}
meta effect("allocation")
verb main() -> Int {
    erg result = run();
    println(int: case dat result { Result.Ok(n) => n, Result.Err(_) => 98, });
    return 0;
}
"#;
    assert_project_runs("named", &[("src/main.act", main)], "101 3");
}

/// The value is larger than the stack of the program, so a frame slot of its
/// size would end it.
///
/// REQ-STD-0019
#[test]
fn a_boxed_value_never_occupies_a_frame() {
    let main = r#"
import { open std::boxed, };

struct Sheet { cells: Array[u8, 67108864], count: Int, inner: Inner, }
struct Inner { more: Array[Int, 1048576], n: Int, }

verb fill(ins sheet: Sheet) { sheet.cells[67108863] = 5; sheet.inner.more[1048575] = 6; }

verb look(abs sheet: Sheet) -> Int {
    return sheet.count + sheet.inner.n + (sheet.cells[67108863] as Int) + sheet.inner.more[1048575];
}

meta effect("allocation")
verb make() -> Result[Boxed[Sheet], BoxedError] {
    return box(value: dat Sheet {
        cells: Array[u8, 67108864](),
        count: 4,
        inner: Inner { more: Array[Int, 1048576](), n: 3, },
    });
}

meta effect("allocation")
verb run() -> Result[Int, BoxedError] {
    erg sheet = make()?;
    fill(sheet: ins sheet);
    println(int: look(sheet: abs sheet));
    erg array = box(value: dat Array[Int, 16777216]())?;
    array[16777215] = 2;
    println(int: array[16777215] + array[0]);
    return Ok(0);
}
"#;
    let main = format!("{main}{MAIN}");
    let mut ran = 0;
    for backend in support::backends() {
        let (root, binary) = build("frame", backend, &[("src/main.act", &main)]);
        let output = Command::new(&binary).output().expect("run the program");
        let _ = fs::remove_dir_all(&root);
        assert_eq!(String::from_utf8_lossy(&output.stdout), "18\n2\n", "{backend}");
        assert_eq!(output.status.code(), Some(0), "{backend}");
        ran += 1;
    }
    assert!(ran > 0, "no back end ran");
}

/// An owner that is taken out of a box that nothing holds, such as the result
/// of a call, leaves the rest of the contents and the block to end.
///
/// REQ-STD-0018, REQ-STD-0023, REQ-CLEAN-0090
#[test]
fn an_owner_taken_out_of_a_box_that_nothing_holds_frees_the_block() {
    let body = r#"
    erg page = make(count: 10)?;
    erg first = same(page: dat page).first;
    println(int: first.id + 100);
    erg other = make(count: 20)?;
    erg rest = same(page: dat other);
    abs last = ref rest.last;
    println(int: last.id + 100);
    erg third = make(count: 30)?;
    println(int: same(page: dat third).count + 100);
    println(int: 9);"#;
    let run = format!(
        "verb same(dat page: Boxed[Page]) -> Boxed[Page] {{ return page; }}\n\
         meta effect(\"allocation\")\nverb run() -> Result[Int, BoxedError] {{{body}\n    return Ok(0);\n}}\n"
    );
    assert_page_runs("taken", &run, "12 111 122 32 31 130 9 22 21 11");
}

/// Without a block `box` is an error, and every owner that was handed over
/// for a part of the value is released once, the last declared field first.
/// The value itself, and a literal or a variant written for a part of it, was
/// never built, so its drop contract does not run.
///
/// REQ-STD-0022
#[cfg(feature = "test-fault-injection")]
#[test]
fn box_without_a_block_releases_the_owners_handed_over() {
    let source = r#"
unsafe extern "C" verb actus_test_publication_fault(erg code: Int) -> Int;

struct Inner { erg node: Node, erg bytes: Buffer, erg own: Node, }
enum Choice { Both { left: Node, right: Node, }, Neither, }
struct Sheet {
    erg first: Node, pad: Array[u8, 70000], erg inner: Inner, erg maybe: Option[Node],
    erg page: Boxed[Page], erg choice: Choice, n: Int, erg last: Node,
}

perform Drop for Inner {
    verb drop(ins self: Inner) { println(string: "inner"); }
}

perform Drop for Sheet {
    verb drop(ins self: Sheet) { println(string: "sheet"); }
}

verb no_block() {
    erg code: Int = 12;
    erg set = actus_test_publication_fault(code: code);
    if set != 0 { println(string: "no fault injection"); }
}

meta effect("allocation")
verb sheet(dat node: Node, dat page: Boxed[Page]) -> Result[Int, BoxedError] {
    erg bytes = Buffer[9];
    erg held = Node { id: 7, };
    erg wrapped = Node { id: 8, };
    erg left = Node { id: 41, };
    erg right = Node { id: 42, };
    erg built = box(value: dat Sheet {
        last: Node { id: 1, }, first: node, pad: Array[u8, 70000](),
        inner: Inner { node: held, bytes: bytes, own: Node { id: 2, }, },
        maybe: Option[Node].Some(wrapped), page: page, n: 4,
        choice: Choice.Both(right: right, left: left),
    })?;
    return Ok(built.n);
}

meta effect("allocation")
verb run() -> Result[Int, BoxedError] {
    erg page = make(count: 10)?;
    no_block();
    erg failed = sheet(node: dat Node { id: 5, }, page: dat page);
    println(int: case dat failed { Result.Ok(n) => n, Result.Err(_) => -1, });
    erg again = make(count: 20)?;
    erg built = sheet(node: dat Node { id: 6, }, page: dat again)?;
    println(int: built);
    no_block();
    erg lost = make(count: 30);
    println(int: case dat lost { Result.Ok(_) => 0, Result.Err(_) => -2, });
    return Ok(0);
}
"#;
    let expected = "42 41 12 11 8 7 5 -1 \
        sheet 1 42 41 22 21 8 inner 2 7 6 4 -2";
    assert_page_runs("fault", source, expected);
}

/// A conditional value that is a part of the value of a box, behind the `?`
/// of the call, is made once, reaches the block, and is released once when
/// there is none.
///
/// REQ-STD-0019, REQ-STD-0022, REQ-CG-0011
#[cfg(feature = "test-fault-injection")]
#[test]
fn a_conditional_value_is_a_part_of_a_box() {
    let source = r#"
unsafe extern "C" verb actus_test_publication_fault(erg code: Int) -> Int;

struct Sheet {
    erg first: Node, pad: Array[u8, 70000], erg maybe: Option[Node], n: Int,
}

verb node(erg id: Int) -> Node { return Node { id: id, }; }

meta effect("allocation")
verb sheet(erg kind: Int) -> Result[Int, BoxedError] {
    erg built = box(value: dat Sheet {
        first: if kind == 1 { node(id: 1) } else { node(id: 2) },
        pad: Array[u8, 70000](),
        maybe: case kind { 1 => Option[Node].Some(node(id: 3)), _ => Option[Node].None, },
        n: if kind == 2 { 5 } else { kind + 10 },
    })?;
    return Ok(built.n);
}

meta effect("allocation")
verb run() -> Result[Int, BoxedError] {
    erg first = sheet(kind: 1)?;
    println(int: first);
    erg second = sheet(kind: 2)?;
    println(int: second);
    erg code = 12;
    erg set = actus_test_publication_fault(code: code);
    if set != 0 { println(string: "no fault injection"); }
    erg failed = sheet(kind: 1);
    println(int: case dat failed { Result.Ok(_) => 0, Result.Err(_) => -1, });
    return Ok(0);
}
"#;
    assert_page_runs("conditional", source, "3 1 11 2 5 3 1 -1");
}

/// A view in the value of a box observes its participant: `box` neither takes it over nor
/// releases it, with a block and without one, whatever the size of the participant.
///
/// REQ-STD-0022, REQ-CLEAN-0093
#[cfg(feature = "test-fault-injection")]
#[test]
fn a_box_does_not_release_what_its_views_observe() {
    let source = r#"
unsafe extern "C" verb actus_test_publication_fault(erg code: Int) -> Int;

struct Large { pad: Array[u8, 70000], n: Int, }
struct Full { pad: Array[u8, 70000], erg b: Buffer, n: Int, }
struct Small { n: Int, }
struct SeenLarge { abs it: Large, k: Int, }
struct SeenFull { abs it: Full, erg b: Buffer, }
struct SeenSmall { abs it: Small, k: Int, }
struct SeenArray { abs it: Array[u8, 70000], k: Int, }
struct Nested { erg seen: SeenLarge, erg own: Large, }
enum Choice { One(abs Large), None, }
struct SeenChoice { it: Choice, k: Int, }

verb large(erg n: Int) -> Large { return Large { pad: Array[u8, 70000](), n: n, }; }
verb no_block() {
    erg code: Int = 12;
    erg set = actus_test_publication_fault(code: code);
    if set != 0 { println(string: "no fault injection"); }
}

meta effect("allocation")
verb made(erg kind: Int) -> Result[Int, BoxedError] {
    erg l = large(n: 5);
    erg f = Full { pad: Array[u8, 70000](), b: Buffer[6], n: 6, };
    erg s = Small { n: 7, };
    if kind == 0 { erg b = box(value: dat SeenLarge { it: l, k: 1, })?; return Ok(b.it.n + l.n); }
    if kind == 1 { erg b = box(value: dat SeenFull { it: f, b: Buffer[2], })?; return Ok(b.it.n + f.n); }
    if kind == 2 { erg b = box(value: dat SeenSmall { it: s, k: 1, })?; return Ok(b.it.n + s.n); }
    if kind == 3 { erg b = box(value: dat SeenArray { it: Array[u8, 70000](), k: 1, })?; return Ok(b.k + b.it[9] as Int); }
    if kind == 4 { erg b = box(value: dat SeenLarge { it: Large { pad: Array[u8, 70000](), n: 8, }, k: 1, })?; return Ok(b.it.n); }
    if kind == 5 { erg b = box(value: dat SeenLarge { it: if s.n == 7 { l } else { large(n: 9) }, k: 1, })?; return Ok(b.it.n + l.n); }
    if kind == 6 {
        erg b = box(value: dat SeenChoice { it: Choice.One(l), k: 1, })?;
        return Ok(case abs b.it { Choice.One(x) => x.n + l.n, Choice.None => 0, });
    }
    erg b = box(value: dat Nested { seen: SeenLarge { it: l, k: 1, }, own: large(n: 4), })?;
    return Ok(b.seen.it.n + b.own.n + l.n);
}

meta effect("allocation")
verb told(erg kind: Int) -> Int {
    erg one = made(kind: kind);
    return case dat one { Result.Ok(n) => n, Result.Err(_) => -1, };
}

meta effect("allocation")
verb run() -> Result[Int, BoxedError] {
    for erg kind in 0..8 {
        println(int: told(kind: kind));
        no_block();
        println(int: told(kind: kind));
    }
    return Ok(0);
}
"#;
    assert_page_runs("observed", source, "10 -1 12 -1 14 -1 1 -1 8 -1 10 -1 10 -1 14 -1");
}

/// A struct in a box holds an enum that stores no payload, a `Result[Void, Void]` among them,
/// as its discriminant: the field is observed, written again and observed in place.
///
/// REQ-CG-0056
#[test]
fn a_box_holds_an_enum_that_stores_no_payload() {
    let main = r#"import { open std::boxed, };
enum Flag { On(Void), Off, }
struct Holder { outcome: Result[Void, Void], flag: Flag, bytes: Array[u8, 70000], }
meta effect("allocation")
verb run() -> Result[Int, BoxedError] {
    erg holder = box(value: dat Holder {
        outcome: Result[Void, Void].Ok(),
        flag: Flag.On(),
        bytes: Array[u8, 70000](),
    })?;
    erg first: Int = case abs holder.outcome { Result.Ok() => 10, Result.Err() => 20, };
    holder.outcome = Result[Void, Void].Err();
    erg second: Int = case abs holder.outcome { Result.Ok() => 100, Result.Err() => 200, };
    erg third: Int = case abs holder.flag { Flag.On() => 1000, Flag.Off => 2000, };
    holder.flag = Flag.Off;
    erg fourth: Int = case abs holder.flag { Flag.On() => 10000, Flag.Off => 20000, };
    println(int: first + second + third + fourth);
    return Ok(0);
}
"#;
    let main = format!("{main}{MAIN}");
    assert_project_runs("void-payload", &[("src/main.act", &main)], "21210");
}
