//! The native objects of programs that use `Boxed[T]` (ADR-0147): which
//! runtime symbols they import, hosted and on a freestanding target.

#[path = "codegen/cli_objects.rs"]
mod cli_objects;

/// A program that builds a value of 70 000 bytes in a block and ends it.
const USED: &str = r#"
import { open std::boxed, };

struct Page { bytes: Array[u8, 70000], count: Int, }

meta effect("allocation")
verb boot() -> Int {
    erg result = box(value: dat Page { bytes: Array[u8, 70000](), count: 1, });
    return case dat result { Result.Ok(page) => page.count, Result.Err(_) => 2, };
}
"#;

/// A program that imports `std::boxed` and never builds or ends a box.
const UNUSED: &str = r#"
import { open std::boxed, };

struct Page { bytes: Array[u8, 64], count: Int, }

verb read(abs page: Boxed[Page]) -> Int { return page.count; }

verb boot() -> Int { return 0; }
"#;

/// The runtime symbols a box needs.
const BRIDGES: [&str; 2] = ["actus_boxed_allocate", "actus_boxed_drop"];

fn imports(object: &[u8], name: &str) -> bool {
    let undefined = cli_objects::undefined_symbol_names(object);
    undefined.iter().any(|symbol| cli_objects::symbol_matches(symbol, name))
}

fn object_of(label: &str, backend: &str, settings: &str, source: &str) -> Vec<u8> {
    cli_objects::project_object_of(label, backend, ("boot", settings), source)
        .unwrap_or_else(|diagnostics| panic!("{label} on {backend}: {diagnostics}"))
}

/// A program that builds a box imports the two bridges, and not the allocator
/// of a large aggregate.
///
/// REQ-STD-0018, REQ-STD-0019
#[test]
fn a_box_imports_its_bridges_and_no_aggregate_allocator() {
    cli_objects::on_every_backend(|backend| {
        let object = object_of("boxed-used", backend, "", USED);
        for bridge in BRIDGES {
            assert!(imports(&object, bridge), "{backend}: {bridge} is not imported");
        }
        assert!(!imports(&object, "actus_aggregate_allocate"), "{backend}");
        assert!(!imports(&object, "actus_aggregate_drop"), "{backend}");
    });
}

/// A literal of a type with a drop contract and the payload of a variant are
/// written into the block, whatever their size: the only memory a call of
/// `box` uses is the block that it asks for.
///
/// REQ-STD-0019, REQ-STD-0022
#[test]
fn every_value_written_for_a_box_goes_into_its_block() {
    let source = r#"
import { open std::boxed, };

struct Node { erg id: Int, }
struct Sheet { bytes: Array[u8, 70000], erg node: Node, }
enum Cover { Paper(Sheet), Cloth { sheet: Sheet, weight: Int, }, Plain, }
struct Book {
    erg sheet: Sheet, erg maybe: Option[Sheet], erg answer: Result[Sheet, Int],
    erg paper: Cover, erg cloth: Cover, erg plain: Cover, count: Int,
}

perform Drop for Node { verb drop(ins self: Node) { println(int: self.id); } }
perform Drop for Sheet { verb drop(ins self: Sheet) { println(int: 0); } }

meta effect("allocation")
verb boot() -> Int {
    erg result = box(value: dat Book {
        sheet: Sheet { bytes: Array[u8, 70000](), node: Node { id: 1, }, },
        maybe: Option[Sheet].Some((Sheet { bytes: Array[u8, 70000](), node: Node { id: 2, }, })),
        answer: Ok(Sheet { bytes: Array[u8, 70000](), node: Node { id: 3, }, }),
        paper: Cover.Paper(Sheet { bytes: Array[u8, 70000](), node: Node { id: 4, }, }),
        cloth: Cover.Cloth(
            weight: 7, sheet: Sheet { bytes: Array[u8, 70000](), node: Node { id: 5, }, }
        ),
        plain: Cover.Plain,
        count: 1,
    });
    return case dat result { Result.Ok(book) => book.count, Result.Err(_) => 2, };
}
"#;
    cli_objects::on_every_backend(|backend| {
        let object = object_of("boxed-written", backend, "", source);
        assert!(imports(&object, "actus_boxed_allocate"), "{backend}");
        assert!(!imports(&object, "actus_aggregate_allocate"), "{backend}");
    });
}

/// REQ-STD-0018
#[test]
fn a_program_without_a_box_imports_no_bridge() {
    cli_objects::on_every_backend(|backend| {
        let object = object_of("boxed-unused", backend, "", UNUSED);
        for bridge in BRIDGES {
            assert!(!imports(&object, bridge), "{backend}: {bridge} is imported");
        }
    });
}

/// LLVM is the back end that builds `thumbv7em-none-eabihf`.
///
/// The block of a freestanding program comes from the target support, through
/// the same two symbols.
///
/// REQ-STD-0024
#[cfg(feature = "llvm")]
#[test]
fn a_freestanding_box_takes_its_block_from_the_target_support() {
    let target = "target = \"thumbv7em-none-eabihf\"";
    let object = object_of("boxed-thumb", "llvm", target, USED);
    for bridge in BRIDGES {
        assert!(imports(&object, bridge), "{bridge} is not imported");
    }
    let unused = object_of("boxed-thumb-unused", "llvm", target, UNUSED);
    for bridge in BRIDGES {
        assert!(!imports(&unused, bridge), "{bridge} is imported");
    }
}

/// A view of contents that are larger than the stack of the target takes no
/// storage, so a freestanding program lends and observes them.
///
/// REQ-STD-0020, REQ-STD-0024
#[cfg(feature = "llvm")]
#[test]
fn a_freestanding_program_lends_the_contents_of_a_box() {
    let source = r#"
import { open std::boxed, };

struct Page { bytes: Array[u8, 70000], count: Int, }

verb look(abs page: Page) -> Int { return page.count; }
verb fill(ins page: Page) { page.bytes[69999] = 7; }
verb turn(dat page: Boxed[Page]) -> Int {
    erg owner = page;
    fill(page: ins owner);
    return look(page: abs owner);
}

meta effect("allocation")
verb boot() -> Int {
    erg result = box(value: dat Page { bytes: Array[u8, 70000](), count: 1, });
    return case dat result {
        Result.Ok(page) => turn(page: dat page),
        Result.Err(_) => 2,
    };
}
"#;
    let object =
        object_of("boxed-thumb-lend", "llvm", "target = \"thumbv7em-none-eabihf\"", source);
    assert!(!imports(&object, "actus_aggregate_allocate"), "the view has no storage");
}

/// The allocator of the target support that comes with Actus, as a program
/// links it.
mod target_support {
    include!("../runtime/freestanding/target_support/src/boxed.rs");
}

/// The target support without an allocator answers with
/// `Err(BoxedError.AllocationFailure)`.
///
/// REQ-STD-0024
#[test]
fn the_target_support_without_an_allocator_reports_the_failure() {
    let mut slot = [0xFFu8; 16];
    let result = slot.as_mut_ptr();
    // SAFETY: `slot` is large enough for the result on every target.
    unsafe { target_support::allocate(result, 70_000, 4) };
    assert_eq!(slot[..4], 1u32.to_ne_bytes(), "the tag is `Err`");
    let payload = size_of::<*mut u8>();
    assert_eq!(slot[payload..payload + 4], 0u32.to_ne_bytes(), "the error is the first variant");
    assert!(slot[payload + 4..].iter().all(|byte| *byte == 0xFF), "nothing else is written");
}
