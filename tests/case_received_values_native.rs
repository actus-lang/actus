//! A `case` whose value a place receives hands over the value of the arm that
//! is taken (ADR-0148): the `if` that ends the only arm that stays gives an
//! inferred owner its type (REQ-TYPE-0061), and the expression that ends a
//! block arm is the value of the arm when it is written with a `;`
//! (REQ-TYPE-0060). The program runs on every back end that is built in,
//! under valgrind.
#![cfg(unix)]

#[path = "codegen/checked_runs.rs"]
mod checked_runs;
#[path = "codegen/cli_objects.rs"]
mod cli_objects;

use checked_runs::assert_prints;

const RECEIVED: &str = r#"
verb only(erg c: Int, erg a: Bool) -> Int {
    erg x = case c { 0 => { if a { 7; } else { 2; } }, _ => { return 50; }, };
    return x + 1;
}
verb last(erg c: Int, erg a: Bool) -> Int {
    erg x = case c { 0 => { return 60; }, _ => { if a { c; } else { c + c; } }, };
    return x;
}
verb show(abs s: String) { println(string: abs s); }
verb word(erg c: Int, erg a: Bool) -> Int {
    erg s = case c { 0 => { if a { "seven"; } else { "to"; } }, _ => { return 70; }, };
    show(s: abs s);
    return 0;
}
verb tails(erg c: Int) -> Int {
    erg n: Int = case c { 0 => { c + 4; }, 1 => { 9; }, _ => 6, };
    return n;
}
verb same(erg n: Int) -> Int { return n; }
verb passed(erg c: Int) -> Int {
    return same(n: case c { 0 => { 12; }, _ => { c; }, });
}
verb main() -> Int {
    println(int: only(c: 0, a: true) * 100 + only(c: 0, a: false) * 10 + only(c: 1, a: true));
    println(int: last(c: 0, a: true) + last(c: 3, a: true) + last(c: 3, a: false));
    println(int: word(c: 0, a: true) + word(c: 0, a: false) + word(c: 4, a: true));
    println(int: tails(c: 0) * 100 + tails(c: 1) * 10 + tails(c: 5));
    println(int: passed(c: 0) + passed(c: 5));
    return 0;
}
"#;

/// REQ-TYPE-0060, REQ-TYPE-0061
#[test]
fn an_inferred_owner_takes_the_value_of_the_if_that_ends_the_arm_that_stays() {
    assert_prints("case-received", RECEIVED, "880 69 seven to 70 496 17");
}

/// Conditionals that stand as the operand of an index, a cast and a subject inside a place
/// of a narrower type: their arms are `Int` values, whichever way they are written.
const OPERANDS: &str = r#"
verb picked(erg n: Int, erg p: Int, erg c: Bool) -> Int {
    erg row = Array[u8, 400]();
    row[300] = 7;
    row[2] = 5;
    erg block: u8 = row[case n { 0 => { 300; }, _ => { 2; }, }];
    erg plain: u8 = row[case n { 0 => 300, _ => 2, }];
    erg chosen: u8 = row[if c { 300 } else { 2 }];
    erg tail: u8 = row[case n { 0 => { if c { 300; } else { 2; } }, _ => 2, }];
    erg cast: u32 = ((case n { 0 => { p; }, _ => { 2; }, }) as u16) as u32;
    erg subject: u8 = case (case n { 0 => { p; }, _ => { 300; }, }) { 300 => 4, _ => 9, };
    println(int: (block as Int) * 1000 + (plain as Int) * 100 + (chosen as Int) * 10 + (tail as Int));
    return (cast as Int) + (subject as Int);
}
verb main() -> Int {
    println(int: picked(n: 0, p: 1000, c: true));
    println(int: picked(n: 1, p: 1000, c: false));
    return 0;
}
"#;

/// REQ-TYPE-0063
#[test]
fn an_operand_conditional_hands_over_an_int_inside_a_narrower_place() {
    assert_prints("case-operands", OPERANDS, "7777 1009 5555 6");
}

/// Unsuffixed floating literals in places of the type `f32`: as the value itself, which only a
/// binding converted, and as the value of an arm. `0.1` has another value as an `f64`.
const FLOATS: &str = r#"
struct Held { v: f32, }
verb given(erg k: Int) -> f32 { return case k { 0 => 0.1, 1 => { 2.5; }, _ => { if k == 2 { 3.5; } else { 4.5; } }, }; }
verb plain() -> f32 { return 0.1; }
verb same(erg a: f32, erg b: f32) -> Int { if a < b { return 0; } if b < a { return 0; } return 1; }
verb main() -> Int {
    println(int: same(a: given(k: 0), b: 0.1f32) + same(a: given(k: 1), b: 2.5) * 10);
    println(int: same(a: given(k: 2), b: 3.5f32) + same(a: given(k: 3), b: 4.5f32) * 10);
    println(int: same(a: plain(), b: 0.1));
    erg f: f32 = 0.5;
    f = 0.1;
    println(int: same(a: f, b: if f < 0.05f32 { 9.5 } else { 0.1 }));
    erg h = Held { v: case 1 { 0 => 1.5, _ => 0.1, }, };
    erg a = Array[f32, 2]();
    a[1] = case 0 { 0 => { h.v; }, _ => 7.5, };
    println(int: same(a: a[1], b: 0.1f32));
    return 0;
}
"#;

/// REQ-TYPE-0064, REQ-CG-0058
#[test]
fn a_float_literal_has_the_type_of_the_place_that_receives_it() {
    assert_prints("float-literals", FLOATS, "11 11 1 1 1");
}

/// Unsuffixed integer literals beside values of the declared type of the place, and literals that
/// the place can hold and an `Int` cannot.
const INTEGERS: &str = r#"
verb narrow(erg k: Int, erg w: u8) -> Int {
    erg one: u8 = case k { 0 => w, _ => 200, };
    erg block: u8 = case k { 0 => { w; }, _ => { if w > 3 { w; } else { 100; } }, };
    erg chosen: u8 = if k == 0 { w } else { 3 };
    return (one as Int) * 1000000 + (block as Int) * 1000 + (chosen as Int);
}
verb wide(erg k: Int) {
    erg count: u32 = case k { 0 => 4294967295, _ => 1, };
    erg place: i64 = case k { 0 => case k { 0 => -5000000000, _ => 2, }, _ => 9223372036854775807, };
    println(int: count);
    println(int: place);
}
verb kept[T](dat value: T, erg k: Int, erg w: i8) -> T {
    erg low: i8 = case k { 0 => -128, _ => w, };
    println(int: low);
    return value;
}
verb main() -> Int {
    println(int: narrow(k: 0, w: 7));
    println(int: narrow(k: 1, w: 2));
    wide(k: 0);
    wide(k: 1);
    println(int: kept(value: 5u8, k: 0, w: 1) as Int);
    println(int: kept(value: 6, k: 1, w: 1));
    return 0;
}
"#;

/// REQ-CG-0061, REQ-TYPE-0056
#[test]
fn an_integer_literal_is_lowered_with_the_type_of_the_place_that_receives_it() {
    assert_prints(
        "integer-literals",
        INTEGERS,
        "7007007 200100003 4294967295 -5000000000 1 9223372036854775807 -128 5 1 6",
    );
}

/// Literals that no `Int` holds and that end a block arm or an arm of an `if`, in each place.
const WIDE_ARMS: &str = r#"
struct Held { v: u64, }
verb same(erg v: u32) -> u32 { return v; }
verb given(erg k: Int) -> i64 {
    return if k == 0 { -9223372036854775808 } else if k == 1 { 3000000000 } else { 1 };
}
verb places(erg k: Int) {
    erg chosen: u32 = if k == 0 { 4294967295 } else { 1 };
    println(int: chosen);
    chosen = case k { 0 => { 4294967294; }, _ => { if k == 1 { 4294967293; } else { 2; } }, };
    println(int: chosen);
    println(int: same(v: if k == 0 { if k == 1 { 3 } else { 4294967292 } } else { 4 }));
    println(int: given(k: k));
    erg held = Held { v: if k == 0 { 18446744073709551615 } else { 5 }, };
    println(int: held.v);
    held.v = case k { 0 => { case k { 0 => { 18446744073709551614; }, _ => 6, }; }, _ => 7, };
    println(int: held.v);
    erg cells = Array[u64, 2]();
    cells[1] = if k == 0 { 4294967296 } else { 8 };
    println(int: cells[1]);
    erg some = Option[u64].Some(if k == 0 { 4294967297 } else { 9 });
    case some { Option.Some(n) => { println(int: n); }, Option.None => { }, };
}
verb main() -> Int {
    places(k: 0);
    places(k: 1);
    return 0;
}
"#;

/// REQ-TYPE-0056, REQ-CG-0061
#[test]
fn a_wide_literal_that_ends_an_arm_arrives_at_its_place() {
    assert_prints(
        "wide-arms",
        WIDE_ARMS,
        "4294967295 4294967294 4294967292 -9223372036854775808 18446744073709551615 \
         18446744073709551614 4294967296 4294967297 1 4294967293 4 3000000000 5 7 8 9",
    );
}

/// A literal beside the number of a const generic parameter, which is a `Usize` in the instance,
/// and literals of an `i64` place that no `Int` holds, one of them under two signs.
const BESIDE: &str = r#"
verb counted[N: Usize](erg k: Int) -> Usize {
    erg one: Usize = case k { 0 => N, _ => 2, };
    erg block: Usize = case k { 0 => { N; }, _ => { 3; }, };
    erg chosen: Usize = if k == 0 { N } else { 4 };
    erg last: Usize = case k { 0 => { if k == 0 { N; } else { 5; } }, _ => 6, };
    return one * 1000 + block * 100 + chosen * 10 + last;
}
verb signed(erg k: Int) {
    erg far: i64 = case k { 0 => 3000000000, _ => 1, };
    erg twice: i64 = case k { 0 => -(-4294967301), _ => -1, };
    println(int: far);
    println(int: twice);
}
verb main() -> Int {
    println(int: counted[7](k: 0));
    println(int: counted[7](k: 1));
    signed(k: 0);
    signed(k: 1);
    return 0;
}
"#;

/// REQ-CG-0061, REQ-CG-0059
#[test]
fn a_literal_beside_a_const_generic_number_has_the_type_of_the_place() {
    assert_prints("literals-beside", BESIDE, "7777 2346 3000000000 4294967301 1 -1");
}

/// The operator `~` over a literal: over an `Int` in an `Int` place, and over a `u8` where the
/// literal says so.
const INVERTED: &str = r#"
struct Held { v: u8, }
verb given(erg k: Int) -> u8 { return case k { 0 => ~5u8, _ => { if k == 1 { ~0u8; } else { 7; } }, }; }
verb wide(erg k: Int) -> Int { return if k == 0 { ~5 } else { -(~5) }; }
verb main() -> Int {
    println(int: given(k: 0) as Int);
    println(int: given(k: 1) as Int);
    erg h = Held { v: ~1u8, };
    println(int: h.v as Int);
    println(int: wide(k: 0));
    println(int: wide(k: 1));
    return 0;
}
"#;

/// REQ-TYPE-0065
#[test]
fn an_inverted_literal_has_the_type_of_its_operand() {
    assert_prints("inverted-literals", INVERTED, "250 255 254 -6 6");
}

/// A pattern with a sign, with and without the type of the subject.
const SIGNED_PATTERNS: &str = r#"
verb narrow(erg x: i8) -> Int {
    return case x { -3i8 => 7, -128i8 => 8, -4 => 9, 5 => 10, _ => 1, };
}
verb wide(erg x: i64) -> Int {
    case x { -3000000000i64 => { return 20; }, _ => { return 2; }, };
}
verb main() -> Int {
    println(int: narrow(x: -3i8));
    println(int: narrow(x: -128i8));
    println(int: narrow(x: -4i8));
    println(int: narrow(x: 5i8));
    println(int: narrow(x: 3i8));
    println(int: wide(x: -3000000000i64));
    println(int: wide(x: 3i64));
    return 0;
}
"#;

/// REQ-TYPE-0072
#[test]
fn a_pattern_with_a_sign_matches_the_negative_value() {
    assert_prints("signed-patterns", SIGNED_PATTERNS, "7 8 9 10 1 20 2");
}

/// The type of a `case` of block arms, and a returned `Ok` or `Err` in the `if` that ends an arm.
const AGREED: &str = r#"
verb word(erg c: Int) {
    erg s = case c { 0 => { "zero"; }, 1 => { if c == 1 { "one"; } else { "none"; } }, _ => { "many"; }, };
    println(string: abs s);
    println(string: case c { 0 => { "z"; }, _ => { "m"; }, });
}
verb size(erg c: Int) -> Int {
    erg b = case c { 0 => { Buffer[4]; }, _ => { Buffer[5]; }, };
    return buffer_length(buffer: abs b);
}
verb checked(erg c: Int, erg a: Bool) -> Result[Int, String] {
    return case c {
        0 => { if a { Ok(2); } else if c == 1 { Ok(3); } else { Err("low"); } },
        1 => { if a { Ok(4); } else { return Err("left"); } },
        _ => Err("high"),
    };
}
verb shown(erg c: Int, erg a: Bool) -> Int {
    erg r = checked(c: c, a: a);
    return case dat r { Result.Ok(n) => n, Result.Err(text) => { println(string: abs text); 0; }, };
}
verb main() -> Int {
    word(c: 0);
    word(c: 1);
    word(c: 2);
    println(int: size(c: 0) * 10 + size(c: 1));
    println(int: shown(c: 0, a: true) * 10 + shown(c: 1, a: true));
    println(int: shown(c: 0, a: false) + shown(c: 1, a: false) + shown(c: 2, a: true));
    return 0;
}
"#;

/// REQ-TYPE-0067, REQ-TYPE-0068
#[test]
fn a_case_of_block_arms_hands_over_the_type_that_its_arms_agree_on() {
    assert_prints("case-agreed", AGREED, "zero z one m many m 45 24 low left high 0");
}

/// What stands beside the value of an arm: a statement before it, an arm that leaves in the middle
/// of its block, and the position that receives the whole.
const BESIDE_THE_VALUE: &str = r#"
verb size[T](erg v: T) -> Int { drop(v); return size_of[T]() as Int; }
verb note() { }
verb narrow(erg a: Bool, erg w: Int) -> Int {
    erg x: u8 = if a { println(int: if a { w } else { 7 }); 5 } else { 6 };
    return x as Int;
}
verb leaves(erg c: Int, erg a: Bool) -> Int {
    erg x: Int = case c {
        0 => { if a { 1; } else { return 7; note(); } },
        1 => { if a { 2; } else { { return 8; } } },
        2 => { if a { 3; } else { loop { return 9; } } },
        _ => 4,
    };
    return x;
}
verb sized(erg c: Int, erg p: u8) -> Int {
    return size(v: case c { 0 => { if p == 1u8 { p; } else { p; } }, _ => { return 9; }, });
}
verb main() -> Int {
    println(int: narrow(a: true, w: 300) * 10 + narrow(a: false, w: 300));
    println(int: leaves(c: 0, a: true) * 100 + leaves(c: 1, a: true) * 10 + leaves(c: 2, a: true));
    println(int: leaves(c: 0, a: false) * 100 + leaves(c: 1, a: false) * 10 + leaves(c: 2, a: false));
    println(int: sized(c: 0, p: 1) * 10 + sized(c: 1, p: 1));
    erg a = true;
    println(byte: if a { 3 } else { 4 });
    println(byte: case a { true => { 5; }, _ => 6, });
    return 0;
}
"#;

/// GitHub issues #286, #296, #297 and #298.
/// REQ-TYPE-0063, REQ-TYPE-0054, REQ-TYPE-0061, REQ-STD-0009
#[test]
fn an_arm_hands_over_its_value_alone() {
    assert_prints("beside-the-value", BESIDE_THE_VALUE, "300 56 123 789 19 3 5");
}

/// An owner whose type a pattern, a call or a `?` gave takes a new `Ok` or `Err`.
const REASSIGNED: &str = r#"
verb made(erg n: Int) -> Result[Int, Int] { if n == 0 { return Err(1); } return Ok(n); }
verb code(dat r: Result[Int, Int]) -> Int {
    return case dat r { Result.Ok(v) => v, Result.Err(e) => 100 + e, };
}
verb from_pattern() -> Int {
    erg o: Option[Result[Int, Int]] = Option[Result[Int, Int]].Some(made(n: 0));
    return case dat o {
        Option.Some(w) => { erg x = w; x = Ok(7); code(r: dat x); },
        Option.None => 50,
    };
}
verb same[T](dat t: T) -> T { return t; }
verb from_call() -> Int {
    erg r: Result[Int, Int] = Err(3);
    erg x = same(t: dat r);
    x = Ok(8);
    return code(r: dat x);
}
verb inner() -> Result[Result[Int, Int], Int] { return Ok(Ok(3)); }
verb from_try() -> Result[Int, Int] { erg x = inner()?; x = Err(9); return x; }
verb main() -> Int {
    erg tried = from_try();
    println(int: from_pattern());
    println(int: from_call());
    println(int: code(r: dat tried));
    return 0;
}
"#;

/// GitHub issue #330.
/// REQ-CG-0015, REQ-CG-0056
#[test]
fn an_owner_of_a_type_that_a_pattern_gave_takes_a_new_ok() {
    assert_prints("case-reassigned", REASSIGNED, "7 8 109");
}

/// The arms of a `case` whose value nobody receives: a verb that is written with `-> Void` hands
/// nothing over, as a verb without a result does.
const UNRECEIVED: &str = r#"
struct Page { b: Buffer, }
verb page() -> Page { return Page { b: Buffer[4], }; }
verb unit(erg n: Int) -> Void { println(int: n); }
verb note(erg n: Int) { println(int: n + 1); }
verb act(erg c: Int) -> Int {
    case c { 0 => unit(n: 10), 1 => note(n: 10), 2 => page(), _ => page(), };
    case c { 0 => 6, _ => unit(n: 20), };
    return 0;
}
verb main() -> Int { return act(c: 0) + act(c: 1) + act(c: 2); }
"#;

/// REQ-TYPE-0060, REQ-CLEAN-0098
#[test]
fn an_arm_that_hands_nothing_over_runs_beside_an_arm_that_makes_an_owner() {
    assert_prints("case-unreceived", UNRECEIVED, "10 11 20 20");
}
