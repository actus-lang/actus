//! The places that give a contextual `Ok` or `Err` its type (ADR-0136), and the values of a
//! variant with a slot of the type `Void` in the places that hold them (ADR-0154). Each program
//! runs on every back end that is built in, under valgrind when it is installed.
#![cfg(unix)]

#[path = "codegen/checked_runs.rs"]
mod checked_runs;
#[path = "codegen/cli_objects.rs"]
mod cli_objects;

use checked_runs::{assert_prints, assert_project_prints};

/// What `read` gives of a `Result`: the payload of `Ok`, and ten times that of `Err`.
const READ: &str = "
verb read(dat r: Result[Int, Int]) -> Int {
    return case dat r { Result.Ok(v) => v, Result.Err(e) => e * 10, };
}
";

fn assert_reads(label: &str, program: &str, expected: &str) {
    assert_prints(label, &format!("{READ}{program}"), expected);
}

/// The argument of a constructor is received by the payload slot that it stands for: of an
/// `Option` and a `Result`, of an enum of the program, by its name or by its place, in an enum
/// with type parameters, and where a conditional is the argument.
///
/// REQ-TYPE-0015, REQ-CG-0015
#[test]
fn a_payload_slot_gives_a_contextual_constructor_its_type() {
    let program = "
enum Slot[T, U] { Full(T, U), Named { a: U, none: Void, b: T }, Empty, }
verb of_a_conditional(erg k: Int) -> Int {
    erg o = Option[Result[Int, Int]].Some(if k == 0 { Ok(3) } else if k == 1 { Err(4) } else { return 9; });
    return case dat o { Option.Some(r) => read(r: dat r), Option.None => 0, };
}
verb both(dat slot: Slot[Result[Int, Int], Result[Void, Buffer]]) -> Int {
    return case dat slot {
        Slot.Full(r, q) => read(r: dat r) + length(q: dat q),
        Slot.Named { a: q, b: r } => read(r: dat r) + length(q: dat q),
        Slot.Empty => 0,
    };
}
verb length(dat q: Result[Void, Buffer]) -> Int {
    return case dat q { Result.Ok() => 100, Result.Err(b) => buffer_length(buffer: abs b) as Int * 100, };
}
verb main() -> Int {
    erg nested = Result[Result[Int, Int], Int].Ok(Err(5));
    println(int: case dat nested { Result.Ok(r) => read(r: dat r), Result.Err(e) => e, });
    println(int: of_a_conditional(k: 0)); println(int: of_a_conditional(k: 1)); println(int: of_a_conditional(k: 2));
    println(int: both(slot: dat Slot[Result[Int, Int], Result[Void, Buffer]].Full(Ok(7), Err(Buffer[3]))));
    println(int: both(slot: dat Slot[Result[Int, Int], Result[Void, Buffer]].Named(b: Err(2), a: Ok())));
    return 0;
}
";
    assert_reads("payload-slots", program, "50 3 40 9 307 120");
}

/// The name that a pattern binds is an owner of the type of its payload slot, in its arm alone,
/// so a value assigned to it is built at that type; two arms may bind one name at two types.
///
/// REQ-TYPE-0015, REQ-CG-0015
#[test]
fn a_binding_of_a_pattern_gives_an_assigned_constructor_its_type() {
    let program = "
enum W { One(Result[Int, Int]), Two(Result[Bool, Int]), Both(Void, Result[Void, Int], Int), }
verb renewed(dat w: W, dat last: Result[Bool, Int]) -> Int {
    erg n = case dat w {
        W.One(r) => { r = Err(7); read(r: dat r); },
        W.Two(r) => { r = Ok(true); case dat r { Result.Ok(v) => if v { 1 } else { 2 }, Result.Err(e) => e, }; },
        W.Both(q, m) => { q = Err(3); case dat q { Result.Ok() => 1, Result.Err(e) => e * 10 + m, }; },
    };
    last = Ok(false);
    return n * 10 + case dat last { Result.Ok(v) => if v { 1 } else { 2 }, Result.Err(e) => e, };
}
verb taken() -> Int {
    erg o = Option[Result[Int, Int]].Some(Ok(6));
    erg r = case dat o { Option.Some(v) => v, Option.None => { return 4; }, };
    r = Err(2);
    return read(r: dat r);
}
verb main() -> Int {
    println(int: renewed(w: dat W.One(Ok(1)), last: dat Err(3)));
    println(int: renewed(w: dat W.Two(Err(1)), last: dat Err(3)));
    println(int: renewed(w: dat W.Both(Ok(), 4), last: dat Err(3)));
    println(int: taken());
    return 0;
}
";
    assert_reads("pattern-bindings", program, "702 12 342 20");
}

/// A role method receives its arguments at the types of its parameters, for a receiver of a
/// type that performs the role and for one of a type parameter that is bounded by it.
///
/// REQ-TYPE-0015, REQ-CG-0015
#[test]
fn a_parameter_of_a_role_method_gives_a_contextual_constructor_its_type() {
    let program = "
role Put { verb put(abs self: Self, dat r: Result[Int, Int]) -> Int; }
struct S { n: Int, }
perform Put for S { verb put(abs self: S, dat r: Result[Int, Int]) -> Int { return read(r: dat r) + self.n; } }
verb via[T: Put](abs t: T) -> Int { return put(self: abs t, r: dat Ok(4)) * 100 + put(self: abs t, r: dat Err(2)); }
verb main() -> Int {
    erg s = S { n: 1, };
    println(int: put(self: abs s, r: dat Ok(7)));
    println(int: via(t: abs s));
    return 0;
}
";
    assert_reads("role-methods", program, "8 521");
}

/// Two roles declare a method of one name. The receiver says which role acts: the bound of its type
/// parameter, the role of a dynamic object, or the role that the contents of a box perform.
///
/// REQ-TYPE-0015, REQ-CG-0015
#[test]
fn the_role_of_the_receiver_gives_a_contextual_constructor_its_type() {
    let program = "import { open std::boxed, };
role Take { verb take(abs self: Self, dat r: Result[Int, Int]) -> Int; }
role Give { verb take(abs self: Self, dat r: Result[Bool, Int]) -> Int; }
struct S { v: Int, }
struct Z { v: Int, }
struct W[T] { erg t: T, }
perform Take for S { verb take(abs self: S, dat r: Result[Int, Int]) -> Int { return case dat r { Result.Ok(n) => n, Result.Err(n) => n, }; } }
perform Give for Z { verb take(abs self: Z, dat r: Result[Bool, Int]) -> Int { return case dat r { Result.Ok(b) => if b { 2 } else { 9 }, Result.Err(n) => n, }; } }
verb bound[T: Take, U: Give](erg t: T, abs w: W[U]) -> Int {
    abs seen = ref t;
    return take(self: abs w.t, r: dat Ok(true)) * 10 + take(self: abs seen, r: dat Ok(1));
}
verb first(abs t: dynamic Take) -> Int { return take(self: abs t, r: dat Ok(3)); }
verb second(abs t: dynamic Give) -> Int { return take(self: abs t, r: dat Ok(true)); }
verb lent(abs t: Boxed[Z]) -> Int { return take(self: abs t, r: dat Ok(true)); }
meta effect(\"allocation\")
verb main() -> Int {
    erg s = S { v: 1, };
    erg w = W[Z] { t: Z { v: 1, }, };
    println(int: bound(t: erg S { v: 1, }, w: abs w));
    println(int: first(t: abs s) * 10 + second(t: abs w.t));
    erg boxed = box(value: dat Z { v: 1, });
    case dat boxed { Result.Ok(b) => { println(int: lent(t: abs b)); }, Result.Err(_) => { println(int: 98); }, };
    return 0;
}
";
    assert_project_prints("receiver-role", &[("src/main.act", program)], "21 32 2");
}

/// `P[Int]` and `P[Bool]` are two types of one declaration, and each performs a role of its own.
///
/// GitHub issue #351.
/// REQ-TYPE-0015, REQ-CG-0015
#[test]
fn the_type_arguments_of_the_receiver_say_which_role_gives_a_constructor_its_type() {
    let program = "import { open std::boxed, };
role Take { verb take(abs self: Self, dat r: Result[Int, Int]) -> Int; }
role Give { verb take(abs self: Self, dat r: Result[Bool, Int]) -> Int; }
struct P[T] { v: T, }
struct S { v: Int, }
struct Z { v: Int, }
struct H { p: P[Bool], q: P[Int], }
perform Take for Option[Int] { verb take(abs self: Option[Int], dat r: Result[Int, Int]) -> Int { return 1; } }
perform Give for Option[Bool] { verb take(abs self: Option[Bool], dat r: Result[Bool, Int]) -> Int { return 2; } }
perform Take for P[Int] { verb take(abs self: P[Int], dat r: Result[Int, Int]) -> Int { return 3; } }
perform Give for P[Bool] { verb take(abs self: P[Bool], dat r: Result[Bool, Int]) -> Int { return 4; } }
perform Take for Boxed[S] { verb take(abs self: Boxed[S], dat r: Result[Int, Int]) -> Int { return 5; } }
perform Give for Z { verb take(abs self: Z, dat r: Result[Bool, Int]) -> Int { return 6; } }
verb lent(abs t: Boxed[Z], abs u: Boxed[S]) -> Int { return take(self: abs t, r: dat Ok(true)) * 10 + take(self: abs u, r: dat Ok(1)); }
verb held(abs h: H) -> Int { return take(self: abs h.p, r: dat Ok(true)) * 10 + take(self: abs h.q, r: dat Ok(1)); }
meta effect(\"allocation\")
verb run() -> Result[Int, BoxedError] {
    erg z = box(value: dat Z { v: 1, })?;
    erg s = box(value: dat S { v: 1, })?;
    return Ok(lent(t: abs z, u: abs s));
}
meta effect(\"allocation\")
verb main() -> Int {
    erg a: Option[Int] = Option[Int].Some(1);
    erg b: Option[Bool] = Option[Bool].Some(true);
    println(int: take(self: abs a, r: dat Ok(1)) * 10 + take(self: abs b, r: dat Ok(true)));
    println(int: held(h: abs H { p: P[Bool] { v: true, }, q: P[Int] { v: 1, }, }));
    erg r = run();
    println(int: case dat r { Result.Ok(n) => n, Result.Err(_) => 98, });
    return 0;
}
";
    assert_project_prints("receiver-arguments", &[("src/main.act", program)], "12 43 65");
}

/// The `Err` of a `?` leaves the verb as its tag alone when the `Result` of the verb stores no
/// payload, whatever the `Result` that was tried stores, in an instance as in the verb.
///
/// REQ-CG-0056
#[test]
fn the_err_of_a_try_is_a_tag_in_a_verb_whose_result_stores_nothing() {
    let program = "
verb number(erg k: Int) -> Result[Int, Void] { if k == 0 { return Ok(3); } return Err(); }
verb held(erg k: Int) -> Result[Buffer, Void] { if k == 0 { return Ok(Buffer[4]); } return Err(); }
verb statement(erg k: Int) -> Result[Void, Void] { number(k: k)?; return Ok(); }
verb bound(erg k: Int) -> Result[Void, Void] { erg b = held(k: k)?; drop(b); return Ok(); }
verb instance[E](dat r: Result[Int, E]) -> Result[Void, E] { r?; return Ok(); }
verb shown(dat r: Result[Void, Void]) -> Int { return case dat r { Result.Ok() => 1, Result.Err() => 2, }; }
verb main() -> Int {
    println(int: shown(r: dat statement(k: 0)) * 10 + shown(r: dat statement(k: 1)));
    println(int: shown(r: dat bound(k: 0)) * 10 + shown(r: dat bound(k: 1)));
    println(int: shown(r: dat instance[Void](r: dat number(k: 0))) * 10 + shown(r: dat instance[Void](r: dat number(k: 1))));
    return 0;
}
";
    assert_prints("try-void", program, "12 12 12");
}

/// A variant with a slot without bytes is written into a box like every other: the owners
/// beside that slot are parts of the box, which are read there and released with it.
///
/// REQ-CG-0056
#[test]
fn a_box_holds_a_variant_with_a_slot_without_bytes() {
    let program = "import { open std::boxed, };
struct Nothing { }
enum P[T] { Both(Void, Buffer, T, Nothing), Named { none: Void, s: Buffer }, Nil, }
struct H[T] { erg p: P[T], k: Int, }
verb nothing_new() -> Nothing { return Nothing { }; }
meta effect(\"allocation\")
verb held[T](dat o: Option[T]) -> Result[Int, BoxedError] {
    return case dat o {
        Option.Some(x) => {
            erg d = box(value: dat H[T] { p: P[T].Both(Buffer[6], x, nothing_new()), k: 3, })?;
            erg n = case abs d.p { P.Both(b, _, _) => buffer_length(buffer: abs b) as Int, P.Named { s: _ } => 1, P.Nil => 0, };
            d.p = P[T].Named(s: Buffer[2]);
            Ok(n * 10 + d.k);
        },
        Option.None => Ok(0),
    };
}
meta effect(\"allocation\")
verb main() -> Int {
    erg a = held[Int](o: dat Option[Int].Some(4));
    erg b = held[Void](o: dat Option[Void].Some());
    println(int: case dat a { Result.Ok(n) => n, Result.Err(_) => 98, });
    println(int: case dat b { Result.Ok(n) => n, Result.Err(_) => 98, });
    return 0;
}
";
    assert_project_prints("boxed-void", &[("src/main.act", program)], "63 63");
}
