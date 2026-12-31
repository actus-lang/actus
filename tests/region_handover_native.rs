//! A region is handed over by an assignment, and the verb, the field, the element and the enum
//! that hold one afterwards hold the region itself (REQ-OWN-0137 in ADR-0074, REQ-CG-0087 in
//! ADR-0147, GitHub issue #403). The programs run under valgrind: the old region is released
//! once, and the one that was handed over once.
#![cfg(unix)]

#[path = "codegen/checked_runs.rs"]
mod checked_runs;
#[path = "codegen/cli_objects.rs"]
mod cli_objects;

use checked_runs::assert_project_prints;

const REGIONS: &str = r#"import { open std::region };
verb byte(abs r: Region[u8]) -> Result[Int, RegionError] {
    erg d: Buffer = Buffer[1];
    region_read(region: abs r, index: 0u64, destination: ins d)?;
    return Result[Int, RegionError].Ok(d[0] as Int);
}
meta effect("allocation")
verb open_one(erg n: Int) -> Result[Region[u8], RegionError] {
    erg one: Buffer = Buffer[1];
    one[0] = n as u8;
    return region_open[u8](backing: dat one, logical_length: 1u64, window_start: 0u64, window_count: 1u64);
}
meta effect("allocation")
verb mk(erg n: Int) -> Region[u8] {
    erg o = open_one(n: n);
    return case dat o { Result.Ok(r) => r, Result.Err(_) => mk(n: n), };
}
verb over(ins r: Region[u8], erg n: Int) -> Result[Int, RegionError] {
    erg s = Buffer[1];
    s[0] = n as u8;
    region_write(region: ins r, index: 0u64, source: abs s)?;
    return Result[Int, RegionError].Ok(n);
}
verb show(abs r: Region[u8]) {
    erg got = byte(r: abs r);
    println(int: case dat got { Result.Ok(v) => v, Result.Err(_) => 0 - 1, });
}
"#;

fn assert_shows(label: &str, declarations: &str, body: &str, expected: &str) {
    let source = format!(
        "{REGIONS}{declarations}\nmeta effect(\"allocation\")\nverb run(erg t: Bool) -> Int {{
    erg a = mk(n: 65);
    erg b = mk(n: 66);
{body}
    return 0;
}}
verb main() -> Int {{ return run(t: true); }}\n"
    )
    .replace("verb main()", "meta effect(\"allocation\")\nverb main()");
    assert_project_prints(label, &[("src/main.act", &source)], expected);
}

/// REQ-OWN-0137, REQ-CG-0087
/// GitHub issue #403
#[test]
fn a_binding_holds_the_region_that_is_handed_to_it() {
    assert_shows(
        "bindings",
        "verb same(dat r: Region[u8]) -> Region[u8] { return r; }",
        r#"    a = b;
    show(r: abs a);
    if t { b = a; } else { b = mk(n: 1); }
    show(r: abs b);
    { erg inner = mk(n: 67); a = inner; }
    show(r: abs a);
    a = if t { b } else { mk(n: 2) };
    show(r: abs a);
    for erg i in 0..3 { a = mk(n: 70 + i); }
    erg c = a;
    a = same(r: dat c);
    show(r: abs a);
    erg moved = a;
    a = mk(n: 74);
    show(r: abs moved);
    show(r: abs a);"#,
        "66 66 67 66 72 72 74",
    );
}

/// REQ-OWN-0137, REQ-CG-0087
/// GitHub issue #403
#[test]
fn an_instrument_comes_back_with_the_region_that_the_verb_gave_it() {
    assert_shows(
        "instruments",
        r#"struct Shelf { n: Int, erg r: Region[u8], }
verb put(ins a: Region[u8], dat b: Region[u8]) { a = b; }
verb pass(ins a: Region[u8], dat b: Region[u8]) { put(a: ins a, b: dat b); }
verb fill(ins s: Shelf, dat b: Region[u8]) { s.r = b; s.n += 1; }
meta effect("allocation")
verb renew(ins a: Region[u8], ins b: Region[u8]) { a = mk(n: 73); b = mk(n: 74); }"#,
        r#"    pass(a: ins a, b: dat b);
    show(r: abs a);
    b = mk(n: 68);
    renew(a: ins a, b: ins b);
    show(r: abs a);
    show(r: abs b);
    erg s = Shelf { n: 1, r: a, };
    put(a: ins s.r, b: dat b);
    show(r: abs s.r);
    fill(s: ins s, b: dat mk(n: 75));
    show(r: abs s.r);
    erg wrote = over(r: ins s.r, n: 76);
    println(int: case wrote { Result.Ok(n) => n + s.n, Result.Err(_) => 0, });
    show(r: abs s.r);"#,
        "66 73 74 74 75 78 76",
    );
}

/// REQ-OWN-0137, REQ-CG-0087
/// GitHub issue #403
#[test]
fn a_field_an_element_and_an_enum_hold_the_region_itself() {
    assert_shows(
        "places",
        r#"struct Shelf { n: Int, erg r: Region[u8], }
struct Cell[T] { erg v: T, }
enum Sheet { Full(Region[u8]), Empty, }"#,
        r#"    erg s = Shelf { n: 1, r: a, };
    s.r = b;
    show(r: abs s.r);
    erg taken = s.r;
    s.r = mk(n: 67);
    show(r: abs taken);
    erg other = Shelf { n: 2, r: mk(n: 68), };
    s = other;
    show(r: abs s.r);
    erg list = Array[Region[u8], 2]();
    for erg i in 0..2 { list[i] = mk(n: 80 + i); }
    list[0] = taken;
    show(r: abs list[0]);
    show(r: abs list[1]);
    erg c = Cell[Region[u8]] { v: s.r, };
    c.v = mk(n: 82);
    show(r: abs c.v);
    erg o = Option[Region[u8]].Some(c.v);
    o = Option[Region[u8]].Some(mk(n: 83));
    case o { Option.Some(r) => { show(r: abs r); }, Option.None => { }, };
    erg sheet = Sheet.Full(mk(n: 84));
    sheet = Sheet.Full(mk(n: 85));
    case dat sheet { Sheet.Full(r) => { show(r: abs r); }, Sheet.Empty => { }, };
    erg v = Option[abs Region[u8]].Some(abs list[1]);
    case v { Option.Some(r) => { show(r: abs r); }, Option.None => { }, };"#,
        "66 66 68 66 81 82 83 85 81",
    );
}
