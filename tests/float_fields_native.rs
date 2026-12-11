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
