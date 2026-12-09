//! Views own nothing: a holder of `abs` fields and a view derived from a view
//! are released without releasing the values they observe, which only their
//! owner releases, once.

use super::harness::{BACKENDS_BUILT, PRELUDE, run_on_every_backend};

/// `Watch` holds two `abs` fields; `settle` takes a holder as `dat` and lets
/// its scope end release it; `view_of` and `sub` return a view of their
/// argument.
const VIEWS: &str = "struct Watch { abs seen: Tracker, abs bytes: Buffer, } \
verb settle(dat w: Watch) { println(int: w.seen.id + 4); } \
verb view_of(abs t: Tracker) -> abs Tracker { return t; } \
verb sub(abs input: Buffer) -> abs Buffer { return input; } ";

/// A holder of `abs` fields is released at the end of its scope, by a callee
/// that received it as `dat`, and by an explicit `drop`; none of them releases
/// the tracker or the buffer it views. The tracker's `Drop` runs once, when
/// its owner's scope ends, and valgrind sees the buffer freed once.
///
/// REQ-CLEAN-0020
#[test]
fn a_holder_of_abs_fields_never_releases_the_values_it_views() {
    let source = format!(
        "{PRELUDE}{VIEWS}verb main() -> Int {{ erg t: Tracker = Tracker {{ id: 3, }}; \
erg b: Buffer = Buffer[2]; {{ erg w: Watch = Watch {{ seen: t, bytes: b, }}; \
println(int: w.seen.id); }} erg moved: Watch = Watch {{ seen: t, bytes: b, }}; \
settle(w: dat moved); erg dropped: Watch = Watch {{ seen: t, bytes: b, }}; drop(dropped); \
println(int: 8); return 5; }}"
    );
    assert_eq!(run_on_every_backend("abs-holder", &source, "3\n7\n8\n3\n", 5), BACKENDS_BUILT);
}

/// A view derived from a view in the caller ends with its scope and is never
/// released as an owner: the tracker's `Drop` runs once, when its owner's
/// scope ends, and valgrind sees the buffer freed once.
///
/// REQ-CLEAN-0064
#[test]
fn a_view_derived_from_a_view_is_not_released_as_an_owner() {
    let source = format!(
        "{PRELUDE}{VIEWS}verb main() -> Int {{ erg t: Tracker = Tracker {{ id: 3, }}; \
erg b: Buffer = Buffer[2]; {{ abs outer = ref view_of(t: abs t); \
abs inner = ref view_of(t: abs outer); abs first = ref sub(input: abs b); \
abs second = ref sub(input: abs first); println(int: inner.id); \
println(int: buffer_length(buffer: abs second)); }} println(int: 8); return 5; }}"
    );
    assert_eq!(run_on_every_backend("derived-view", &source, "3\n2\n8\n3\n", 5), BACKENDS_BUILT);
}
