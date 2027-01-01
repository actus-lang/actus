# ADR-0133: Conditional Values in Expressions

## Status

Accepted.

## Context

An `if` or a `case` is an expression (ADR-0049): `erg x = if c { 1 } else
{ 2 };`. Code generation lowers it in two ways today. Where the conditional is
the whole value of a `return`, of a binding or of an assignment, or an operand
of an arithmetic or comparison operator in one of them, a statement hoists it
into a binding and lowers it with real branches. Everywhere else, in an
argument, a field, an index, a unary operand, `x = if ...` or a condition, an
`if` is lowered as a select that computes both branch values, and a `case` is
not lowered at all (bug #145). The matrix of every form in every position, run
on both back ends against a statement-level `if` as the oracle, shows:

| Form, in an argument-like position | Today |
| --- | --- |
| `if` of calls, `if true { side(n: 1) } else { side(n: 2) }` | correct only because the untaken branch is folded away |
| `if` of calls with a dynamic condition | both calls run: `1 2` instead of `1` |
| `if` whose untaken branch indexes out of bounds, divides by zero or overflows | the untaken branch traps, exit status 101 |
| `if true { c = 5; 1 } else { 2 }` | the statement `c = 5` is silently dropped |
| the same `if` with a dynamic condition | build error, scalar branches must be pure tail expressions |
| any `case` | build error, the backend does not support `case-expression` |
| any `if` with statements inside `erg x = ...` when a branch writes an outer scalar | llvm keeps the write of the last branch lowered; Cranelift fails to build (bug #146) |

The same forms are correct where a statement hoists them, with one exception:
a branch that assigns, adds to or lends a scalar declared outside it, which
fails in a binding, in an operand and, for the compound assignment and the
loan, in a `return` (bug #146). A nested `if` inside a conditional's value
stays a select. A separate defect with no conditional value in it, an `ins`
loan of an outer scalar inside an `if` statement, fails to build as well (bug
#147); stage 3 fixes it with the merge of the state that a branch leaves, which
it shares with bug #146.

Aggregate conditionals are decided already: ADR-0129 keeps an aggregate `if` or
`case` argument rejected until code generation lowers it, and accepts the value
bound first.

## Decision

The argument comes from the role model. An `if` or a `case` is an action with
alternatives: of the participants of its branches, the taken branch is the only
one that acts.

### The final rule

[REQ-CG-0009] The branch that is not taken takes no part in the action:
nothing it would read, index, divide, add, call or print happens, and nothing
in it can trap. A conditional value evaluates every branch eagerly, as a
select, only when every branch value is a literal or the read of a binding and
no branch has a statement. Every other conditional value is lowered with
branches, so that only the taken branch runs.

[REQ-CG-0010] A statement of the taken branch runs exactly once, and a
participant that a branch writes, by assignment, compound assignment or an
`ins` loan, is in the state that branch left it in after the conditional. A
scalar declared outside the conditional carries that state out of the branch
like any other participant; a statement is never dropped and the state of the
last branch lowered never replaces the state of the branch taken.

[REQ-CG-0011] A conditional value is accepted in every expression position of
a scalar value: a `return`, a binding, an assignment, an argument of a verb, a
method or an intrinsic, an operand, a field, a payload, an index, a condition
and the value of a branch of another conditional.

Code generation keeps REQ-CG-0010 the way an `if` statement does. The
participants that a branch writes, the scalars it assigns, adds to or lends as
`ins`, are named before the branches are lowered; every branch starts from the
state the participants had before the conditional, and hands the state it left
them in to the point where the branches meet, which takes one parameter for
each participant. The statements after the conditional see the participants in
the state of the branch that was taken. The same naming covers the `ins` loan
of a scalar in a branch of an `if` statement, of a `case` arm and of a loop
body (bug #147), and the right operand of `&&` and `||` that holds a
conditional value.

Rust and C evaluate the operands of a conditional expression eagerly only when
the language says so; here the model decides, and the model says that the
untaken alternative is not a participant.

### Rejections (E1150, retired)

Code generation did not meet the rules above everywhere at first. Until it
did, the analyzer rejected each form that it would miscompile or fail to
build, so that no program that passes `check` fails in code generation. Stage
1 of bug #145 rejected three families, S1, S2 and S3; stage 2 lowered S1 and
S2, stage 3 lowered S3, and stage 4 lowered S4, the last one. Nothing is
rejected any more, so `E1150` is retired: its number stays in the `RETIRED`
list of the registry (ADR-0123), `actus explain E1150` says that it is retired,
and no later diagnostic takes it.

[REQ-DIAG-0007, retired by ADR-0133] A conditional value in a place or with a
shape that code generation does not lower as the final rule says is rejected
with `E1150`, at the `if` or `case`, and the message says "yet" while a later
change lifts the restriction. Lifted by stage 4: no form is rejected.

[REQ-DIAG-0008, retired by ADR-0133] S1. A `case` value is rejected as an
argument or another nested expression (a field, a payload, an index, a unary
operand, a parenthesized argument, the argument of an argument) and as the
value of a branch of an `if` value that is not returned. Lifted by stage 2,
the lowering of expression positions with branches (bug #145): every
conditional value outside a branch is now bound before its statement.

[REQ-DIAG-0009, retired by ADR-0133] S2. An `if` value is rejected in a
nested expression as above, as the value of `x = if ...`, in a condition or an
operand of `&&` or `||` in one, and as the value of a branch of another
conditional that is not returned, when a branch has a statement before its
value or a branch value is more than a literal or the read of a binding: a
call, an index, an arithmetic expression, a field read. Lifted by stage 2, the
lowering of expression positions with branches. The test
`touch(slot: ins s.a, n: if true { s.b = Buffer[2]; 1 } else { 2 });` in
tests/semantic/loans.rs, a write to a field that the `ins` loan of the call
does not cover inside an `if` value in an argument, was replaced by the form
`touch(slot: ins s.a, n: bump(b: ins s.b));` while S2 held; stage 2 returned
the old form to tests/semantic/loans.rs as an accepted test next to the
current one, and both tests are kept.

[REQ-DIAG-0010, retired by ADR-0133] S3. An `if` value is rejected when a
branch that does not end the verb or the loop assigns, adds to or lends as
`ins` a scalar binding declared outside the branch, wherever the `if` value
stands: in a binding, an operand, an argument, `x = if ...`, a condition. In a
`return` the compound assignment and the loan are rejected and the plain
assignment is accepted. Lifted by the merge of the state that the branches
leave (bug #146, stage 3); lifted by stage 3 (bugs #146, #147). The write of a
field, an array element or a buffer, a local declared inside the branch,
`print` and a call statement are not rejected.

[REQ-DIAG-0012, retired by ADR-0133] S4. A conditional value is rejected inside
a branch of another conditional value that is not returned: as the value of the
branch, as an expression of a statement of the branch, or in the condition of
an `else if` of it. An `if` of literals and binding reads and a `case` that is
the value of a `case` arm were not rejected. Lifted by stage 4 (bug #145): the
branches of a conditional value are lowered as blocks. A conditional value in a
branch is bound inside that branch, before the value or the statement that
holds it, and lowered with branches of its own there, so it acts only when the
branch is taken. The `case` that is the value of a `case` arm is bound in the
arm in the same way. The condition of an `else if` that holds a conditional
value becomes an `else` block that binds it, so that it is evaluated only when
the earlier conditions fail. The state that each level writes is merged at its
own meeting point (REQ-CG-0010), so the statements after the outer conditional
see the state of the path that was taken.

[REQ-DIAG-0011, retired by ADR-0133] The analyzer accepts every other
conditional value. With nothing rejected, the acceptance is REQ-CG-0011, which
the tests of tests/semantic/conditional_values.rs and
tests/conditional_values_cli.rs cite.

## Consequences

- No program that passes `check` is miscompiled or fails in code generation
  because of a conditional value. The programs that did were rejected with
  `E1150` while stages 1 to 3 lowered them; stage 4 lowers the last of them and
  `E1150` is retired, so every conditional value is accepted.
- Every use of a conditional value in library/std, examples/, benchmarks/ and
  the tests keeps compiling.
- REQ-CG-0009, REQ-CG-0010 and REQ-CG-0011 are tested natively on every back
  end in the positions of tests/conditional_values_cli.rs, with a conditional
  value inside a branch of another one in tests/conditional_values_cli/nested.rs.
- The S4 tests, the semantic test that rejected a conditional inside a branch
  and the CLI test that checked the `E1150` text, became tests that run the
  same programs on both back ends, and a test that `actus explain E1150`
  reports the code as retired.
- The constants that held the S1 and S2 programs in
  tests/semantic/conditional_values.rs became the native tests of
  tests/conditional_values_cli.rs, which run the same programs and compare
  their output with the output of the value bound first.
- The branches of a conditional value are blocks: a branch that holds a
  conditional value or another statement with branches of its own is lowered
  by the general block lowering and falls through to a block that receives its
  value, so the nested conditional runs only when the branch is taken.
- Code generation binds every conditional value before its statement, in
  source order of the evaluation, and the right operand of `&&` and `||` that
  holds one is evaluated by an `if` statement, so that it runs only when the
  left operand does not decide.

## Alternatives Considered

- **Lower them in code generation now.** Hoist every conditional value into a
  binding evaluated with real branches in every position, merge the scalars
  that the branches write, and reject nothing. It is the final rule. It is
  left for later because it changes the lowering of both back ends, and
  evaluation order against other arguments has to be kept, which does not fit
  one change.
- **Reject only what miscompiles silently.** It would leave the build errors
  of the other forms, which breaks "no program that passes `check` fails in
  code generation".
- **Reject every conditional value outside a binding.** It would reject forms
  that are correct today, such as `1 + if ...` with calls.

## 2026-12-09: a `return` in an arm of a `case` value (bug #225)

A `case` value with a block arm that returns, such as
`erg x: Result[u8, Int] = case c { true => { return Ok(7); }, false => Ok(3), };`
in a verb that returns `Result[i64, Int]`, was rejected by `check` with
`E1026`: the `Ok` of the `return` was built at the type of the `case` instead
of the verb's return type. A `return` leaves the verb whatever arm it stands
in, so the arm takes no part in the value of the `case`, and its `return`
hands the verb's result over. The normalization now builds it at the verb's
return type (ADR-0136, REQ-TYPE-0015, REQ-CG-0015), so the conditional value
is accepted in that position as REQ-CG-0011 says, and the lowering, which
already treated such an arm as one that diverges, runs it on both back ends.

## 2026-12-09: an arm of a conditional value that leaves (bug #226)

`erg x: Result[u8, Int] = if c { return Ok(7); } else { Ok(3) };` passed
`check` and stopped code generation with "if value branch requires a tail
expression" on both back ends. The lowering of an `if` value accepted an arm
without a value only as the `else` arm of an owner and only when it ended with
`return`; the `then` arm, an arm of an `else if` chain, and an arm that ended
with `break` or `continue` were lowered as arms with a value. The `case` value
had the same gap for an arm that ends with `break` or `continue`, with "case
value block requires a tail expression". In the role model the arm that leaves
the verb or the loop is an alternative that does not take part in the value:
when it is taken, its exit acts and the conditional hands nothing over; when
it is not taken, it runs nothing (REQ-CG-0009). Every arm of an `if` value or a
`case` value whose last statement is `return`, `break` or `continue` is now
lowered as such an exit, from the state the scalars had before the
conditional, and only the other arms meet at the merge (REQ-CG-0010,
REQ-CG-0011). The forms covered are an `if` value in an owner, an assignment,
an operand, an `else if` chain and the arm of another conditional value.
Newly built: these programs, which `check` already accepted. No program
changes from accepted to rejected.

## 2026-12-09: the guard of an arm of a `case` value (bug #239)

`erg r = case n { 5 if false => 2, _ => 3, };` printed 2 on both back ends. A
`case` value that a binding or an assignment receives, and so every `case`
value this ADR hoists into a binding (an operand, an argument, the value of a
branch of an `if`), was lowered arm by arm on its pattern alone: the guard of
an arm was never evaluated, and the first arm whose pattern matched was taken.
A `case` in a `return` or as a statement already honoured the guard. The arm of
a `case` value now evaluates its guard after binding its payload, as a `case`
statement does, and a failed guard goes on to the next arm (REQ-OWN-0012); the
arm that is not taken takes no part in the action (REQ-CG-0009). No language
rule changes and `check` is unchanged; only the generated code of a guarded arm
of a `case` value changes.

## 2026-12-09: a guarded wildcard arm that is not the last (bug #240)

`case m { _ if m != busy => 1, _ => 2, }` passed `check` and stopped code
generation on both back ends with "enum case payload or pattern has no neutral
lowering contract yet". Code generation matched a wildcard only as the last
arm; a wildcard that stands before other arms has a guard, and was not lowered
at all, in a `case` value, a `case` statement, a `return` or a loop. A wildcard
now matches every subject wherever it stands, and its guard decides whether
the arm is taken (REQ-PARSE-0001, REQ-OWN-0012), for an integer, an enum with
or without payloads, an `Option` and a `Result` subject alike. Newly built:
these programs, which `check` already accepted. No language rule changes.

## 2026-12-10: an owner that a branch of an `if` value replaces (bug #276)

`erg v = if full { page = blank(); 1 } else { 2 };` passed `check` and stopped
code generation on both back ends. The branch that replaces `page` leaves it
active with the new value, the other branch leaves it active with the old one,
and after the conditional `page` is what the taken branch left (REQ-CG-0010).
Only the scalars that a branch writes were carried out of the branches; a
struct, an array, an enum and a `Buffer` now are too, as they were out of an
`if` statement and a `case`. Newly built: these programs. No language rule
changes.

## 2026-12-10: a read of a conditional value belongs to its arms

```actus
println(int: (case k { 1 => p, _ => q(), }).count);
```

The read is one action. It takes part with the value of the arm that is taken:
on the first path it observes the owner `p`, on the second it reads a value
that `q` has just made. The analysis saw one value instead, the value of the
whole `case`, which nothing holds, and released it after the read: `p` was
released there and again by its own owner. Where code generation bound the
conditional first, the same expression moved `p` and was rejected with
`E1061`. One expression had two meanings, by where it stood.

[REQ-CG-0036] A read of a conditional value by a path of fields and elements
belongs to the arms of the conditional: `(case k { 1 => p, _ => q(), }).count` is
`case k { 1 => p.count, _ => q().count, }`, for an `if`, for a nested
conditional and for an arm that is a block, whose last expression is read
before the owners of the block end. The value of a block arm of a `case` is read
alike whether it is written with a `;` or without (REQ-TYPE-0060 in ADR-0148),
and so is the value of an `if` that ends the block (REQ-OWN-0111 in ADR-0153), so
`(case k { 1 => { p; }, _ => { q(); }, }).count` is the same read. Until
2026-12-24 the form with a `;` was no read of the arm: the read had the type of
the whole value, or took the owner out of the arm. Each arm then follows the rules of a read
of what the arm names or makes: the read of a scalar only observes an owner, a
field that is taken moves out of its owner, and a value that the arm makes is a
temporary of the arm (REQ-CLEAN-0040, REQ-CLEAN-0090). The arms choose one
participant, so what they name or make has one type (REQ-TYPE-0059 in ADR-0148).

The expression is written that way before the analysis, so no later phase sees
a read of a conditional. Only the path is written once for each arm: a path
neither acts nor declares a name. Nothing that acts is written twice, so an
element whose index acts (`(if c { p } else { q })[next()]`) is read from the
value that is chosen, once that is bound to a view of its own, on the path that
reaches it: in the arm, in the right operand of `&&` or `||`, or in the condition
of the `else if` that it stands in.

[REQ-OWN-0139] A call that observes an element observes it where it lies, and the value
around it stays whole and active until the action ends. A conditional chooses that value
before the action, so in `look(o: abs (if c { arr() } else { arr() })[1])` a step of the
statement holds what the arm made, the call observes the element in it, and the value ends
once, after the call. Arms that name owners lend them to the step as
`abs v = ref if c { p } else { q };` does: the owners stay readable, and they are frozen until
the scope of the statement ends. The arms agree on who holds the value: when one names an owner and another makes a
value, the value would end on one path only, and no element of it is observed (`E1010`). A
number is no participant and is read in the arm (REQ-CG-0036). (Added 2026-12-28,
GitHub issue #420: the element was read in the arm, which would have moved it out of its array, so the call was
`E1010`, although it was accepted with an index that acts.)

What the analysis finds at a place of a verb, the exits of a scope, a release, what
a conditional observes, the instance that a call reaches, is found again by
that place. Two places that a rewriting made alike would share one answer.

- [REQ-CG-0044] Every block, exit, assignment, conditional and call of a verb
  that is analysed stands at a place of its own. A rewriting writes nothing twice
  that can be such a place, and the code that the compiler generates gives each
  statement a place; the compiler checks both and stops when it finds two alike.

A participant of an action is not read but takes part in it, so it is chosen
before the action: `abs v = ref if c { p } else { q };`, then
`tell(s: abs v)`. A conditional in the place of an argument or of the receiver
of a role method stays `E1061` or `E1016`, unless its arms make the value.

Newly accepted: a read of a scalar through a conditional whose arms name
owners, wherever it stands (`erg z = 1 + (case k { 1 => p, _ => q, }).count;`
was `E1061`). Newly rejected:
a field that is taken out of the owner that one arm names
(`(case k { 1 => p, _ => q, }).t` is `E1061`, and `E1010` when `p` is only
observed); both freed the value twice.

## 2026-12-10: a call hands each argument to the parameter its label names

`digits(b: 1, a: 2)` handed 1 to `a`: the analysis matches an argument to the
parameter of its label, and code generation passed the arguments in the order
they were written.

[REQ-CG-0037] The arguments of a call are evaluated in the order they are
written, and each is handed to the parameter that its label names.

## 2026-12-10: every part is evaluated once, in the order it is written

`c + bump(x: ins c)? * 10` was 66 and must be 61: `c` is 1 where it is written,
and `bump` adds 5 to it afterwards. A part that has to run before its statement,
a conditional value or a `?`, was moved in front of it, and a part written
before it was bound first only when it looked as if it had an effect. The read
of a scalar, a field, an index of an assigned element and a literal inside a
literal did not, and what followed changed them. An `&&` or an `||` in an
argument, an assignment or an operand evaluated both operands. The subject of a
`case` was evaluated once for each arm.

A scalar is a value (ADR-0126): the action reads it where it is written. A
participant is not read there. Its place is named, and the participant takes
part, in the role that the place is named with, when the action acts.

[REQ-CG-0038] Every part of a statement is evaluated once, in the order it is
written, whether the part beside it is a plain value, a conditional value, a
`?` or both: the operands of an operator, the arguments of a call, the fields
of a literal, the payload of a constructor, the base and the index of an
element, the indexes of an assigned place and the value that it takes, the
bounds of a `for` and the subject of a `case`. A compound assignment reads its
target before it evaluates its value: an index outside the target stops the
program before the value is evaluated. What is written before a part that runs
in a step of its own is settled before that step: a value (a scalar or a `String`, also one
given to a parameter, an element, an `enum` without payloads) is read and held,
whatever the step does, and what a field or a payload takes over is taken. Only
a participant, named with its role or observed, waits for the action
(REQ-CG-0039).

[REQ-CG-0039] An action takes the participants that its arguments name when it
acts, after every part of the statement was evaluated, and an assignment takes
its place then, which is when an index outside that place stops the program: `look(p: abs p, n: poke(p: ins p))` observes what `poke` left,
and `two(p: dat p, n: poke(p: ins p))` hands that value over. A part that
borrows or replaces a participant that an earlier part names is therefore a
step of its own. The place may be the contents of a box, whose block the
earlier part must not keep.

[REQ-CG-0071] Reading a place to compare it hands nothing over: the place keeps
its value, also when a later part of the comparison may leave the verb. An
operand of `==` or `!=` is no participant that takes part in an action, so what
was read of it is a value, and nothing of it is released.

[REQ-CG-0040] The right operand of `&&` and `||` is an alternative, like the
arm of an `if`: it is evaluated only when the left operand does not decide, in
every position.

What an earlier part means when a later one changes its participant, and what
the analysis says about it today:

| written first | changed by a later part | |
| --- | --- | --- |
| a scalar, also as `abs c` | `ins c`, or assigned in an arm | read before the change |
| an argument `abs p` or `dat p` | `ins p` | the action sees the changed `p` |
| an argument `ins p` | `ins p` | `E1065` |
| an argument `dat p` | any use of `p` | accepted before the action, `E1005` after it |
| a field or a payload that takes `p` over | any use of `p` | `E1005`, with or without a `?` in a later field |
| a field that observes `p` | `ins p` | `E1016` or `E1035` |
| a scalar | its participant is handed over in any role and any form, or its arena ends | read before |
| an `enum` without payloads, as `abs m` or as an operand of `==` | `ins m`, or any other change | read before the change, because it is passed as one word |

No program changes its check result. The order of evaluation of the programs
above changes to the one written.

## 2026-12-10: the state that a condition leaves

`if bump(x: ins x) > 100 { x = 0; }` left `x` as it was before the condition:
the branches started from the state that the participants had before the
condition was evaluated, not from the one that it left. So did the arms of a
`case` whose subject lends a participant. The right operand of an `&&` in a
condition that lends a scalar did not build, and neither did an `else if` chain
whose branches assign different participants
(`if a { y = 1; } else if b { x = 2; }`). What a conditional value inside an
expression of a loop assigned was lost at the end of the iteration. All follow
from REQ-CG-0010, which now holds there as well. Newly built and newly right:
these programs. `check` is unchanged.

## 2026-12-10: a literal takes what it names where it is written

`S { a: p, n: load(x: abs p) }` is `E1005`: the field `a` takes `p`, and
nothing is there for the next field to observe. The same literal with
`load(x: abs p)?` was accepted, because the `?` became a step before the
literal and the field stayed behind it. The sibling that has a `?` says nothing
about the field.

- [REQ-OWN-0094] A field of a literal and a payload of a constructor take the
  owner that they name where they are written, whatever is written after them
  and whether it has a `?`.

Newly rejected: such a literal, or such a constructor, with a `?` in a later
part that uses the owner.

## 2026-12-10: the statements and the paths of an arm

- [REQ-PARSE-0007] An `if` at the start of a statement in an arm of an `if` that
  has a value is the value of the arm, or begins it, when the arm ends with it.
  Any other one is a statement, as it is in the body of a verb:
  `if c { if d { x = 1; } x + 1 } else { 2 }`. It was a syntax error, `E0003`.
  The block of a `case` arm gives its value with a last statement that ends
  with `;`, and an `if` in it is a statement.
- An arm is lowered as a block, so a `?` may stand in a conditional, a loop or
  an `if` statement inside it (REQ-TYPE-0010), and in the length of a buffer.
- An `else if` without a last `else`, or with an arm that does not leave, does
  not leave (REQ-OWN-0013). `if a { } else if b { return; } else { drop(p); }`
  was accepted because the whole `else` was taken to leave: `p` was released
  twice on its last path. The same chain with a move in its first branch leaked
  on another. Both are `E1061`, as the same `if` in an `else` block is. (Since
  ADR-0153 both are accepted, with the release of `p` written at the end of
  each path of the chain that still holds it.)
- `erg x = if c { return 1; } else { return 2; };` hands `x` nothing, so
  nothing is released. It passed `check` and did not build.
- The index of an assigned element is a part of the statement like any other
  (REQ-CG-0038), so a `?` in it leaves before the place changes:
  `a[load(n: 1)? + 1] = load(n: 2)?`. It was `E1016` when the value held no
  `?`, and an index that only contains its `?` beside one that does passed
  `check` and did not build.

Newly accepted are all of them but the third; newly rejected are
chains whose paths leave an owner in two states.

## 2026-12-24: a returned `case` with an arm that ends with a `loop` or a block

[REQ-CG-0063] In a returned `case` the arm that is taken hands its value to the
caller, whatever the other arms end with. `return` takes one participant, the
value of the arm that is taken, and an arm that leaves by itself hands nothing
over and takes no part in what the other arms do (REQ-CG-0009). `return case c {
0 => { loop { return 7; } }, _ => 2, };` passed `check`, and the program
stopped with "a path that leaves goes on" for every `c` but 0: an arm that ends
with a `loop` or with a block of its own made code generation lower the whole
`case` as a statement, whose arms go on after it, so the value of the arm that
was taken was lost. The same `case` received by an owner, and an `if`, were
right. Every arm of a returned `case` that hands a value over is now lowered
with a `return` of its own, as in a `case` without such an arm. No verdict
changes.

## 2026-12-24: a conditional that nothing receives, and the type of an `if` with an arm that leaves

[REQ-CG-0065] A conditional whose value nothing receives is lowered as the
statement it is: the arm that is taken runs, and no participant leaves it. An
`if` written as an arm of a `case` statement is one: `case k { 1 => if q == 1 {
a.n } else { b.n }, _ => a.n, };`. The action of such a `case` has no place that
takes a value, so there is nothing for the arms of the `if` to meet at. Before,
code generation looked for the place of the value, found none, and the program
passed `check` and was not built (GitHub issue #237). What the arms hand over is
released where they end (REQ-CLEAN-0098 in ADR-0125).

An `&&` or an `||` written as a statement is such an `if` too (REQ-CG-0009):
`ready && start(n: 1);` runs `start` only when `ready` holds, and
`start(n: 1) || start(n: 2);` runs the second action only when the first one
gives `false`, wherever the statement stands. It is made that `if` before the
statement is lowered. Before, it was made one too late, inside a statement that
takes a value, and the program was not built either (the same issue).

The type of an `if` is the type of the arms that stay. An arm that has left
hands nothing over (REQ-OWN-0097), whatever is written after the `return`, so
`if a { return 0; Node { .. } } else { Twin { .. } }` is a `Twin`. Before, one
reader of the type of a block did not ask whether the block leaves and took the
value that is never reached: the `Twin` was released as a `Node`, which crashed
(GitHub issue #277), or the `if` had a type that no arm hands over. An `else if`
is the `if` that it continues, so its arms are values exactly when the arms of
that `if` are, at every depth, and an `if` without an `else` that ends an arm of
a value is `E1025` (REQ-TYPE-0054; it passed `check` and was not built, GitHub
issue #278). Where every arm leaves, nothing after the `if` is reached, and the
values written after the arms have left still type the uses that are written
there.

Newly accepted: an `if` whose arm that has left ends in a value of another type
or in the call of a verb that returns nothing. Newly rejected: an `if` without
an `else` as the value of an arm, and a use of the type of a value that is never
reached.

The condition of an `else if` of a returned `if` is a condition like the first
one (REQ-CG-0009, REQ-CG-0011, REQ-CG-0040): it is evaluated when the earlier
ones fail, and the right operand of an `&&` or an `||` in it only when the left
one does not decide. Before, `return if i == 0 { 1 } else if i < n && cells[i]
== 0 { 2 } else { 3 };` read `cells[i]` for every `i`, and a conditional in such
a condition was not built (GitHub issue #274). No verdict changes.

## 2026-12-24: when the place of an assignment is checked (GitHub issue #279)

`a[i] = f()` with an `i` outside `a` stopped before `f` ran, and with a `Buffer`, a `?`
or a conditional as the value it stopped after. The assignment takes its place when it
acts (REQ-CG-0039), so what the indexes and the value do is done by then, in every form.
A compound assignment reads its target first (REQ-CG-0038), so it stops before its
value is evaluated, in every form. It also evaluated the index of a `Buffer` element,
and the indexes before the last one of a nested element, twice:
`bytes[next(i: ins i)] += 1` read one element and wrote another one.
