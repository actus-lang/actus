//! A view is the place it observes (ADR-0146, REQ-CG-0043): an `abs` binding
//! and an `abs` result copy nothing and allocate nothing, whatever the size of
//! the value is. Every program is built on every back end, linked with the C
//! fixture `tests/fixtures/ffi/view_places.c`, which says whether two
//! participants observe one place, and run under valgrind when it is
//! installed.
#![cfg(target_os = "linux")]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

#[path = "codegen/cli_objects.rs"]
mod cli_objects;

/// A small struct, a struct of more than 64 KiB, an enum and a pack, a struct
/// that holds one of each, and the C functions.
const DECLARATIONS: &str = r#"
struct Point { x: Int, y: Int, }
struct Page { bytes: Array[u8, 70000], count: Int, erg text: Buffer, }
enum Shape { Dot(Point), Empty, }
pack Word {
    erg storage: u32;
    layout little;
    fields {
        erg low: u8 at 0;
        abs _reserved: u24 at 8 = 0;
    }
}
struct Book {
    erg point: Point,
    erg page: Page,
    erg shape: Shape,
    erg word: Word,
    erg points: Array[Point, 3],
}

unsafe extern "C" verb same_point(abs left: Point, abs right: Point) -> Int;
unsafe extern "C" verb same_page(abs left: Page, abs right: Page) -> Int;
unsafe extern "C" verb same_shape(abs left: Shape, abs right: Shape) -> Int;
unsafe extern "C" verb same_word(abs left: Word, abs right: Word) -> Int;
unsafe extern "C" verb seen_point(abs point: Point) -> abs Point;

verb page(erg count: Int) -> Page {
    return Page { bytes: Array[u8, 70000](), count: count, text: Buffer[count], };
}

verb book() -> Book {
    return Book {
        point: Point { x: 1, y: 2, },
        page: page(count: 4),
        shape: Shape.Dot(Point { x: 3, y: 4, }),
        word: Word { storage: 5u32, },
        points: Array[Point, 3](),
    };
}

verb the_page(abs of: Book) -> abs Page { return ref of.page; }
verb again(abs of: Page) -> abs Page { return of; }
verb the_shape(abs of: Book) -> abs Shape { return ref of.shape; }
verb the_word(abs of: Book) -> abs Word { return ref of.word; }
verb the_point(abs of: Book, erg index: Int) -> abs Point {
    if index < 0 { return ref of.point; }
    return ref of.points[index as u32];
}
"#;

/// A binding of a field, an element and an enum observes the place of it.
///
/// REQ-CG-0043
#[test]
fn an_abs_binding_is_the_place_it_observes() {
    let source = r#"
verb main() -> Int {
    erg book = book();
    abs point = ref book.point;
    abs element = ref book.points[2];
    abs page = ref book.page;
    abs shape = ref book.shape;
    abs word = ref book.word;
    abs either = ref if page.count == 4 { book.point } else { book.points[0] };
    if same_point(left: abs point, right: abs book.point) != 1 { return 1; }
    if same_point(left: abs element, right: abs book.points[2]) != 1 { return 2; }
    if same_page(left: abs page, right: abs book.page) != 1 { return 3; }
    if same_shape(left: abs shape, right: abs book.shape) != 1 { return 4; }
    if same_word(left: abs word, right: abs book.word) != 1 { return 5; }
    if same_point(left: abs either, right: abs book.point) != 1 { return 6; }
    return page.count - 4 + element.x;
}
"#;
    expect_success_on_every_backend("bindings", source);
}

/// What a verb returns as a view is the place of what it observes, through any
/// number of verbs.
///
/// REQ-CG-0043
#[test]
fn an_abs_result_is_the_place_it_observes() {
    let source = r#"
verb main() -> Int {
    erg book = book();
    for erg round in 0..3 {
        abs page = ref again(of: abs book.page);
        abs through = ref the_page(of: abs book);
        if same_page(left: abs page, right: abs book.page) != 1 { return 1; }
        if same_page(left: abs through, right: abs page) != 1 { return 2; }
        if through.count + round != 4 + round { return 3; }
    }
    abs shape = ref the_shape(of: abs book);
    abs word = ref the_word(of: abs book);
    abs point = ref the_point(of: abs book, index: 0 - 1);
    abs element = ref the_point(of: abs book, index: 1);
    if same_shape(left: abs shape, right: abs book.shape) != 1 { return 4; }
    if same_word(left: abs word, right: abs book.word) != 1 { return 5; }
    if same_point(left: abs point, right: abs book.point) != 1 { return 6; }
    if same_point(left: abs element, right: abs book.points[1]) != 1 { return 7; }
    if the_page(of: abs book).count != 4 { return 8; }
    return case abs shape { Shape.Dot(dot) => dot.x - 3, Shape.Empty => 9, };
}
"#;
    expect_success_on_every_backend("results", source);
}

/// A role method gives the place too, called on a value of a known type and
/// through a dynamic object, and so does a generic verb.
///
/// REQ-CG-0043
#[test]
fn a_method_and_a_generic_verb_give_the_place() {
    let source = r#"
role Paged { verb the_page_of(abs self: Self) -> abs Page; }
perform Paged for Book { verb the_page_of(abs self: Book) -> abs Page { return ref self.page; } }
verb count(abs of: dynamic Paged) -> Int {
    abs page = ref the_page_of(self: abs of);
    return page.count;
}
struct Pair[T] { erg left: T, erg right: T, }
verb right[T](abs of: Pair[T]) -> abs T { return ref of.right; }

verb main() -> Int {
    erg book = book();
    abs page = ref the_page_of(self: abs book);
    if same_page(left: abs page, right: abs book.page) != 1 { return 1; }
    if count(of: abs book) != 4 { return 2; }
    erg pair = Pair[Point] { left: Point { x: 1, y: 2, }, right: Point { x: 3, y: 4, }, };
    abs point = ref right(of: abs pair);
    if same_point(left: abs point, right: abs pair.right) != 1 { return 3; }
    erg pages = Pair[Page] { left: page(count: 1), right: page(count: 2), };
    abs second = ref right(of: abs pages);
    return second.count - 2;
}
"#;
    expect_success_on_every_backend("methods", source);
}

/// A C function that returns a view returns the address of what it observes.
///
/// REQ-CG-0043, REQ-FFI-0001
#[test]
fn a_c_function_gives_the_place() {
    let source = r#"
verb through(abs of: Book) -> abs Point { return ref seen_point(point: abs of.point); }

verb main() -> Int {
    erg book = book();
    abs point = ref seen_point(point: abs book.point);
    abs second = ref through(of: abs book);
    if same_point(left: abs point, right: abs book.point) != 1 { return 1; }
    if same_point(left: abs second, right: abs point) != 1 { return 2; }
    return point.x + second.y - 3;
}
"#;
    expect_success_on_every_backend("c-function", source);
}

/// The arrays of views that the C fixture gives; Actus makes none by itself.
const ARRAYS_OF_VIEWS: &str = r#"
struct Seen { abs page: Page, }
struct Cell[T] { value: T, }
enum Found { Yes(abs Page), No, }
unsafe extern "C" verb two_pages(abs first: Page, abs second: Page) -> abs Array[abs Page, 2];
unsafe extern "C" verb two_texts(abs first: Buffer, abs second: Buffer) -> abs Array[abs Buffer, 2];
"#;

/// Every element of an array of views is the place that it observes, whatever the size
/// of a page is, and an element that observes a buffer is its header.
///
/// REQ-CG-0088
/// GitHub issue #402
#[test]
fn an_element_that_holds_a_view_is_the_place_it_observes() {
    let source = r#"
verb length(abs texts: Array[abs Buffer, 2], erg index: Int) -> Int {
    return buffer_length(buffer: abs texts[index]) * 10 + texts[index][0] as Int;
}
verb main() -> Int {
    erg one = page(count: 4);
    erg two = page(count: 5);
    abs pages = ref two_pages(first: abs one, second: abs two);
    for erg index in 0..2 {
        if pages[index].count != 4 + index { return 1; }
    }
    if same_page(left: abs pages[0], right: abs one) != 1 { return 2; }
    if same_page(left: abs pages[1], right: abs two) != 1 { return 3; }
    erg first = Buffer[3];
    erg second = Buffer[5];
    first[0] = 7u8;
    second[0] = 9u8;
    abs texts = ref two_texts(first: abs first, second: abs second);
    if length(texts: abs texts, index: 0) != 37 { return 4; }
    if length(texts: abs texts, index: 1) != 59 { return 5; }
    return 0;
}
"#;
    expect_success_on_every_backend("view-elements", &format!("{ARRAYS_OF_VIEWS}{source}"));
}

/// `ref` of an element of what a parameter observes is the place of that element: of an array, of
/// an array of views, of a nested array and of a field.
///
/// REQ-VIEW-0126, REQ-CG-0043, REQ-CG-0088
/// GitHub issue #410
#[test]
fn a_declared_view_of_an_observed_element_is_the_place() {
    let source = r#"
struct Shelf { rows: Array[Array[Page, 2], 2], }
verb viewed(abs pages: Array[abs Page, 2], abs own: Page, erg index: Int) -> Int {
    abs view = ref pages[index];
    return same_page(left: abs view, right: abs own) * 100 + view.count;
}
verb owned(abs pages: Array[Page, 2], erg index: Int) -> Int {
    abs view = ref pages[index];
    return same_page(left: abs view, right: abs pages[index]) * 100 + view.count;
}
verb nested(abs shelf: Shelf, erg index: Int) -> abs Page {
    abs view = ref shelf.rows[1][index];
    return view;
}
verb pages(erg count: Int) -> Array[Page, 2] {
    erg made = Array[Page, 2]();
    made[0] = page(count: count);
    made[1] = page(count: count + 1);
    return made;
}
verb main() -> Int {
    erg one = page(count: 4);
    erg two = page(count: 5);
    abs both = ref two_pages(first: abs one, second: abs two);
    if viewed(pages: abs both, own: abs two, index: 1) != 105 { return 1; }
    erg many = pages(count: 7);
    if owned(pages: abs many, index: 1) != 108 { return 2; }
    erg rows = Array[Array[Page, 2], 2]();
    rows[1] = pages(count: 9);
    rows[0] = pages(count: 1);
    erg shelf = Shelf { rows: rows, };
    abs last = ref nested(shelf: abs shelf, index: 1);
    if same_page(left: abs last, right: abs shelf.rows[1][1]) != 1 { return 3; }
    return last.count - 10;
}
"#;
    expect_success_on_every_backend("declared-elements", &format!("{ARRAYS_OF_VIEWS}{source}"));
}

/// An arm that names an element of an array of views observes the page of that element, beside
/// an arm that names an owner, a view, a field, a cell, a payload, an element of an owner or
/// the view that a verb gives.
///
/// REQ-CG-0088
/// GitHub issue #402
#[test]
fn an_arm_observes_the_place_of_an_element_beside_any_other_arm() {
    let mut source = ARRAYS_OF_VIEWS.to_owned();
    let others = [
        ("own", "own"),
        ("seen", "own"),
        ("held.page", "own"),
        ("cell.value", "own"),
        ("holder.value", "holder.value"),
        ("given", "own"),
        ("many[1]", "many[1]"),
        ("again(of: abs own)", "own"),
    ];
    let conditionals = [
        "if first { ELEMENT } else { OTHER }",
        "if !first { OTHER } else { ELEMENT }",
        "case first { true => ELEMENT, _ => OTHER, }",
        "case first { true => if index == 1 { ELEMENT } else { pages[1] }, _ => OTHER, }",
    ];
    let mut calls = String::new();
    for (number, (other, place)) in others.iter().enumerate() {
        source.push_str(&format!(
            "verb pair_{number}(abs pages: Array[abs Page, 2], abs own: Page, \
             abs found: Found, erg first: Bool, erg index: Int) -> Int {{\n\
             abs seen = ref again(of: abs own); erg held = Seen {{ page: own, }};\n\
             erg cell = Cell[abs Page] {{ value: own, }};\n\
             erg holder = Cell[Page] {{ value: page(count: 8), }};\n\
             erg many = Array[Page, 2](); many[1] = page(count: 9);\n\
             case abs found {{ Found.Yes(given) => {{\n"
        ));
        for conditional in conditionals {
            let conditional =
                conditional.replace("ELEMENT", "pages[index]").replace("OTHER", other);
            source.push_str(&format!(
                "{{ abs v = ref {conditional};\n\
                 if first && same_page(left: abs v, right: abs pages[1]) != 1 {{ return 1; }}\n\
                 if !first && same_page(left: abs v, right: abs {place}) != 1 {{ return 2; }} }}\n"
            ));
        }
        source.push_str("}, Found.No => { return 3; }, };\nreturn 0;\n}\n");
        for first in ["true", "false"] {
            calls.push_str(&format!(
                "if pair_{number}(pages: abs pages, own: abs own, found: abs found, \
                 first: {first}, index: 1) != 0 {{ return {}; }}\n",
                number + 1
            ));
        }
    }
    source.push_str(&format!(
        "verb main() -> Int {{\n\
         erg one = page(count: 4); erg two = page(count: 5); erg own = page(count: 6);\n\
         abs pages = ref two_pages(first: abs one, second: abs two);\n\
         erg found = Found.Yes(own);\n{calls}return 0;\n}}\n"
    ));
    expect_success_on_every_backend("view-element-arms", &source);
}

/// An arm that names an element that observes a buffer observes its bytes, beside an arm that
/// names a buffer.
///
/// REQ-CG-0045, REQ-CG-0088
/// GitHub issue #402
#[test]
fn an_arm_observes_the_buffer_of_an_element() {
    let source = r#"
verb first_byte(abs texts: Array[abs Buffer, 2], abs own: Buffer, erg index: Int) -> Int {
    abs text = ref if index < 2 { texts[index] } else { own };
    return text[0] as Int;
}
verb main() -> Int {
    erg one = Buffer[3];
    erg two = Buffer[5];
    erg own = Buffer[1];
    one[0] = 7u8;
    two[0] = 8u8;
    own[0] = 9u8;
    abs texts = ref two_texts(first: abs one, second: abs two);
    for erg index in 0..3 {
        if first_byte(texts: abs texts, own: abs own, index: index) != 7 + index { return 1; }
    }
    return 0;
}
"#;
    expect_success_on_every_backend("text-element-arms", &format!("{ARRAYS_OF_VIEWS}{source}"));
}

fn expect_success_on_every_backend(label: &str, body: &str) {
    let valgrind = Command::new("valgrind").arg("--version").output().is_ok();
    if !valgrind {
        eprintln!("NOT RUN under valgrind: valgrind is not installed");
    }
    cli_objects::on_every_backend(|backend| {
        let root = fixture_root(label, backend);
        let executable = build_fixture(label, &root, backend, body);
        let status = Command::new(&executable).status().expect("the program should run");
        assert_eq!(status.code(), Some(0), "{label} on {backend}");
        if valgrind {
            let checked = Command::new("valgrind")
                .args(["--error-exitcode=99", "--leak-check=full"])
                .args(["--errors-for-leak-kinds=definite", "--max-stackframe=1000000"])
                .arg(&executable)
                .output()
                .expect("valgrind should start");
            let report = String::from_utf8_lossy(&checked.stderr).into_owned();
            assert_eq!(checked.status.code(), Some(0), "{label} on {backend}: {report}");
        }
        fs::remove_dir_all(&root).expect("the fixture directory should be removed");
    });
}

/// Builds `body` with the declarations on `backend`, linked with the C fixture.
fn build_fixture(label: &str, root: &Path, backend: &str, body: &str) -> PathBuf {
    let object = root.join("view_places.o");
    let fixture = "tests/fixtures/ffi/view_places.c";
    run_tool(Command::new("cc").args(["-c", fixture, "-o"]).arg(&object));
    run_tool(Command::new("ar").arg("crs").arg(root.join("libview_places.a")).arg(&object));
    let manifest = format!(
        "[package]\nname = \"view_places\"\nversion = \"0.1.0\"\nsource_root = \"src\"\n\
         entry = \"main\"\n\n[build]\nbackend = \"{backend}\"\nlibrary_paths = [\".\"]\n\n\
         [[build.libraries]]\nname = \"view_places\"\nkind = \"static\"\n"
    );
    fs::write(root.join("Actus.toml"), manifest).expect("the manifest should be written");
    let _ = actus::configuration::ActusLock::sync(&root.join("Actus.toml"));
    fs::create_dir_all(root.join("src")).expect("the source directory should be created");
    fs::write(root.join("src/main.act"), format!("{DECLARATIONS}{body}"))
        .expect("the source should be written");
    let executable = root.join("main");
    let build = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["build", "src/main.act", "--emit", "exe", "-o"])
        .arg(&executable)
        .current_dir(root)
        .output()
        .expect("the build should start");
    let report = String::from_utf8_lossy(&build.stderr).into_owned();
    assert!(build.status.success(), "{label} should build on {backend}: {report}");
    executable
}

fn fixture_root(label: &str, backend: &str) -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let suffix = format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed));
    let root = std::env::temp_dir().join(format!("actus-view-places-{label}-{backend}-{suffix}"));
    fs::create_dir_all(&root).expect("the fixture directory should be created");
    root
}

fn run_tool(command: &mut Command) {
    let status = command.status().expect("the native C tool should start");
    assert!(status.success(), "the native C tool should succeed: {command:?}");
}
