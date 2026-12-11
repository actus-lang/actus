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
