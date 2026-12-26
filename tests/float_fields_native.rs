//! A float is a scalar like an integer, so a field, an element and a payload hold one. Every
//! program runs on every back end, under valgrind when it is installed.
#![cfg(unix)]

#[path = "codegen/checked_runs.rs"]
mod checked_runs;
#[path = "codegen/cli_objects.rs"]
mod cli_objects;

/// REQ-COPY-0017
#[test]
fn a_float_is_held_in_a_field_an_element_and_a_payload() {
    let program = "
struct P { n: u8, v: f32, erg b: Buffer, w: f64, }
struct Q { erg p: P, a: Array[f64, 3], }
enum K { A(f32), B { x: f64, y: f32, }, C, }
verb mk(erg v: f32) -> P { return P { n: 1u8, v: v, b: Buffer[2], w: 1.5, }; }
verb minus(abs p: P) -> f64 { return -p.w; }
verb get(abs k: K) -> f64 { return case abs k { K.A(v) => 4.0, K.B(x: x, y: y) => x, K.C => 0.0, }; }
verb low(abs k: K) -> f32 { return case abs k { K.A(v) => v, K.B(x: x, y: y) => y, K.C => 0.0f32, }; }
verb may(erg n: Int) -> Result[f64, Int] { if n > 2 { return Result[f64, Int].Err(n); } return Result[f64, Int].Ok(2.25); }
verb both(erg n: Int) -> Result[f64, Int] { erg a = may(n: n)?; return Result[f64, Int].Ok(-a); }
verb say(erg v: f64, erg w: f64) -> Int { if v < w { return 1; } if w < v { return 2; } return 0; }
verb say32(erg v: f32, erg w: f32) -> Int { if v < w { return 1; } if w < v { return 2; } return 0; }
verb main() -> Int {
  erg q = Q { p: mk(v: 2.5f32), a: Array[f64, 3](), };
  q.a[1] = 3.5; println(int: say(v: minus(p: abs q.p), w: -1.5));
  q.p.w = q.a[1]; q.p.v = 1.25f32;
  erg ks = Array[K, 2](); ks[0] = K.A(1.0f32); ks[1] = K.B(x: 6.5, y: 2.0f32);
  println(int: say(v: minus(p: abs q.p), w: -3.5)); println(int: say(v: get(k: abs ks[1]), w: 6.5)); println(int: say(v: get(k: abs ks[0]), w: 4.0));
  println(int: say32(v: low(k: abs ks[0]), w: 1.0f32)); println(int: say32(v: low(k: abs ks[1]), w: 2.0f32));
  println(int: say32(v: q.p.v, w: 1.25f32));
  erg r = both(n: 1); println(int: case abs r { Result.Ok(v) => say(v: v, w: -2.25), Result.Err(e) => e, });
  erg s = both(n: 3); println(int: case abs s { Result.Ok(v) => 9, Result.Err(e) => e, });
  erg o = Option[f32].Some(0.5f32); erg p = Option[f64].None;
  println(int: case abs o { Option.Some(v) => say32(v: v, w: 0.5f32), Option.None => 1, });
  println(int: case abs p { Option.Some(v) => 9, Option.None => 4, });
  return 0; }
";
    checked_runs::assert_prints("floats", program, "0 0 0 0 0 0 0 0 3 0 4");
}

/// A float that is lent is changed where it stands: a binding, a field, an element, and through
/// the verb that lends it on.
///
/// REQ-COPY-0017, REQ-COPY-0029
#[test]
fn a_float_is_lent() {
    let program = "
struct P { a: f64, erg b: Buffer, c: f32, }
verb set(ins x: f64) { x = 4.5; }
verb put(ins x: f64, erg y: f64) { x = y; }
verb pass(ins x: f64) { put(x: ins x, y: 2.5); }
verb low(ins x: f32, erg n: Int) { if n > 1 { x = 0.5f32; } else { x = -x; } }
verb say(erg v: f64, erg w: f64) -> Int { if v < w { return 1; } if w < v { return 2; } return 0; }
verb say32(erg v: f32, erg w: f32) -> Int { if v < w { return 1; } if w < v { return 2; } return 0; }
verb main() -> Int {
    erg x: f64 = 1.5;
    set(x: ins x); println(int: say(v: x, w: 4.5));
    pass(x: ins x); println(int: say(v: x, w: 2.5));
    erg p = P { a: 1.5, b: Buffer[1], c: 2.0f32, };
    set(x: ins p.a); println(int: say(v: p.a, w: 4.5));
    low(x: ins p.c, n: 1); println(int: say32(v: p.c, w: -2.0f32));
    low(x: ins p.c, n: 2); println(int: say32(v: p.c, w: 0.5f32));
    erg r = Array[f64, 3]();
    pass(x: ins r[1]); println(int: say(v: r[1], w: 2.5)); println(int: say(v: r[0], w: 2.5));
    return 0;
}
";
    checked_runs::assert_prints("lent-floats", program, "0 0 0 0 0 0 1");
}

/// A float literal without a suffix is the `f32` that its field, payload or element holds.
///
/// REQ-TYPE-0087, REQ-CG-0058
#[test]
fn a_float_literal_is_the_f32_of_its_slot() {
    let program = "
struct P { v: f32, n: Int, }
enum Bad { Bad, }
enum K { A(f32), R(Result[f32, Bad]), }
verb same(erg v: f32, erg w: f32) -> Int { if v == w { return 1; } return 0; }
verb low(abs k: K) -> f32 {
    return case abs k { K.A(v) => v, K.R(r) => case abs r { Result.Ok(v) => v, Result.Err(_) => 0.5f32, }, };
}
verb main() -> Int {
    erg p = P { v: 1.5, n: 4, };
    println(int: same(v: p.v, w: 1.5f32) + p.n);
    p.v = 2.25;
    println(int: same(v: p.v, w: 2.25f32) + p.n);
    erg plain = K.A(3.5);
    println(int: same(v: low(k: abs plain), w: 3.5f32));
    erg nested = K.R(Ok(4.5));
    println(int: same(v: low(k: abs nested), w: 4.5f32));
    erg cells = Array[f32, 2](); cells[1] = 5.5;
    println(int: same(v: cells[1], w: 5.5f32) + same(v: cells[0], w: 0.0));
    erg some = Option[f32].Some(6.5);
    println(int: case some { Option.Some(v) => same(v: v, w: 6.5f32), Option.None => 0, });
    return 0;
}
";
    checked_runs::assert_prints("float-literals-in-slots", program, "5 5 1 1 2 1");
}
