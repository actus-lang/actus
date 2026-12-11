//! Parity of the explicit receiver call and of the explicit intrinsics
//! `place(arena: ins a, value: v)` and `raw_slice(buffer: abs b, start: s,
//! length: n)` with their method spellings for views, origins and arenas
//! (ADR-0134, step B0). Each program is written only in the explicit form and
//! must give the outcome that the method form gave when the audit was made.

use crate::explicit_receiver_parity::assert_outcome;

const VIEWS: &str = "struct Hv { abs b: Buffer, } struct Src { erg data: Buffer, } \
role Viewer { verb view_with(abs self: Self, abs extra: Buffer) -> Hv; \
verb head(abs self: Self) -> abs Buffer; } \
perform Viewer for Src { \
verb view_with(abs self: Src, abs extra: Buffer) -> Hv { return Hv { b: extra, }; } \
verb head(abs self: Src) -> abs Buffer { \
return raw_slice(buffer: abs self.data, start: 0, length: 1); } } \
verb plain_head(abs self: Src) -> abs Buffer { \
return raw_slice(buffer: abs self.data, start: 0, length: 1); } \
verb hold(abs self: Src, abs extra: Buffer) -> Hv { return Hv { b: extra, }; } \
verb consume(dat held: Buffer) {} ";

fn in_main(body: &str) -> String {
    format!(
        "{VIEWS}verb main() {{ erg source = Src {{ data: Buffer[4], }}; \
         abs view = ref source; {body} }}"
    )
}

/// REQ-VIEW-0020, REQ-VIEW-0021
#[test]
fn a_result_that_holds_a_view_freezes_the_abs_argument_next_to_the_receiver() {
    assert_outcome(
        "performed",
        &in_main(
            "erg local: Buffer = Buffer[4]; erg held = view_with(self: abs view, extra: abs local); \
             erg other = local;",
        ),
        "E1011",
    );
    assert_outcome(
        "plain",
        &in_main(
            "erg local: Buffer = Buffer[4]; erg held = hold(self: abs view, extra: abs local); \
             erg other = local;",
        ),
        "E1011",
    );
}

/// REQ-VIEW-0020, REQ-VIEW-0021
#[test]
fn a_result_that_holds_a_view_freezes_the_source_of_the_receiver() {
    assert_outcome(
        "performed",
        &in_main(
            "erg local: Buffer = Buffer[4]; erg held = view_with(self: abs view, extra: abs local); \
             drop(source);",
        ),
        "E1009",
    );
    assert_outcome(
        "plain",
        &in_main(
            "erg local: Buffer = Buffer[4]; erg held = hold(self: abs view, extra: abs local); \
             drop(source);",
        ),
        "E1009",
    );
}

/// REQ-VIEW-0063
#[test]
fn an_abs_result_of_a_local_owner_cannot_be_returned() {
    for (label, call) in
        [("performed", "head(self: abs view)"), ("plain", "plain_head(self: abs view)")]
    {
        let source = format!(
            "{VIEWS}verb bad() -> abs Buffer {{ erg source = Src {{ data: Buffer[4], }}; \
             abs view = ref source; return {call}; }} verb main() {{ }}"
        );
        assert_outcome(label, &source, "E1066");
    }
}

/// REQ-VIEW-0058, REQ-VIEW-0062
#[test]
fn an_abs_result_of_a_plain_verb_keeps_the_origin_of_its_parameter() {
    let source = format!(
        "{VIEWS}verb ok(abs s: Src) -> abs Buffer {{ return plain_head(self: abs s); }} \
         verb main() {{ }}"
    );
    assert_outcome("plain", &source, "accepted");
}

/// REQ-VIEW-0102
#[test]
fn an_abs_result_of_a_role_method_keeps_the_origin_of_its_receiver() {
    let source = format!(
        "{VIEWS}verb ok(abs s: Src) -> abs Buffer {{ return head(self: abs s); }} verb main() {{ }}"
    );
    assert_outcome("performed", &source, "accepted");
}

/// REQ-OWN-0041
#[test]
fn a_view_result_is_not_a_fresh_value_for_a_dat_argument() {
    assert_outcome("plain", &in_main("consume(held: plain_head(self: abs view));"), "E1010");
    assert_outcome("performed", &in_main("consume(held: head(self: abs view));"), "E1010");
}

const NODE: &str = "struct Node { value: Int, } ";

fn with_arena(body: &str) -> String {
    format!(
        "{NODE}verb take(dat arena: Arena[64]) {{}} verb take_node(dat n: Node) {{}} \
         verb main() -> Int {{ erg arena: Arena[64] = Arena[64](); {body} return 0; }}"
    )
}

/// REQ-OWN-0081
#[test]
fn the_explicit_place_has_the_type_of_its_value() {
    assert_outcome(
        "mismatch",
        &with_arena("erg n: Int = place(arena: ins arena, value: Node { value: 1, });"),
        "E1027",
    );
    assert_outcome(
        "field read",
        &with_arena("erg n: Int = place(arena: ins arena, value: Node { value: 1, }).value;"),
        "accepted",
    );
}

/// REQ-OWN-0081, REQ-VIEW-0075
#[test]
fn the_explicit_place_blocks_an_arena_move_while_its_view_is_live() {
    assert_outcome(
        "move",
        &with_arena(
            "erg node = place(arena: ins arena, value: Node { value: 1, }); \
             abs view = ref node; take(arena: arena); println(int: view.value);",
        ),
        "E1079",
    );
}

/// REQ-OWN-0081, REQ-VIEW-0073
#[test]
fn a_value_placed_by_the_explicit_form_cannot_be_returned() {
    let source = format!(
        "{NODE}verb bad() -> Node {{ erg arena: Arena[64] = Arena[64](); \
         return place(arena: ins arena, value: Node {{ value: 1, }}); }} verb main() {{ }}"
    );
    assert_outcome("return", &source, "E1077");
}

/// REQ-OWN-0081, REQ-OWN-0041
#[test]
fn a_placed_value_is_not_a_fresh_value_for_a_dat_argument() {
    assert_outcome(
        "dat argument",
        &with_arena("take_node(n: place(arena: ins arena, value: Node { value: 1, }));"),
        "E1010",
    );
}

/// REQ-OWN-0081, REQ-TYPE-0010
#[test]
fn a_try_inside_the_explicit_place_cannot_return_early() {
    let source = "enum Fail { Bad, } struct Node { value: Int, } \
         verb cnt() -> Result[Int, Fail] { return Result[Int, Fail].Ok(1); } \
         verb run() -> Result[Int, Fail] { erg arena: Arena[64] = Arena[64](); \
         erg n = place(arena: ins arena, value: Node { value: cnt()?, }); \
         return Result[Int, Fail].Ok(1); } verb main() { }";
    assert_outcome("try in value", source, "E1016");
}

/// REQ-OWN-0081
#[test]
fn the_explicit_raw_slice_has_the_type_of_a_buffer() {
    let assigned = "verb run(abs input: Buffer) -> Int { \
         erg n: Int = raw_slice(buffer: abs input, start: 0, length: 1); return 0; } \
         verb main() { }";
    assert_outcome("assigned to an Int", assigned, "E1027");
    let non_buffer = "verb bad(abs n: Int) -> Int { \
         erg x = raw_slice(buffer: abs n, start: 0, length: 1); return 0; } verb main() { }";
    assert_outcome("not a buffer", non_buffer, "E1021");
}

/// REQ-OWN-0081, REQ-VIEW-0063
#[test]
fn the_explicit_raw_slice_of_a_param_keeps_its_origin_and_of_a_local_has_none() {
    let param = "verb head(abs input: Buffer) -> abs Buffer { \
         return raw_slice(buffer: abs input, start: 0, length: 1); } verb main() { }";
    assert_outcome("param", param, "accepted");
    let local = "verb bad() -> abs Buffer { erg local: Buffer = Buffer[4]; \
         return raw_slice(buffer: abs local, start: 0, length: 1); } verb main() { }";
    assert_outcome("local", local, "E1066");
}

/// REQ-OWN-0081, REQ-TYPE-0010
#[test]
fn a_try_inside_the_explicit_raw_slice_cannot_return_early() {
    let source = "enum Fail { Bad, } verb cnt() -> Result[Int, Fail] { return Result[Int, Fail].Ok(1); } \
         verb run(abs input: Buffer) -> Result[Int, Fail] { \
         abs h = ref raw_slice(buffer: abs input, start: cnt()?, length: 1); \
         return Result[Int, Fail].Ok(1); } verb main() { }";
    assert_outcome("try in start", source, "E1016");
}

const HOLDER: &str = "struct Holder { erg slots: Arena[64], } \
verb rewrap(dat self: Holder) -> Holder { return self; } \
verb fresh() -> Holder { return Holder { slots: Arena[64](), }; } ";

/// REQ-OWN-0001
#[test]
fn a_local_arena_cannot_leave_through_a_dat_receiver_of_a_call() {
    let local = format!(
        "{HOLDER}verb bad() -> Holder {{ erg h = fresh(); return rewrap(self: dat h); }} \
         verb main() {{ }}"
    );
    assert_outcome("bound holder", &local, "E1077");
    let temporary = format!(
        "{HOLDER}verb bad() -> Holder {{ return rewrap(self: dat fresh()); }} verb main() {{ }}"
    );
    assert_outcome("fresh holder", &temporary, "E1077");
}
