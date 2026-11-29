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
#147); it is not part of this ADR.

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

Rust and C evaluate the operands of a conditional expression eagerly only when
the language says so; here the model decides, and the model says that the
untaken alternative is not a participant.

### Temporary rejections (E1150)

Code generation does not meet the rules above everywhere yet. Until it does,
the analyzer rejects each form that it would miscompile or fail to build, so
that no program that passes `check` fails in code generation.

[REQ-DIAG-0007] A conditional value in a place or with a shape that code
generation does not lower as the final rule says is rejected with `E1150`, at
the `if` or `case`. The message names the construct and what to do: assign the
value to a binding first, or write the branches as an `if` statement that
assigns a binding declared before it. The message says "yet" while a later
change lifts the restriction and does not say it for a restriction that stays;
every restriction below is temporary. The forms below are the only ones
rejected.

[REQ-DIAG-0008] S1. A `case` value is rejected as an argument or another
nested expression (a field, a payload, an index, a unary operand, a
parenthesized argument, the argument of an argument) and as the value of a
branch of an `if` value that is not returned. Lifted by the lowering of
expression positions with branches (bug #145, stage 2).

[REQ-DIAG-0009] S2. An `if` value is rejected in a nested expression as
above, as the value of `x = if ...`, in a condition or an operand of `&&` or
`||` in one, and as the value of a branch of another conditional that is not
returned, when a branch has a statement before its value or a branch value is
more than a literal or the read of a binding: a call, an index, an arithmetic
expression, a field read. Lifted by the same lowering (stage 2). The test
`touch(slot: ins s.a, n: if true { s.b = Buffer[2]; 1 } else { 2 });` in
tests/semantic/loans.rs, a write to a field that the `ins` loan of the call
does not cover inside an `if` value in an argument, was replaced by the form
`touch(slot: ins s.a, n: bump(b: ins s.b));` while S2 holds; stage 2 returns
the old form to tests/semantic/loans.rs as an accepted test next to the current
one, and both tests are kept.

[REQ-DIAG-0010] S3. An `if` value is rejected when a branch that does not end
the verb or the loop assigns, adds to or lends as `ins` a scalar binding
declared outside the branch, in a binding, an operand, `x = if ...` or the
value of a branch of another conditional. In a `return` the compound
assignment and the loan are rejected and the plain assignment is accepted.
Lifted by the merge of the state that the branches leave (bug #146, stage 3).
The write of a field, an array element or a buffer, a local declared inside the
branch, `print` and a call statement are not rejected in a binding, an operand
or a `return`.

[REQ-DIAG-0011] The analyzer accepts every other conditional value. A
conditional of any shape is accepted in a `return`, except the S3 writes; an
`if` or a `case` is accepted as the value of a binding, as an operand of
arithmetic or comparison, and as the value of `x = case ...`, with calls,
indexes, divisions and overflowing arithmetic in the branches and with the
statements above; a `case` with statements in its arms is accepted in all
those places, including the write of an outer scalar; a `case` is accepted in a
condition, as an operand of `&&` or `||` and as the value of an arm of a
`case`; an `if` whose branch values are literals or reads of bindings and that
has no statements is accepted everywhere. Binding the value first is accepted,
as in ADR-0129.

When the last temporary rejection is lifted, this ADR and the `E1150` catalog
entry are rewritten to describe exactly the forms that remain rejected for
good, or `E1150` is retired if none remains.

## Consequences

- No program that passes `check` is miscompiled or fails in code generation
  because of a conditional value; the programs that did are rejected with a
  message that shows the fix.
- Every use of a conditional value in library/std, examples/, benchmarks/ and
  the tests keeps compiling: none of them is in a rejected form.
- REQ-CG-0009 and REQ-CG-0010 are tested for the places in which code
  generation branches today; REQ-CG-0011 has no test until stage 2 lifts S1
  and S2, and is on the list of requirements without a test.
- The constants that hold the rejected programs in
  tests/semantic/conditional_values.rs become native tests when a stage lifts
  their rejection.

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
