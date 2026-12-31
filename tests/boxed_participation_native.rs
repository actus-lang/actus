//! How a box and its contents take part in an action (ADR-0147): in loops,
//! generic verbs, role calls and `dynamic` objects, in returns, and in other
//! modules. Every program runs on every back end, under valgrind when it is
//! installed.
#![cfg(unix)]

#[path = "boxed/support.rs"]
mod support;

use support::{MAIN, PAGE, assert_page_runs, assert_project_runs, assert_run_prints, check_errors};

/// A `for` loop over a box of an array runs over the index space of the
/// array, from a local, a parameter and a field.
///
/// REQ-STD-0020
#[test]
fn a_loop_over_a_box_of_an_array_runs_over_its_index_space() {
    let source = r#"
struct Holder { erg cells: Boxed[Array[Int, 4]], n: Int, }

verb sum(abs cells: Boxed[Array[Int, 4]]) -> Int {
    erg total = 0;
    for erg i in cells { total += cells[i]; }
    return total;
}

meta effect("allocation")
verb run() -> Result[Int, BoxedError] {
    erg cells = box(value: dat Array[Int, 4]())?;
    for erg i in cells { cells[i] = i + 1; }
    println(int: sum(cells: abs cells));
    erg holder = Holder { cells: cells, n: 0, };
    for erg i in holder.cells { holder.n += holder.cells[i] * 2; }
    println(int: holder.n);
    return Ok(0);
}
"#;
    assert_page_runs("loop", source, "10 20");
}

/// A generic verb that observes or borrows a value of a type with type
/// parameters takes the contents of a box, and a bare type parameter takes
/// the box.
///
/// REQ-STD-0020
#[test]
fn a_generic_verb_takes_the_contents_of_a_box() {
    let source = r#"
struct Store[T] { erg value: T, n: Int, }

verb number[T](abs store: Store[T]) -> Int { return store.n; }
verb raise[T](ins store: Store[T], erg by: Int) { store.n += by; }
verb both[T](abs left: Store[T], abs right: Store[T]) -> Int { return left.n * 10 + right.n; }
verb first[N: Usize](abs cells: Array[Int, N]) -> Int { return cells[0]; }
verb held[T](abs store: Store[T]) -> abs T { return ref store.value; }
verb same[T](abs value: T) -> Int { return 7; }

meta effect("allocation")
verb keep[U](dat value: U, erg n: Int) -> Result[Boxed[Store[U]], BoxedError] {
    return box(value: dat Store[U] { value: value, n: n, });
}
meta effect("allocation")
verb cells[N: Usize]() -> Result[Boxed[Array[Int, N]], BoxedError] {
    return box(value: dat Array[Int, N]());
}
verb opened[T](dat store: Boxed[Store[T]]) -> T { return store.value; }

meta effect("allocation")
verb run() -> Result[Int, BoxedError] {
    erg store = keep(value: dat Node { id: 5, }, n: 2)?;
    raise(store: ins store, by: 1);
    println(int: number(store: abs store));
    erg other = Store[Node] { value: Node { id: 6, }, n: 4, };
    println(int: both(left: abs store, right: abs other));
    abs node = ref held(store: abs store);
    println(int: node.id + same(value: abs store));
    erg array = cells[5]()?;
    array[0] = 8;
    println(int: first(cells: abs array));
    erg page = make(count: 10)?;
    erg inner = keep(value: dat page, n: 1)?;
    println(int: inner.value.count);
    erg back = opened(store: dat inner);
    println(int: look(page: abs back));
    return Ok(0);
}
"#;
    assert_page_runs("generic", source, "3 34 12 8 10 10 12 11 6 5");
}

/// The contents of a box are the receiver of a role method that observes or
/// borrows, also of a generic verb that the role bounds.
///
/// REQ-STD-0020
#[test]
fn the_contents_of_a_box_perform_their_roles() {
    let source = r#"
role Weigh { verb weigh(abs self: Self) -> Int; }
role Grow { verb grow(ins self: Self); }
perform Weigh for Page { verb weigh(abs self: Page) -> Int { return self.count; } }
perform Grow for Page { verb grow(ins self: Page) { self.count += 1; } }

verb heavier[T: Weigh](abs left: T, abs right: T) -> Int {
    return weigh(self: abs left) * 100 + weigh(self: abs right);
}
verb raise[T: Grow](ins value: T) { grow(self: ins value); grow(self: ins value); }

meta effect("allocation")
verb run() -> Result[Int, BoxedError] {
    erg a = make(count: 10)?;
    erg b = make(count: 20)?;
    grow(self: ins a);
    raise(value: ins b);
    println(int: weigh(self: abs a));
    println(int: heavier(left: abs a, right: abs b));
    println(int: heavier[Boxed[Page]](left: abs b, right: abs a));
    return Ok(0);
}
"#;
    assert_page_runs("roles", source, "11 1122 2211 22 21 12 11");
}

/// A box is given as an `abs dynamic` object of a role that it performs or
/// that its contents perform.
///
/// REQ-STD-0020, REQ-CG-0012
#[test]
fn a_box_is_a_dynamic_object_of_its_roles_and_of_its_contents() {
    let source = r#"
role Weigh { verb weigh(abs self: Self) -> Int; verb kind(abs self: Self) -> Int; }
struct Stone { n: Int, }
perform Weigh for Page {
    verb weigh(abs self: Page) -> Int { return self.count; }
    verb kind(abs self: Page) -> Int { return 1; }
}
perform Weigh for Stone {
    verb weigh(abs self: Stone) -> Int { return self.n; }
    verb kind(abs self: Stone) -> Int { return 2; }
}
perform Weigh for Boxed[Stone] {
    verb weigh(abs self: Boxed[Stone]) -> Int { return self.n + 100; }
    verb kind(abs self: Boxed[Stone]) -> Int { return 3; }
}
perform Weigh for Buffer {
    verb weigh(abs self: Buffer) -> Int { return buffer_length(buffer: abs self); }
    verb kind(abs self: Buffer) -> Int { return 4; }
}
verb read(abs thing: dynamic Weigh) -> Int {
    return weigh(self: abs thing) * 10 + kind(self: abs thing);
}

meta effect("allocation")
verb run() -> Result[Int, BoxedError] {
    erg page = make(count: 10)?;
    erg stone = Stone { n: 5, };
    erg boxed = box(value: dat Stone { n: 6, })?;
    erg bytes = Buffer[7];
    println(int: read(thing: abs page));
    println(int: read(thing: abs stone));
    println(int: read(thing: abs boxed));
    println(int: read(thing: abs bytes));
    return Ok(0);
}
"#;
    assert_page_runs("dynamic", source, "101 52 1063 74 12 11");
}

/// A field that leaves a box with a `return` is copied out before the block
/// is freed.
///
/// REQ-STD-0023
#[test]
fn a_field_returned_from_a_box_outlives_its_block() {
    let source = r#"
struct Full {
    pad: Array[u8, 66000],
    erg one: Option[Node],
    erg many: Array[Option[Node], 2],
    erg result: Result[Buffer, Int],
    erg inner: Boxed[Page],
}

verb node(dat page: Boxed[Page]) -> Node { return page.first; }
verb either(dat page: Boxed[Page], erg first: Bool) -> Node {
    return if first { page.first } else { Node { id: 70, } };
}
verb one(dat full: Boxed[Full]) -> Option[Node] { return full.one; }
verb many(dat full: Boxed[Full]) -> Array[Option[Node], 2] { return full.many; }
verb result(dat full: Boxed[Full]) -> Result[Buffer, Int] { return full.result; }
verb inner(dat full: Boxed[Full]) -> Boxed[Page] { return full.inner; }
verb id(abs node: Option[Node]) -> Int {
    return case abs node { Option.Some(n) => n.id, Option.None => -1, };
}

meta effect("allocation")
verb full(erg n: Int) -> Result[Boxed[Full], BoxedError] {
    erg page = make(count: n * 100)?;
    erg many = Array[Option[Node], 2]();
    many[1] = Option[Node].Some(Node { id: n, });
    return box(value: dat Full {
        pad: Array[u8, 66000](), one: Option[Node].Some(Node { id: n + 1, }), many: many,
        result: Result[Buffer, Int].Ok(Buffer[9]), inner: page,
    });
}

meta effect("allocation")
verb run() -> Result[Int, BoxedError] {
    erg page = make(count: 10)?;
    erg a = node(page: dat page);
    println(int: a.id);
    erg other = make(count: 20)?;
    erg b = either(page: dat other, first: true);
    println(int: b.id);
    erg first = full(n: 1)?;
    erg c = one(full: dat first);
    println(int: id(node: abs c));
    erg second = full(n: 2)?;
    erg d = many(full: dat second);
    println(int: id(node: abs d[1]));
    erg third = full(n: 3)?;
    erg e = result(full: dat third);
    println(int: case abs e { Result.Ok(bytes) => buffer_length(buffer: abs bytes), Result.Err(n) => n, });
    erg fourth = full(n: 4)?;
    erg f = inner(full: dat fourth);
    println(int: f.count);
    return Ok(0);
}
"#;
    let expected = "12 11 22 21 102 101 1 2 202 201 3 2 302 301 3 4 9 4 5 400 402 401 2 2 21 11";
    assert_page_runs("returned", source, expected);
}

/// A field that moved out of a box to a binding stays when the box is
/// released, replaced or dropped.
///
/// REQ-STD-0023
#[test]
fn a_field_moved_out_of_a_box_outlives_its_block() {
    assert_run_prints(
        "moved",
        "    erg page = make(count: 10)?;
    erg a = page.first;
    drop(page);
    println(int: a.id);
    erg other = make(count: 20)?;
    erg b = Node { id: 60, };
    {
        erg inner = make(count: 30)?;
        b = inner.last;
    }
    println(int: b.id);
    erg c = if other.count == 20 { other.first } else { other.first };
    erg next = make(count: 40)?;
    other = next;
    println(int: c.id);",
        "12 11 60 31 32 22 21 21 32 42 41 11",
    );
}

/// The parts of a value are followed to any depth.
///
/// REQ-STD-0018, REQ-STD-0021
#[test]
fn a_box_is_released_however_deep_it_is_held() {
    let mut source = String::from("struct L0 { erg page: Boxed[Page], }\n");
    for level in 1..=12 {
        source.push_str(&format!("struct L{level} {{ erg held: L{}, }}\n", level - 1));
    }
    source.push_str(
        "verb take(dat held: L12) -> Int { return 4; }\n\
         meta effect(\"allocation\")\nverb run() -> Result[Int, BoxedError] {\n    \
         erg page = make(count: 10)?;\n    erg l0 = L0 { page: page, };\n",
    );
    for level in 1..=12 {
        source.push_str(&format!("    erg l{level} = L{level} {{ held: l{}, }};\n", level - 1));
    }
    source.push_str("    println(int: take(held: dat l12));\n    return Ok(0);\n}\n");
    assert_page_runs("deep", &source, "12 11 4");
}

const LIBRARY: &str = r#"
import { open std::boxed, };

"""A page that owns a secret."""
open struct Page {
    """Its number."""
    count: Int,
    """What it owns."""
    erg secret: Boxed[Secret],
}

"""A secret."""
open struct Secret {
    """Its number."""
    n: Int,
    """Its bytes."""
    pad: Array[u8, 70000],
}

"""What has a weight."""
open role Weigh {
    """The weight."""
    verb weigh(abs self: Self) -> Int;
}

"""A page weighs its numbers."""
open perform Weigh for Page {
    """The sum of the numbers."""
    verb weigh(abs self: Page) -> Int { return self.count + self.secret.n; }
}

"""Makes a page in a block."""
meta effect("allocation")
open verb make(erg n: Int) -> Result[Boxed[Page], BoxedError] {
    erg secret = box(value: dat Secret { n: n, pad: Array[u8, 70000](), })?;
    return box(value: dat Page { count: n, secret: secret, });
}

"""Reads a weight through the role."""
open verb read(abs thing: dynamic Weigh) -> Int { return weigh(self: abs thing); }

"""Doubles a weight."""
open verb twice[T: Weigh](abs thing: T) -> Int { return weigh(self: abs thing) * 2; }

"""Counts the free places of a new array."""
open verb free[T]() -> Int { return count[Option[T]](); }

verb count[U]() -> Int { erg places = Array[U, 3](); return 3; }

"""Makes an array."""
open verb zeroed[T]() -> Int { return count[T](); }
"#;

/// The contents of a box take part in the verbs and roles of another module,
/// and an alias of `std::boxed` names the same verb.
///
/// REQ-STD-0020, REQ-TYPE-0043
#[test]
fn a_box_takes_part_in_the_verbs_of_another_module() {
    let main = r#"
import { pages, std::boxed as blocks, open std::boxed, };

struct Own { erg page: Boxed[pages::Page], pad: Array[u8, 70000], }

meta effect("allocation")
verb run() -> Result[Int, BoxedError] {
    erg page = pages::make(n: 4)?;
    println(int: pages::read(thing: abs page));
    println(int: pages::twice(thing: abs page));
    erg own = blocks::box(value: dat Own { page: page, pad: Array[u8, 70000](), })?;
    println(int: pages::read(thing: abs own.page));
    println(int: pages::free[Boxed[Own]]());
    return Ok(0);
}
"#;
    let main = format!("{main}{MAIN}");
    let files = [
        ("src/main.act", main.as_str()),
        ("src/pages/pages.act", "\"\"\"Facade.\"\"\"\nopen library;\n"),
        ("src/pages/library.act", LIBRARY),
    ];
    assert_project_runs("shared", &files, "8 16 8 3");
}

/// A generic verb of another module that zeroes its type parameter is
/// rejected where the call gives it a box.
///
/// REQ-STD-0021
#[test]
fn a_generic_verb_of_another_module_does_not_zero_a_box() {
    let main = r#"
import { pages, open std::boxed, };

verb main() -> Int { return pages::zeroed[Boxed[pages::Page]](); }
"#;
    let files = [
        ("src/main.act", main),
        ("src/pages/pages.act", "\"\"\"Facade.\"\"\"\nopen library;\n"),
        ("src/pages/library.act", LIBRARY),
    ];
    let errors = support::check_errors("zeroed", &files);
    assert!(errors.contains("src/main.act: error[E1166] at 4:43"), "{errors}");
    assert!(errors.contains("`pages::zeroed`"), "{errors}");
    assert!(errors.contains("`T`"), "{errors}");
    assert!(errors.contains("`Boxed[Page]`"), "{errors}");
}

/// A C function takes a box as one pointer: the block for `abs` and `dat`,
/// and the address of the place that holds it for `ins`.
///
/// REQ-STD-0018, REQ-STD-0020
#[test]
fn a_c_function_takes_a_box_as_one_pointer() {
    let c = "#include <stddef.h>\n#include <stdint.h>\n\
        void actus_boxed_drop(void *block, size_t size, size_t alignment);\n\
        int32_t fixture_count(const int32_t *page) { return page[0] + page[1]; }\n\
        int32_t fixture_bump(int32_t **page) { return ++(*page)[0]; }\n\
        int32_t fixture_end(int32_t *page) {\n\
            int32_t last = page[1];\n\
            actus_boxed_drop(page, 8, 4);\n\
            return last;\n\
        }\n";
    let main = r#"
import { open std::boxed, };

struct Pair { count: Int, last: Int, }

unsafe extern "C" verb fixture_count(abs pair: Boxed[Pair]) -> Int;
unsafe extern "C" verb fixture_bump(ins pair: Boxed[Pair]) -> Int;
unsafe extern "C" verb fixture_end(dat pair: Boxed[Pair]) -> Int;

meta effect("allocation")
verb run() -> Result[Int, BoxedError] {
    erg pair = box(value: dat Pair { count: 4, last: 30, })?;
    println(int: fixture_count(pair: abs pair));
    println(int: fixture_bump(pair: ins pair));
    println(int: pair.count);
    println(int: fixture_end(pair: dat pair));
    return Ok(0);
}
"#;
    let main = format!("{main}{MAIN}");
    let files = [("src/main.act", main.as_str()), ("fixture.c", c)];
    support::assert_project_runs_with("c", &files, "fixture", "34 5 5 30");
}

/// A pattern that takes a box over without a name ends it, as one that takes
/// any other owner over does, whatever holds the box.
///
/// REQ-STD-0018, REQ-CLEAN-0001
#[test]
fn a_box_that_a_pattern_does_not_name_is_released() {
    let source = r#"
struct Shelf { erg page: Boxed[Page], n: Int, }
enum Place { Held(Boxed[Page], Int), Named { page: Boxed[Page], shelf: Shelf, n: Int, }, Free, }

verb result(dat made: Result[Boxed[Page], BoxedError]) -> Int {
    return case dat made { Result.Ok(_) => 1, Result.Err(_) => 2, };
}
verb option(dat page: Option[Boxed[Page]], erg n: Int) -> Int {
    return case dat page {
        Option.Some(held) if held.count == n => 3,
        Option.Some(_) => 4,
        Option.None => 5,
    };
}
verb any[T](dat value: Option[T]) -> Int {
    return case dat value { Option.Some(_) => 6, Option.None => 7, };
}
verb seat(dat at: Place) -> Int {
    return case dat at {
        Place.Held(_, n) => n,
        Place.Named { page: _, shelf: kept, n: n } => n + kept.n,
        Place.Free => 0,
    };
}

meta effect("allocation")
verb run() -> Result[Int, BoxedError] {
    println(int: result(made: dat make(count: 0)));
    erg a = make(count: 10)?;
    println(int: option(page: dat Option[Boxed[Page]].Some(a), n: 10));
    erg b = make(count: 20)?;
    println(int: option(page: dat Option[Boxed[Page]].Some(b), n: 10));
    erg c = make(count: 30)?;
    println(int: any(value: dat Option[Boxed[Page]].Some(c)));
    erg d = make(count: 40)?;
    println(int: seat(at: dat Place.Held(d, 8)));
    erg e = make(count: 50)?;
    erg f = make(count: 60)?;
    println(int: seat(at: dat Place.Named(page: e, shelf: Shelf { page: f, n: 1, }, n: 8)));
    return Ok(0);
}
"#;
    assert_page_runs("unnamed", source, "2 1 1 12 11 3 22 21 4 32 31 6 42 41 8 52 51 62 61 9");
}

/// A box of a scalar, which only a C function makes, lends the scalar: an
/// `abs` parameter takes its value and an `ins` parameter its place.
///
/// REQ-STD-0020
#[test]
fn a_box_of_a_scalar_lends_the_scalar() {
    let c = "#include <stdint.h>\n#include <stdlib.h>\n\
        int32_t *fixture_number(void) {\n\
            int32_t *block = calloc(1, 4);\n\
            *block = 7;\n\
            return block;\n\
        }\n";
    let main = r#"
import { open std::boxed, };

unsafe extern "C" verb fixture_number() -> Boxed[Int];

verb next(abs number: Int) -> Int { return number + 1; }
verb raise(ins number: Int) { number += 5; }

verb main() -> Int {
    erg number = fixture_number();
    println(int: next(number: abs number));
    raise(number: ins number);
    println(int: next(number: abs number));
    return 0;
}
"#;
    let files = [("src/main.act", main), ("fixture.c", c)];
    support::assert_project_runs_with("scalar", &files, "fixture", "8 13");
}

/// A box that a loop replaces with the payload of a `?`, as a whole binding
/// and as a field, is released once, also when the `?` leaves the verb.
///
/// BUG-0272, BUG-0273, REQ-CLEAN-0088, REQ-CG-0023
#[test]
fn a_loop_replaces_a_box_with_the_payload_of_a_try() {
    let source = r#"
struct Shelf { erg page: Boxed[Page], n: Int, }

meta effect("allocation")
verb attempt(erg count: Int, erg bad: Int) -> Result[Boxed[Page], BoxedError] {
    if count == bad { return Err(BoxedError.AllocationFailure); }
    return make(count: count);
}

meta effect("allocation")
verb turn(erg bad: Int) -> Result[Int, BoxedError] {
    erg page = attempt(count: 100, bad: bad)?;
    for erg i: Int in 1..4 {
        page = attempt(count: i * 10, bad: bad)?;
        if i == 2 { continue; }
        println(int: page.count + 1000);
    }
    erg shelf = Shelf { page: page, n: 1, };
    loop {
        shelf.page = attempt(count: 40 + shelf.n, bad: bad)?;
        shelf.n += 1;
        if shelf.n == 3 { break; }
    }
    return Ok(shelf.page.count + 2000);
}

meta effect("allocation")
verb run() -> Result[Int, BoxedError] {
    for erg bad: Int in 0..2 {
        erg end = turn(bad: bad * 20);
        println(int: case dat end { Result.Ok(n) => n, Result.Err(_) => 98, });
    }
    return Ok(0);
}
"#;
    assert_page_runs(
        "try-loop",
        source,
        "102 101 1010 12 11 22 21 1030 32 31 43 42 44 43 2042 102 101 1010 12 11 98",
    );
}

/// A verb that gives an optional box, or a struct that holds one, lent with
/// `ins` a new value ends the box it held.
///
/// BUG-0274, REQ-CLEAN-0089
#[test]
fn a_lent_owner_of_a_box_ends_its_old_box() {
    let source = r#"
struct Shelf { erg page: Boxed[Page], n: Int, }

meta effect("allocation")
verb renew(ins shelf: Shelf, ins spare: Option[Boxed[Page]]) -> Result[Int, BoxedError] {
    shelf = Shelf { page: make(count: 20)?, n: shelf.n + 1, };
    spare = Option[Boxed[Page]].Some(make(count: 30)?);
    return Ok(shelf.n);
}

meta effect("allocation")
verb run() -> Result[Int, BoxedError] {
    erg shelf = Shelf { page: make(count: 0)?, n: 1, };
    erg spare = Option[Boxed[Page]].Some(make(count: 10)?);
    erg count = renew(shelf: ins shelf, spare: ins spare)?;
    println(int: count + 1000);
    println(int: shelf.page.count);
    return Ok(0);
}
"#;
    assert_page_runs("loan", source, "2 1 12 11 1002 20 32 31 22 21");
}

/// BUG-0275, REQ-TYPE-0034, REQ-STD-0021
#[test]
fn a_binding_is_not_a_box_of_a_view() {
    let main = format!(
        "import {{ open std::boxed, }};\n{PAGE}\nmeta effect(\"allocation\")\n\
         verb run() -> Result[Int, BoxedError] {{\n    \
         erg page: Boxed[abs Page] = make(count: 1)?;\n    return Ok(page.count);\n}}\n{MAIN}"
    );
    let errors = check_errors("view", &[("src/main.act", main.as_str())]);
    assert!(errors.contains("error[E1165]"), "{errors}");
}

/// A box, and a struct that holds one, are placed in an arena: the box goes
/// with the value and is released once.
///
/// BUG-0280, REQ-OWN-0092, REQ-STD-0020
#[test]
fn a_box_is_placed_in_an_arena() {
    let source = r#"
struct Shelf { erg page: Boxed[Page], erg spare: Option[Boxed[Page]], n: Int, }

meta effect("allocation")
verb run() -> Result[Int, BoxedError] {
    erg arena = Arena[256]();
    erg page = make(count: 0)?;
    erg at = place(arena: ins arena, value: dat page);
    at.count += 5;
    fill(page: ins at);
    println(int: look(page: abs at));
    erg shelf = Shelf {
        page: make(count: 10)?, spare: Option[Boxed[Page]].Some(make(count: 20)?), n: 1,
    };
    erg kept = place(arena: ins arena, value: dat shelf);
    kept.page = make(count: 30)?;
    kept.spare = Option[Boxed[Page]].None;
    println(int: kept.page.count);
    return Ok(0);
}
"#;
    assert_page_runs("arena", source, "13 12 11 22 21 30 32 31 2 1");
}

/// An arena in the contents of a box is lent to a placement by its path, from
/// a local box, a box in a field and a box that the verb was lent.
///
/// REQ-STD-0020, REQ-OWN-0081
#[test]
fn an_arena_inside_a_box_places_a_value() {
    let source = r#"
struct Hold { erg arena: Arena[256], n: Int, }
struct Outer { erg hold: Boxed[Hold], n: Int, }

verb lent(ins hold: Boxed[Hold]) -> Int {
    erg placed = place(arena: ins hold.arena, value: dat Node { id: 60, });
    return placed.id;
}

meta effect("allocation")
verb run() -> Result[Int, BoxedError] {
    erg hold = box(value: dat Hold { arena: Arena[256](), n: 2, })?;
    erg first = place(arena: ins hold.arena, value: dat Node { id: 70, });
    println(int: first.id);
    drop(first);
    erg outer = Outer { hold: hold, n: 1, };
    erg second = place(arena: ins outer.hold.arena, value: dat Node { id: 80, });
    println(int: second.id);
    drop(second);
    println(int: lent(hold: ins outer.hold));
    return Ok(0);
}
"#;
    assert_page_runs("arena", source, "70 70 80 80 60 60");
}

/// The types that a program and a module declare with the name of the standard owner are types of
/// their own: each is used by its fields, also beside a box that a module returns.
///
/// REQ-STD-0018, REQ-TYPE-0026
#[test]
fn a_type_named_like_the_standard_owner_stands_beside_it() {
    let pages = r#"import { open std::boxed, };
"""A page."""
open struct Page { """Its number.""" n: Int, erg t: Buffer, }
perform Drop for Page { verb drop(ins self: Page) { println(int: 0 - self.n); } }
meta effect("allocation")
verb filled(erg n: Int) -> Result[Boxed[Page], BoxedError] {
    return box(value: dat Page { n: n, t: Buffer[3], });
}
"""A page in a block."""
meta effect("allocation")
open verb page(erg n: Int) -> Boxed[Page] {
    loop {
        erg made = filled(n: n);
        case dat made { Result.Ok(v) => { return v; }, Result.Err(_) => {}, };
    }
}
"#;
    let widths = r#""""Another owner."""
open struct Boxed { """Its width.""" w: Int, }
"""The width of one."""
open verb width() -> Int { erg b = Boxed { w: 4, }; return b.w; }
"#;
    let main = r#"import { m, n, open std::boxed, };
struct Boxed[T] { erg v: T, erg t: Buffer, }
perform Drop for Boxed[Int] { verb drop(ins self: Boxed[Int]) { println(int: self.v); } }
enum Held[T] { Plain(T), In(Boxed[T]), }
verb made[T](dat v: T) -> Boxed[T] { return Boxed[T] { v: v, t: Buffer[2], }; }
verb seen(abs b: Boxed[Int]) -> Int { return b.v + 100; }
meta effect("allocation")
verb main() -> Int {
    erg b = made[Int](v: 3);
    println(int: seen(b: abs b) + m::width());
    erg h = Held[Int].In(b);
    println(int: case abs h { Held.Plain(n) => n, Held.In(x) => x.v * 10, });
    erg p = n::page(n: 8);
    println(int: p.n);
    erg o = m::Boxed { w: 7, };
    println(int: o.w);
    return 0;
}
"#;
    let files = [("src/main.act", main), ("src/m/m.act", widths), ("src/n/n.act", pages)];
    assert_project_runs("own-type", &files, "107 30 8 7 -8 3");
    let mixed = "import { n, };\nstruct Boxed { n: Int, }\nmeta effect(\"allocation\")\n\
        verb main() -> Int { erg b: Boxed = n::page(n: 2); return 0; }\n";
    let errors = check_errors("own-type", &[("src/main.act", mixed), ("src/n/n.act", pages)]);
    assert!(
        errors.contains("error[E1027]") && errors.contains("expected `Boxed`, found `Boxed[Page]`"),
        "{errors}"
    );
}

/// A verb that replaces a whole box runs before the action that an earlier
/// argument names the box for: the action sees the new contents, and never
/// the block that the replacement released. So does an assignment to a field
/// of the contents.
///
/// REQ-CG-0039
#[test]
fn a_box_that_a_later_part_replaces_takes_part_with_its_new_contents() {
    const VERBS: &str = r#"import { open std::boxed, };
struct N { erg b: Buffer, n: Int, }
struct H { erg x: Boxed[N], k: Int, }
meta effect("allocation")
verb made(erg n: Int) -> Boxed[N] {
    loop {
        erg r = box(value: dat N { b: Buffer[3], n: n, });
        case dat r { Result.Ok(v) => { return v; }, Result.Err(e) => { }, };
    }
}
meta effect("allocation")
verb swap(ins b: Boxed[N]) -> Int { b = made(n: 7); return 1; }
meta effect("allocation")
verb swap_held(ins h: H) -> Int { h.x = made(n: 8); return 2; }
verb look(abs p: N, erg n: Int) -> Int { return p.n * 100 + n; }
verb eat(dat p: Boxed[N], erg n: Int) -> Int { return p.n * 100 + n; }
"#;
    for (label, body, expected) in [
        ("observed", "erg b = made(n: 3); println(int: look(p: abs b, n: swap(b: ins b)));", "701"),
        ("handed", "erg b = made(n: 3); println(int: eat(p: dat b, n: swap(b: ins b)));", "701"),
        (
            "held",
            "erg h = H { x: made(n: 3), k: 1, }; println(int: look(p: abs h.x, n: swap_held(h: ins h)));",
            "802",
        ),
        (
            "assigned",
            "erg h = H { x: made(n: 3), k: 1, }; h.x.n = swap_held(h: ins h); println(int: h.x.n);",
            "2",
        ),
        (
            "added",
            "erg h = H { x: made(n: 3), k: 1, }; h.x.n += swap_held(h: ins h); println(int: h.x.n);",
            "5",
        ),
    ] {
        let main = format!(
            "{VERBS}meta effect(\"allocation\")\nverb main() -> Int {{ {body} return 0; }}\n"
        );
        assert_project_runs(&format!("replaced-{label}"), &[("src/main.act", &main)], expected);
    }
}

/// A conditional that chooses one of two boxes is viewed as the contents of the one that it
/// chooses.
///
/// REQ-STD-0020, REQ-VIEW-0109, REQ-CG-0036
#[test]
fn a_choice_of_two_boxes_takes_part_with_the_contents_of_one() {
    let main = r#"import { open std::boxed, };
struct Sum { count: Int, erg t: Buffer, }
perform Drop for Sum { verb drop(ins self: Sum) { println(int: 0 - self.count); } }
verb seen(abs s: Sum) -> Int { return s.count; }
verb bump(ins s: Sum) { s.count += 10; }
meta effect("allocation")
verb choose(erg k: Int) -> Result[Int, BoxedError] {
    erg a = box(value: dat Sum { count: 4, t: Buffer[1], })?;
    erg b = box(value: dat Sum { count: 5, t: Buffer[1], })?;
    println(int: (case k { 1 => a, _ => b, }).count);
    { abs w: Sum = ref if k == 1 { a } else { b }; println(int: w.count + seen(s: abs w)); }
    { abs w: Sum = ref case k { 1 => a, _ => b, }; println(int: w.count); }
    { abs w = ref if k == 1 { a } else { b }; println(int: w.count); }
    if k == 1 { bump(s: ins a); } else { bump(s: ins b); }
    return Ok(a.count);
}
meta effect("allocation")
verb main() -> Int {
    erg one = choose(k: 1);
    println(int: case dat one { Result.Ok(n) => n, Result.Err(_) => 9, });
    erg two = choose(k: 2);
    println(int: case dat two { Result.Ok(n) => n, Result.Err(_) => 9, });
    return 0;
}
"#;
    assert_project_runs("choice", &[("src/main.act", main)], "4 8 4 4 -5 -14 14 5 10 5 5 -15 -4 4");
}

/// A conditional inside a conditional that chooses one of two boxes hands the box over, and a
/// place of the type of the contents views the contents of the box that was chosen.
///
/// REQ-STD-0020, REQ-CG-0054
#[test]
fn a_nested_choice_of_two_boxes_takes_part_with_the_contents_of_one() {
    let main = r#"import { open std::boxed, };
struct Sum { count: Int, erg t: Buffer, }
perform Drop for Sum { verb drop(ins self: Sum) { println(int: 0 - self.count); } }
meta effect("allocation")
verb choose(erg k: Int) -> Result[Int, BoxedError] {
    erg a = box(value: dat Sum { count: 4, t: Buffer[1], })?;
    erg b = box(value: dat Sum { count: 5, t: Buffer[1], })?;
    { abs w: Sum = ref if k == 1 { case k { 1 => a, _ => b, } } else { b }; println(int: w.count); }
    { abs w: Sum = ref case k { 1 => case k { 2 => b, _ => a, }, _ => b, }; println(int: w.count); }
    { abs w: Sum = ref case k { 1 => if k == 2 { a } else { b }, _ => a, }; println(int: w.count); }
    return Ok(2);
}
meta effect("allocation")
verb main() -> Int {
    erg one = choose(k: 1);
    println(int: case dat one { Result.Ok(n) => n, Result.Err(_) => 9, });
    erg two = choose(k: 2);
    println(int: case dat two { Result.Ok(n) => n, Result.Err(_) => 9, });
    return 0;
}
"#;
    assert_project_runs("nested-choice", &[("src/main.act", main)], "4 4 5 -5 -4 2 5 5 4 -5 -4 2");
}

/// The contents of a box are no dynamic object when they are a scalar.
///
/// REQ-TYPE-0049
#[test]
fn a_box_of_a_scalar_is_no_dynamic_object() {
    let main = "import { open std::boxed, };
unsafe extern \"C\" verb fixture_number() -> Boxed[Int];
role Count { verb count(abs self: Self) -> Int; }
perform Count for Int { verb count(abs self: Int) -> Int { return self; } }
verb total(abs of: dynamic Count) -> Int { return count(self: abs of); }
verb main() -> Int { erg n = fixture_number(); return total(of: abs n); }
";
    let errors = check_errors("scalar-object", &[("src/main.act", main)]);
    assert!(errors.contains("error[E1147] at 6:"), "{errors}");
}

/// A field of a box that was moved out is owned again when it is given a value.
///
/// REQ-CLEAN-0038, REQ-STD-0020
#[test]
fn a_field_of_a_box_in_a_box_is_owned_again() {
    let main = format!(
        "import {{ open std::boxed, }};\n{}{MAIN}",
        r#"
struct Inner { erg x: Buffer, n: Int, }
struct Outer { erg i: Inner, erg j: Buffer, }
struct Boxy { erg i: Boxed[Inner], n: Int, }
verb len(abs b: Buffer) -> Int { return buffer_length(buffer: abs b) as Int; }
verb eat(dat b: Buffer) {}
meta effect("allocation")
verb run() -> Result[Int, BoxedError] {
    erg o = Outer { i: Inner { x: Buffer[1], n: 1, }, j: Buffer[2], };
    eat(b: dat o.i.x);
    o.i.x = Buffer[3];
    println(int: len(b: abs o.i.x));
    erg b = box(value: dat Outer { i: Inner { x: Buffer[4], n: 1, }, j: Buffer[5], })?;
    eat(b: dat b.i.x);
    b.i.x = Buffer[6];
    println(int: len(b: abs b.i.x));
    erg i = box(value: dat Inner { x: Buffer[7], n: 4, })?;
    erg c = box(value: dat Boxy { i: i, n: 3, })?;
    eat(b: dat c.i.x);
    c.i.x = Buffer[8];
    println(int: len(b: abs c.i.x));
    erg old = c.i;
    c.i = box(value: dat Inner { x: Buffer[9], n: 4, })?;
    println(int: len(b: abs c.i.x) + len(b: abs old.x));
    return Result[Int, BoxedError].Ok(0);
}
"#
    );
    assert_project_runs("owned-again", &[("src/main.act", &main)], "3 6 8 17");
}
