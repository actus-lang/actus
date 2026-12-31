# ADR-0153: A Participant Handed Over on One Path

- Status: Accepted
- Date: 2026-12-22
- Scope: the join of the arms of an `if` and of a `case`; the release of an
  owner at the end of an arm; the diagnostics `E1061`, `E1173` and `E1820`;
  strict conformance (ADR-0041)
- Related: ADR-0016, ADR-0041, ADR-0125, ADR-0132, ADR-0133, ADR-0152

## Context

A conditional chooses one of several paths. After it the verb goes on with one
state for every participant, because Actus keeps no flag at run time that says
which path ran (ADR-0125, "Rejected alternative: drop flags"). REQ-OWN-0013
therefore made the arms of an `if` and of a `case` agree on the state of every
binding, and a disagreement was `E1061`.

Two disagreements were rejected that are no disagreement about what the verb
holds:

- an owner handed over on one arm and released with `drop` on another
  (`moved on one path, dropped on another`). On both paths the verb no longer
  holds the participant;
- an owner handed over on one arm and still held at the end of another
  (`moved on one path, still owned on another`).

Until ADR-0152 the second form was written with an early `return;`. A verb
that hands nothing to its caller has no `return` any more, so the form had no
accepted spelling at all:

```actus
verb route(dat packet: Buffer, erg urgent: Bool) {
    if urgent {
        send(packet: dat packet);
    } else {
        println(int: 8);
    }
}
```

## The model

The participants are the verb, which holds `packet` (a `dat` parameter: the
caller handed it over, so the verb is its owner), and `send`, which receives
it on one path.

- On the path through `send` the verb hands `packet` over. After the call the
  participant is moved: the verb does not hold it.
- On the other path nobody receives `packet`. The verb is still its owner
  where the arm ends, and an owner that ends releases what it holds. Nothing
  after the conditional may use `packet`, because one path has handed it
  over; so the last place where the verb can still act on it on this path is
  the end of the arm.
- After the conditional the question the join asks is "does the verb hold the
  participant?". On the first path the answer is no because it was handed
  over, on the second because it was released. The answer is the same.

So the rule is about what the owner holds, not about how it stopped holding
it. The release on the second path is an act of the owner, and the language
has a statement for that act: `drop(packet);`. The explicit form writes it.
The short form leaves it out, and means it.

Other languages are a comparison only. Rust reaches the same run-time
behaviour with a hidden flag per value and a release at the end of the
enclosing scope; Actus keeps no flag, releases at the end of the arm, and has
a statement that says so.

## Decision

### One state after the conditional

- [REQ-OWN-0109] The arms of an `if` or a `case` that stay (REQ-OWN-0097)
  agree on an owner when each of them ends with the owner not held: handed
  over (moved) on some arms, released (`drop`) on the others. After the
  conditional the owner is in one state: the verb does not hold it. This
  replaces the `E1061` "moved on one path, dropped on another" of an `if` and
  of a `case`.

### The explicit form and the short form

- [REQ-OWN-0110] The explicit form: every arm that stays either hands the
  participant over or releases it with `drop(name);`. It is accepted in every
  conformance mode.
- [REQ-OWN-0111] The short form: an owner that at least one arm that stays
  ends (hands over or drops) and that another arm that stays still holds where
  it ends, whole or in part, is released at the end of each arm that still
  holds it. The program means exactly the explicit form, with these
  statements written by the compiler:
  - `drop(name);` is the last statement of the arm. When the arm ends in an
    expression that is its value, the statement stands directly before that
    expression, because no statement can follow the value of an arm. The
    value of an arm is an expression without `;` at the end of the block of
    an `if`, the last expression statement of the block of an arm of a `case`
    whose value is used (REQ-TYPE-0019), or the one expression that an arm of
    such a `case` is written as. An arm of a `case` that is written as one
    expression becomes a block: the statements and then the expression when
    the expression is the value of the arm, the expression and then the
    statements when the `case` is a statement. The last statement of an arm
    of a conditional that is a statement is no value, whatever its type, and
    neither is the one expression of an arm of a `case` statement. A
    conditional is a statement only when nothing takes its value: one that
    stands as an operand (the condition of an `if` or of an `else if`, the
    subject of a `case`, an index, an operand of an operator, an argument, a
    field or a payload of a value that is built) has its value used, also
    inside an expression statement (REQ-OWN-0017). An `if` statement that is
    the value of an arm of a `case` whose value is used hands the value over
    through its own arms: the statements are written in each of its arms
    that stay.
  - An `if` without `else` gets an `else` arm that holds only these
    statements.
  - An `else if` is the conditional it is: the statements are written in each
    of its arms that stay and in the `else` that it lacks.
  - Several owners released in one arm are released last declared first.
- [REQ-OWN-0112] The short form is the explicit form. The analysis writes the
  `drop` statements of REQ-OWN-0111 into the program and judges that program,
  and code generation lowers that program (REQ-CG-0053). The result of the
  analysis, the exit lists, the generated code and the behaviour at run time
  are those of the explicit form: the release runs once, where the statement
  stands, before the owners that the arm declared are released at the end of
  the arm. Nothing is released at the end of the verb for such an owner, and
  no flag is kept.
  The place of a statement is found in the program as it is written: a `?`, or
  a part that is made before one that leaves, is part of the value or of the
  expression that holds it, also where the analysis makes a statement of its
  own of it, and an `else if` with a `?` is the conditional it is.
- [REQ-OWN-0113] Every rule of an explicit `drop` holds for the statement the
  compiler writes, so the short form never accepts a program whose explicit
  form is rejected. Where `drop(name);` at that place is rejected, the
  conditional is rejected with `E1061`, at the conditional, and the message
  gives the reason of the rejected `drop`: the owner is frozen by a view that
  is still live there, it is an arena whose references or placed
  owners are live, or the value of the arm, which is evaluated after the
  release, still uses it. The message says where the statement stands: at
  the end of the path, or before the value of the path. The author then
  writes the release where it is allowed. The conditional is judged this way
  also when the first fault that the analysis finds stands behind it, such as
  a binding that keeps a view of the owner through the value of the arm: the
  statements are written and the program is judged with them. A fault that
  the program has with and without the statements is reported as it is; a
  fault that comes with them is reported as this rule says.

### Which participants

- [REQ-OWN-0114] The rule applies to the owners the verb holds that the
  program names: `erg` bindings, including the bindings of a pattern, and
  `erg` and `dat` parameters, declared before the conditional (REQ-OWN-0085).
  An `abs` or `ins` participant is never handed over and never released by
  the verb, so the rule does not reach it. A binding that the analysis made
  for a part of a statement has no name to write in a `drop`; a disagreement
  about it stays `E1061`. A scalar is a value, not a participant (ADR-0126):
  no arm hands it over and nothing is released for it, so no statement is
  written for it, and a `drop` of a scalar on one path only stays `E1061`.
  A generic verb is judged with its participant as an owner. In an instance
  of the verb at a scalar type the arms need not agree on that participant
  (REQ-CLEAN-0053): the instance releases nothing for it, and after the
  conditional the name is dropped when an arm that stays dropped it.

### What stays `E1061`

- [REQ-OWN-0115] The arms still have to agree on everything else, and a
  disagreement is `E1061` as before:
  - access: an owner frozen by a view, or lent, on one path only;
  - parts: an owner that is partly moved on one path and whole on another, or
    partly moved in different parts, when no arm ends the whole owner. When an
    arm ends the whole owner, an arm that holds it in part releases the parts
    it still holds (REQ-OWN-0111), as an explicit `drop` of a partly moved
    owner does (ADR-0016);
  - the right operand of `&&` and `||` (REQ-OWN-0018), which is no arm;
  - the paths that leave a loop and the entry and the iterations of a loop
    (REQ-OWN-0050). A conditional in the body of a loop is joined by this
    ADR; the state it leaves is then judged by the rules of the loop, which
    do not change: an owner declared before the loop that an iteration ends
    is rejected as before;
  - an `abs` binding of a conditional that makes a fresh owner on one path
    only (ADR-0146).
- An arm that leaves the verb or the loop takes no part in the join
  (REQ-OWN-0097); nothing is written into it. The arms of a returned
  conditional (`return if ...;`, `return case ...;`) leave the verb, so an
  owner that such an arm still holds is released when the verb is left, after
  the value of the arm is computed, and strict mode reports nothing; the same
  conditional bound first releases it before the value of the arm.

### After the conditional

- [REQ-OWN-0116] After a conditional whose arms ended an owner in different
  ways, handed over on one path and released on another, in the explicit and
  in the short form, no path holds the owner. Every later use is rejected
  with `E1173`; the message names the owner and says that it was handed over
  on one path of the conditional and released on another. An assignment gives
  the owner a value again (ADR-0132). When every arm handed the owner over,
  a later use stays `E1005`; when every arm released it, `E1006`.

### Strict conformance

- [REQ-OWN-0117] In strict mode (`--strict`, ADR-0041) the short form is an
  error, `E1820`: the message names the owner and the conditional and tells
  the author to write `drop(name);` on the path that still holds the owner.
  The explicit form passes. `actus check --strict`, `actus build --strict` and
  `actus test --strict` read the releases that the analysis wrote
  (REQ-OWN-0112) and report each of them in the production source files of the package and in the entry file,
  at the place of the path that still holds the owner: the block that the
  statement ends, the `if` that lacks an `else`, or the expression that the
  arm of a `case` is. Each message says what to write at its place, so a
  program in which every message was followed is in the explicit form: an
  `else if` chain gets one finding for each of its blocks that stay and one
  for the `else` that it lacks. The check runs after the program is valid,
  like the other strict package checks. `actus test --strict` analyses the
  package from its root file as `actus check --strict` does, before it runs a
  test; a root file that is not valid is what `actus check` reports.

### Where the rule is implemented

The join of the arms (`Analyzer::join_arms`) decides, for every owner
declared before the conditional, whether the arms agree (REQ-OWN-0109), need
a release (REQ-OWN-0111) or disagree (REQ-OWN-0115). When a release is
needed, the analysis records the conditional, the arm and the owner, goes on
with the owner not held, and at the end, or at its first fault, writes the
statements into the program (`semantic::implied_releases`) and analyses the
result again. The analysis of the program that holds every statement is the
one whose model is returned. A fault that only the analysis of the written
program finds is a fault of a statement the compiler wrote; it is reported
as REQ-OWN-0113 says.

### Diagnostics

- `E1061` keeps its meaning. It no longer reports the two states of the
  context of this ADR for an `if` or a `case`; it reports the short form whose
  release is not allowed, with the reason.
- `E1173` is new: the use of an owner that a conditional handed over on one
  path and released on another. `E1005` says "moved" and `E1006` says
  "dropped"; neither is true on every path.
- `E1820` is new, in the range that ADR-0041 reserves for strict ownership
  rules (`E1820` to `E1829`): the short form in strict mode.

## Consequences

- A verb that hands nothing to its caller can hand a participant over on one
  path only; the text of `E1172` ("choose what runs with `if` and `else`") is
  true for this shape too.
- Programs that were `E1061` are accepted outside strict mode: an `if` or a
  `case` that moves or drops an owner on some arms only. The owner is
  released at the end of the other arms and cannot be used after the
  conditional.
- A release that the author did not write runs at the end of an arm. Strict
  mode, the mode for code that must show every release, rejects the short
  form, and the guide recommends the explicit form.
- An arm whose value uses the participant must release it explicitly after
  the last use; the short form releases before the value.
