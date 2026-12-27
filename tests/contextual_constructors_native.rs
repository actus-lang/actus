//! The places that give a contextual `Ok` or `Err` its type (ADR-0136), and the values of a
//! variant with a slot of the type `Void` in the places that hold them (ADR-0154). Each program
//! runs on every back end that is built in, under valgrind when it is installed.
#![cfg(unix)]

#[path = "codegen/checked_runs.rs"]
mod checked_runs;
#[path = "codegen/cli_objects.rs"]
mod cli_objects;

use checked_runs::{assert_prints, assert_project_prints, check_error};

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

/// An assignment builds the `Ok` at the type of the place as it is judged: of a binding whose name
/// another scope has, of a generic verb whose type argument only the analysis finds, and of a role
/// method that shares its name with a verb.
///
/// REQ-TYPE-0094, REQ-CG-0015
#[test]
fn an_assigned_constructor_has_the_type_of_the_judged_place() {
    let program = "
struct A { v: Int, }
role Load { verb load(abs self: Self) -> Result[u8, Int]; }
perform Load for A { verb load(abs self: A) -> Result[u8, Int] { return Ok(1); } }
verb load(erg n: Int) -> Result[Int, Int] { return Ok(n); }
verb small(dat r: Result[u8, Int]) -> Int { return case dat r { Result.Ok(n) => 1000 + n as Int, Result.Err(e) => e, }; }
verb wrap[T](dat item: T) -> Result[T, Int] { return Ok(item); }
verb arms(erg c: Bool) -> Int {
    if c { erg b = load(n: 1); b = Ok(400); return read(r: dat b); }
    erg k = 3u8; erg b = wrap(item: k + 1); b = Ok(5); return small(r: dat b);
}
verb main() -> Int {
    println(int: arms(c: true)); println(int: arms(c: false));
    { erg b: Result[u8, Int] = Ok(3); println(int: small(r: dat b)); }
    erg k = 300; erg b = wrap(item: k + 1); b = Ok(500); println(int: read(r: dat b));
    erg a = A { v: 1, };
    erg q = load(self: abs a); q = Ok(9); println(int: small(r: dat q));
    erg w = load(n: 3); w = Err(4); println(int: read(r: dat w));
    return 0;
}
";
    assert_reads("assigned", program, "400 1005 1003 500 1009 40");
}

/// The value before a part that leaves is a step of its own, and has the type of the parameter
/// that it stands for: of a verb, of an instance and of the method of the role that acts.
///
/// REQ-TYPE-0094, REQ-TYPE-0079, REQ-CG-0015
#[test]
fn a_constructor_before_a_part_that_leaves_has_the_type_of_its_parameter() {
    let program = "
struct A { n: Int, }
struct B { n: Int, }
struct F[T] { r: Result[T, Int], n: Int, }
role Put { verb put(abs self: Self, dat r: Result[Int, Int], erg n: Int) -> Int; }
perform Put for A { verb put(abs self: A, dat r: Result[Int, Int], erg n: Int) -> Int { return read(r: dat r) + self.n * n; } }
verb put(abs self: B, dat r: Result[u8, Bool], erg n: Int) -> Int { drop(r); return self.n; }
verb both[T](dat a: T, dat r: Result[T, Int], erg n: Int) -> Int { drop(a); return case dat r { Result.Ok(_) => n, Result.Err(e) => e + n, }; }
verb one(erg n: Int) -> Result[Int, Int] { if n > 5 { return Err(n); } return Ok(n); }
verb role_step(erg k: Int) -> Result[Int, Int] { erg a = A { n: 100, }; return Ok(put(self: abs a, r: dat Ok(700), n: if k > 5 { return Err(k); } else { k })); }
verb field_step(erg k: Int) -> Result[Int, Int] { erg f = F[u8] { r: Ok(8), n: one(n: k)?, }; return Ok(case f.r { Result.Ok(v) => v as Int + f.n, Result.Err(e) => e, }); }
verb leaving_step(erg k: Int) -> Int { return both(a: dat 3u8, r: dat Err(50), n: if k > 5 { return 9; } else { k }); }
verb main() -> Int {
    println(int: read(r: dat role_step(k: 2))); println(int: read(r: dat role_step(k: 6)));
    println(int: read(r: dat field_step(k: 2))); println(int: read(r: dat field_step(k: 6)));
    println(int: leaving_step(k: 2)); println(int: leaving_step(k: 6));
    return 0;
}
";
    assert_reads("steps", program, "900 60 10 60 52 9");
}

/// A slot that observes gets the address of the owner that the payload names, also when a
/// conditional chooses the owner, and the owner stays with the caller.
///
/// REQ-TYPE-0094, REQ-VIEW-0109
#[test]
fn a_constructor_observes_the_owner_that_its_payload_names() {
    let program = "
struct A { erg b: Buffer, }
struct V[T] { erg r: Result[abs T, Int], }
verb seen(dat r: Result[abs A, Int]) -> Int { return case dat r { Result.Ok(v) => buffer_length(buffer: abs v.b) as Int, Result.Err(e) => e, }; }
verb peek[T](abs x: T) -> Result[abs T, Int] { return Ok(x); }
verb by_if(abs k: Int, abs x: A, abs y: A) -> Result[abs A, Int] { return Ok(if k > 0 { x } else { y }); }
verb by_case(abs k: Int, abs x: A, abs y: A) -> Result[abs A, Int] { return Ok(case k { 1 => x, _ => if k > 5 { y } else { return Err(9); }, }); }
verb main() -> Int {
    erg p = A { b: Buffer[4], }; erg q = A { b: Buffer[6], };
    println(int: seen(r: dat by_if(k: 1, x: abs p, y: abs q))); println(int: seen(r: dat by_if(k: 0, x: abs p, y: abs q)));
    println(int: seen(r: dat by_case(k: 1, x: abs p, y: abs q))); println(int: seen(r: dat by_case(k: 7, x: abs p, y: abs q)));
    println(int: seen(r: dat by_case(k: 2, x: abs p, y: abs q)));
    erg v = V[A] { r: Ok(p), }; println(int: seen(r: dat v.r));
    erg b = peek(x: abs p); b = Ok(q); println(int: seen(r: dat b));
    println(int: buffer_length(buffer: abs p.b) as Int + buffer_length(buffer: abs q.b) as Int);
    return 0;
}
";
    assert_prints("observed", program, "4 6 4 6 9 4 6 10");
}

/// `Ok` and `Err` with the label `self` call the role method, and without it they are constructors,
/// also in the body of the method itself.
///
/// GitHub issue #332.
/// GitHub issue #334.
/// REQ-TYPE-0095
#[test]
fn a_role_method_named_as_a_constructor_is_called() {
    let program = "
struct Task { n: Int, }
role Ends { verb Ok(abs self: Self) -> Result[Int, Int]; verb Err(ins self: Self, erg n: Int) -> Int; }
perform Ends for Task {
    verb Ok(abs self: Task) -> Result[Int, Int] { if self.n > 5 { return Err(self.n); } return Ok(self.n + 1); }
    verb Err(ins self: Task, erg n: Int) -> Int { self.n = n; return n + 1; }
}
verb ended(abs t: Task) -> Result[Int, Int] { return Ok(self: abs t); }
verb tried(abs t: Task) -> Result[Int, Int] { return Ok(Ok(self: abs t)? * 100); }
verb main() -> Int {
    erg t = Task { n: 2, };
    println(int: read(r: dat ended(t: abs t))); println(int: read(r: dat tried(t: abs t)));
    println(int: Err(self: ins t, n: 7)); println(int: read(r: dat tried(t: abs t)));
    return 0;
}
";
    assert_reads("role-names", program, "3 300 8 70");
}

/// A verb with a capital first letter is an action like every other: its arguments are evaluated
/// in the written order, and what it borrows is lent before the part that leaves.
///
/// REQ-TYPE-0096
#[test]
fn a_verb_with_a_capital_first_letter_runs_like_every_other() {
    let program = "
struct Count { n: Int, }
role Add { verb Added(ins self: Self, erg m: Int) -> Int; }
perform Add for Count { verb Added(ins self: Count, erg m: Int) -> Int { self.n = self.n + m; return self.n; } }
verb tell(erg n: Int) -> Int { println(int: n); return n; }
verb Pair(erg a: Int, erg b: Int) -> Int { return a * 10 + b; }
verb Bump(ins n: Int, erg m: Int) { n = n + m; }
verb ordered(erg k: Int) -> Int { return Pair(a: tell(n: 1), b: if k > 5 { return 4; } else { tell(n: 2) }); }
verb lent(erg k: Int) -> Int { erg c = Count { n: 1, }; Bump(n: ins c.n, m: if k > 5 { return 50; } else { 3 }); return c.n; }
verb acted(erg k: Int) -> Int { erg c = Count { n: 1, }; erg x = Added(self: ins c, m: if k > 5 { return 50; } else { 3 }); return c.n * 10 + x; }
verb main() -> Int {
    println(int: ordered(k: 1)); println(int: ordered(k: 6));
    println(int: lent(k: 1)); println(int: lent(k: 6));
    println(int: acted(k: 1)); println(int: acted(k: 6));
    return 0;
}
";
    assert_prints("capital-verbs", program, "1 2 12 1 4 4 50 44 50");
}

/// The number for a role method is made at the type of its parameter beside a verb of the same
/// name with another one.
///
/// REQ-OWN-0136
#[test]
fn a_number_is_made_for_the_role_method_that_takes_it() {
    let program = "
struct A { n: Int, }
struct B { n: Int, }
role Take { verb take(abs self: Self, abs k: u8) -> Int; }
perform Take for A { verb take(abs self: A, abs k: u8) -> Int { return self.n + k as Int; } }
verb take(abs self: B, abs k: Int) -> Int { return self.n + k; }
verb main() -> Int {
    erg a = A { n: 1, }; erg b = B { n: 2, };
    erg x = take(self: abs a, k: abs 5); erg y = take(self: abs b, k: abs 500);
    println(int: x); println(int: y);
    return 0;
}
";
    assert_prints("role-numbers", program, "6 502");
}

/// A `?` and a statement that drops the value receive no `Result`, so the result of the verb gives
/// no type there. For an `Err` before a `?` the message names the form that leaves the verb.
///
/// REQ-TYPE-0094, REQ-TYPE-0063
#[test]
fn an_ok_and_an_err_that_no_place_receives_are_rejected() {
    let returned = "write `return Err(...);`";
    let written = "use `Result[T, E].Ok(...)`";
    for (statement, message) in [
        ("if k > 5 { Err(k)?; } return Ok(k);", returned),
        ("erg n = if k > 5 { Err(k)? } else { k }; return Ok(n);", returned),
        ("Ok(1); return Ok(k);", written),
        ("erg n = Ok(k)?; return Ok(n);", written),
        ("erg n = (if k > 5 { Ok(k) } else { Err(k) })?; return Ok(n);", written),
    ] {
        let program = format!(
            "verb act(erg k: Int) -> Result[Int, Int] {{ {statement} }} \
             verb main() -> Int {{ return 0; }}"
        );
        let errors = check_error(&[("src/main.act", &program)]);
        assert!(errors.contains("error[E1067]"), "{statement}: {errors}");
        assert!(errors.contains(message), "{statement}: {errors}");
    }
}
