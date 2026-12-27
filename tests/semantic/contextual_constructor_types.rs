//! The type of an `Ok` and an `Err` that name none (ADR-0136): the `Result` of the place that
//! receives them, in every form that a place has, and no type where no place receives a value.
use crate::explicit_receiver_parity::assert_outcome;

const PRELUDE: &str = "struct Page { b: Buffer, } struct Cell[T] { r: Result[T, Int], n: Int, } \
     enum Pair[T] { Both(Result[T, Int], Int), } \
     struct Seen[T] { r: Result[abs T, Int], } struct Task { n: Int, } \
     verb one(erg n: Int) -> Result[Int, Int] { if n > 5 { return Err(n); } return Ok(n); } \
     verb wrap[T](dat item: T) -> Result[T, Int] { return Ok(item); } \
     verb kept(dat r: Result[Int, Int], erg n: Int) -> Int { drop(r); return n; } \
     verb both[T](dat a: T, dat r: Result[T, Int], erg n: Int) -> Int { drop(a); drop(r); return n; } \
     role Put { verb put(abs self: Self, dat r: Result[u8, Int], erg n: Int) -> Int; } \
     perform Put for Task { verb put(abs self: Task, dat r: Result[u8, Int], erg n: Int) -> Int \
     { drop(r); return self.n + n; } } \
     verb put(abs self: Page, dat r: Result[Bool, Bool], erg n: Int) -> Int { drop(r); return n; } ";

fn assert_judged(body: &str, expected: &str) {
    let source = format!(
        "{PRELUDE} verb act(erg k: Int, abs t: Task, abs p: Page) -> Result[Int, Int] {{ {body} }} \
         verb main() -> Int {{ return 0; }}"
    );
    assert_outcome(&source, &source, expected);
}

/// REQ-TYPE-0094
#[test]
fn a_place_gives_an_ok_and_an_err_their_type() {
    for body in [
        "erg r: Result[u8, Int] = Ok(3); drop(r); return Ok(k);",
        "erg r = one(n: k); r = Err(4); return r;",
        "erg r = wrap(item: k + 1); r = Ok(6); return r;",
        "erg r = wrap(item: 3u8); r = Ok(6); drop(r); return if k > 0 { Ok(1) } else { Err(2) };",
        "erg c = Cell[u8] { r: Ok(3), n: 1, }; c.r = Err(k); return Ok(c.n);",
        "erg o = Option[Result[u8, Int]].Some(Ok(3)); drop(o); return Ok(k);",
        "return Ok(both(a: dat 3u8, r: dat Ok(4), n: k));",
        "return Ok(put(self: abs t, r: dat Ok(3), n: k));",
        "return Ok(put(self: abs p, r: dat Ok(true), n: k));",
        "erg s = Seen[Page] { r: Ok(p), }; drop(s); return Ok(k);",
    ] {
        assert_judged(body, "accepted");
    }
}

/// The step that a leaving arm or a `?` makes of the value before it is received by the same
/// place, whichever callee the call takes and whatever form reads the result of the call.
///
/// REQ-TYPE-0094, REQ-TYPE-0079
#[test]
fn a_place_gives_the_type_before_a_part_that_leaves() {
    let leaves = "if k > 0 { return Ok(1); } else { 2 }";
    for call in [
        "kept(r: dat Ok(3), n: LEAVES)",
        "both(a: dat 3u8, r: dat Ok(4), n: LEAVES)",
        "both[u8](a: dat 3, r: dat Err(4), n: LEAVES)",
        "put(self: abs t, r: dat Ok(3), n: LEAVES)",
        "put(self: abs p, r: dat Ok(true), n: LEAVES)",
        "put(self: abs Task { n: 1, }, r: dat Ok(3), n: LEAVES)",
        "Task { n: kept(r: dat Ok(3), n: LEAVES), }.n",
    ] {
        let call = call.replace("LEAVES", leaves);
        for form in ["return Ok(CALL);", "erg n = CALL as u8; return Ok(n as Int);"] {
            assert_judged(&form.replace("CALL", &call), "accepted");
        }
        for form in
            ["if CALL > 3 { return Ok(4); } return Ok(5);", "println(int: CALL); return Ok(k);"]
        {
            assert_judged(&form.replace("CALL", &call), "accepted");
        }
    }
    let other = "return Ok(put(self: abs t, r: dat Ok(true), n: LEAVES));";
    assert_judged(&other.replace("LEAVES", leaves), "E1043");
    for body in [
        "erg c = Cell[u8] { r: Ok(3), n: one(n: k)?, }; return Ok(c.n);",
        "erg c = Pair[u8].Both(Err(3), one(n: k)?); drop(c); return Ok(k);",
    ] {
        assert_judged(body, "accepted");
    }
}

/// REQ-TYPE-0094, REQ-TYPE-0063
#[test]
fn an_ok_and_an_err_that_no_place_receives_have_no_type() {
    for body in [
        "Ok(1); return Ok(k);",
        "Err(k)?; return Ok(k);",
        "erg n = Ok(1)?; return Ok(n);",
        "erg n = (if k > 0 { Ok(5) } else { Err(6) })?; return Ok(n);",
        "erg n = case k { 1 => Ok(5), _ => Err(6), }?; return Ok(n);",
        "erg r = Ok(1); drop(r); return Ok(k);",
        "erg n: Int = Ok(1); return Ok(n);",
        "return Ok(k + Ok(1));",
    ] {
        assert_judged(body, "E1067");
    }
    assert_judged("Result[Int, Int].Err(k)?; return Ok(k);", "accepted");
}

/// REQ-TYPE-0094, REQ-TYPE-0087
#[test]
fn a_payload_of_another_type_is_refused_in_every_place() {
    for body in [
        "erg r: Result[u8, Int] = Ok(true); drop(r); return Ok(k);",
        "erg r = wrap(item: 3u8); r = Ok(\"a\"); drop(r); return Ok(k);",
        "return Ok(both(a: dat 3u8, r: dat Ok(true), n: k));",
        "return Ok(put(self: abs t, r: dat Ok(true), n: k));",
        "return Err(\"a\");",
    ] {
        assert_judged(body, "E1043");
    }
}

/// The label `self` names the participant that acts, and a constructor has none.
///
/// GitHub issue #332.
/// GitHub issue #334.
/// REQ-TYPE-0095, REQ-TYPE-0092
#[test]
fn a_role_method_may_have_the_name_of_a_constructor() {
    let program = |body: &str| {
        format!(
            "struct Task {{ n: Int, }} role Ends {{ verb Ok(abs self: Self) -> Result[Int, Int]; \
             verb Err(ins self: Self, erg n: Int) -> Int; }} perform Ends for Task {{ \
             verb Ok(abs self: Task) -> Result[Int, Int] {{ return Ok(self.n); }} \
             verb Err(ins self: Task, erg n: Int) -> Int {{ self.n = n; return n; }} }} \
             verb act(erg t: Task) -> Result[Int, Int] {{ {body} }} \
             verb main() -> Int {{ return 0; }}"
        )
    };
    for (body, expected) in [
        ("return Ok(self: abs t);", "accepted"),
        ("erg r = Ok(self: abs t); r = Ok(4); return r;", "accepted"),
        ("erg n = Ok(self: abs t)?; return Err(n);", "accepted"),
        ("return Ok(Err(self: ins t, n: 3));", "accepted"),
        ("return Err(self: ins t, n: 3);", "E1026"),
        ("return Err(self: abs t, n: 3);", "E1016"),
    ] {
        let source = program(body);
        assert_outcome(&source, &source, expected);
    }
}

/// One program with a verb of a small and of a capital first letter.
///
/// REQ-TYPE-0096
#[test]
fn the_first_letter_of_a_verb_changes_no_judgement() {
    let prelude = "struct Count { n: Int, } struct Cell { n: Int, } \
         verb one(erg n: Int) -> Result[Int, Int] { if n > 5 { return Err(n); } return Ok(n); } \
         verb made(erg n: Int) -> Result[Cell, Int] { if n > 5 { return Err(n); } \
         return Ok(Cell { n: n, }); } \
         role Step { verb NAMEr(ins self: Self, erg m: Int); } \
         perform Step for Count { verb NAMEr(ins self: Count, erg m: Int) { self.n = m; } } \
         verb NAMEb(ins n: Int, erg m: Int) { n = n + m; } \
         verb NAMEt(dat c: Cell) -> Int { return c.n; } \
         verb NAMEs(erg n: Int, erg m: Int) -> Int { return n + m; } ";
    for (body, expected) in [
        ("erg c = Count { n: 1, }; NAMEb(n: ins c.n, m: one(n: 3)?); return Ok(c.n);", "E1016"),
        ("erg n = 1; NAMEb(n: ins n, m: one(n: 3)?); return Ok(n);", "E1016"),
        ("erg c = Count { n: 1, }; NAMEr(self: ins c, m: one(n: 3)?); return Ok(c.n);", "E1016"),
        ("return Ok(NAMEt(c: dat made(n: 3)?));", "E1010"),
        ("return Ok(NAMEs(n: one(n: 3)?, m: one(n: 4)?));", "E1016"),
        ("return Ok(NAMEs(n: k + 1, m: if k > 0 { return Ok(1); } else { 2 }));", "accepted"),
    ] {
        for first in ["v", "V"] {
            let source = format!(
                "{prelude} verb act(erg k: Int) -> Result[Int, Int] {{ {body} }} \
                 verb main() -> Int {{ return 0; }}"
            );
            let source = source.replace("NAME", first);
            assert_outcome(&source, &source, expected);
        }
    }
}

/// The number that a role method takes has the type of its parameter, also when a verb of the same
/// name takes one of another type.
///
/// REQ-OWN-0136
#[test]
fn a_number_for_a_role_method_has_the_type_of_its_parameter() {
    let program = |take: &str| {
        format!(
            "struct A {{ n: Int, }} struct B {{ n: Int, }} \
             role Take {{ verb take(abs self: Self, abs k: u8) -> Int; }} \
             perform Take for A {{ verb take(abs self: A, abs k: u8) -> Int {{ \
             return self.n + k as Int; }} }} \
             verb take(abs self: B, abs k: Int) -> Int {{ return self.n + k; }} \
             verb act(abs a: A, abs b: B) -> Int {{ return {take}; }} \
             verb main() -> Int {{ return 0; }}"
        )
    };
    for (take, expected) in [
        ("take(self: abs a, k: abs 5)", "accepted"),
        ("take(self: abs b, k: abs 500)", "accepted"),
        ("take(self: abs a, k: abs 500)", "E1068"),
    ] {
        let source = program(take);
        assert_outcome(&source, &source, expected);
    }
}
