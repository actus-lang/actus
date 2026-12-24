# ADR-0090: Explicit must-use results

- Status: Accepted
- Date: 2026-10-29
- Scope: `meta must_use(...)`, call-site semantic validation, diagnostics,
  formatter, LSP, and imported verb signatures

## Context

Fallible or status-producing operations can carry ownership, cleanup, or
protocol obligations. A caller that writes a call as a standalone expression
can silently discard that contract. The language needs a declaration-level
way to require an explicit call-site use without adding hidden runtime work.

## Decision

`meta must_use("reason")` is a compiler-recognized declaration attribute. The
reason is a required non-empty string. The compiler records it in the verb
signature and rejects a call whose result is discarded as a standalone
statement. A value-consuming context such as an operator, argument,
field/index receiver, return, or `?` propagation counts as an explicit use;
grouping alone does not.

Use is explicit through an assignment, return, argument, expression
composition, or other construct that consumes the call value. The attribute
does not copy values, alter ownership roles, insert cleanup, or introduce a
runtime representation.

The contract propagates through imported signatures, external declarations,
generic substitutions, and role/dynamic dispatch. Role methods may declare the
contract, and every performance implementation must preserve it exactly. It
is not permitted on declarations without a return value, and duplicate
declarations are rejected.

## Safety invariants

- Ownership remains visible at the call site.
- No implicit copy or drop is introduced to satisfy the attribute.
- The diagnostic is deterministic and points to the discarded call.
- The reason is explanatory text only and cannot alter semantics.
- Formatter and LSP preserve the declaration contract.
- Expression-context, generic, imported, external, and dispatch coverage is
  required before the contract is considered complete.

## Consequences

Callers receive an early compile-time error for an ignored marked result, while
the compiler preserves ownership and adds no runtime work. A role
implementation that adds or omits the contract is rejected with `E1123`, which
prevents dispatch from silently weakening the declaration-level guarantee.

## Extension 2026-12-03: every `Result` and `Option` is must-use

### The argument from the role model

A verb that returns a `Result[T, E]` or an `Option[T]` declares in its
signature that the action can end in a way the caller has to look at: the
failure, or the absence, is a participant of the action next to the success
value. The caller is the `erg` owner that acts, and the value the call returns
is a fresh value that no binding holds yet. A statement that is only the call
gives that value no role: it is produced in the active state and dropped at
the end of the statement with nobody having looked at what it carries. The
outcome of the action is lost, which is exactly what `meta must_use` exists to
prevent, so the contract does not depend on a marker that a declaration has to
remember to write: a `Result` and an `Option` carry it by what they are.

The way to end the value on purpose is a role decision of the caller, written
at the place where the value takes part, like every other role: the caller
hands the fresh value to `drop`, the action that ends a value and runs its
cleanup. `drop(x)` already ends a binding; `drop(f())` ends a value that no
binding holds. Rust's `let _ = f();` and `#[must_use]` are a comparison, not
the reason: Actus has no wildcard binding, and the explicit act of ending a
value is already a verb of the language.

A scalar is a value and not a participant (ADR-0126), so a discarded `Int` is
not affected. The console calls (`print`, `println`, `eprint`, `eprintln`,
`flush`) have no value (ADR-0084), so there is nothing for them to discard.

### Rules

[REQ-TYPE-0018] Every `Result[T, E]` and every `Option[T]` is implicitly
must-use. An expression statement whose value is a `Result` or an `Option` is
rejected with `E1120`. The diagnostic gives a built-in reason in the place of
the reason of a `meta must_use` declaration: "a `Result` carries an error that
must be handled" and "an `Option` may hold no value, which must be handled". A
verb marked `meta must_use` keeps its own reason, and a call that is a
must-use verb and returns a `Result` reports the reason of the declaration.
The value counts as used as it does for `meta must_use`: bound, returned,
passed as an argument, used by an operator or propagated with `?`.

[REQ-TYPE-0019] The tail of an arm of a `case` or of a branch of an `if` whose
value is used (returned, bound, or passed on) is the value of that arm, not a
discard, whether it is written with a `;` or without (a block arm of a `case`
always writes the `;`, ADR-0118). This holds for a call of
a verb marked `meta must_use` as for a `Result` or an `Option`. A `case` or an `if` that
is a statement discards the values of its arms: `E1120` is reported at the
discarded tail of the arm (the call, binding or constructor that is the tail),
never at the whole `case` or `if`, so a statement with several arms reports the
first arm that discards. A statement in the middle of an arm is always a
discard. A conditional is a statement only when nothing takes its value: one
that stands as an operand of the statement (its condition, the subject of its
`case`, an index, an operand of an operator, an argument, a field or a payload
of a value that it builds) has its value used, so the tails of its arms are
values.

[REQ-TYPE-0020] `drop(value);` is the explicit discard: `drop` accepts a fresh
value, that is a call result, a constructor, a struct literal or a buffer
literal, and releases it as the drop of a binding does, at the end of the
statement. It counts as the use of the value for `E1120`, also for
a verb marked `meta must_use`. `drop(x)` of a binding keeps its meaning
(REQ-CLEAN-0034). `drop` of a value that is not fresh (`drop(1)`, `drop(record.field)`, a
binding path) is a syntax error; a call that returns nothing has no
value to drop and is rejected as every use of such a value is.

[REQ-TYPE-0021] The fix of the new `E1120` is `review`, never `safe`, and
`actus fix` lists it and applies nothing. It offers `f()?;` when the enclosing
verb returns a `Result` with the error type of the discarded `Result` (the
compatibility rule of `?`), and `drop(f());` when the discarded expression is a
call written as a statement. An `Option` is offered only the second, because
`?` propagates a `Result`.

[REQ-TYPE-0022] A console call carries no value, so it is not a discard and is
not affected.

### Consequences

The programs of the repository that discarded a `Result` or an `Option` are
migrated by meaning: `?` where the error has to reach the caller, `drop(...)`
where the value is deliberately ignored, and a `case` where a test has to fail
on the error. The unused binding of a `Result` or an `Option` (`erg r = f();`
that nothing reads) is not part of this extension; the next one covers it.

## Extension 2026-12-03, step 2: a binding that nothing uses

### The argument from the role model

`erg r = f();` makes the binding `r` the owner of the value that `f` produced.
When `f` returns a `Result` or an `Option`, that value carries an outcome: an
error, or the absence of a value. The owner is the only participant that can
take part in the outcome, by giving the value a role in an action (`abs r` to
an observer, `ins r` lent for a call, `dat r` handed over), by matching it with
`case`, by returning it, by propagating it with `?`, or by ending it on purpose
with `drop(r)`. A binding that is declared and then never mentioned again is
an owner of a value in the active state whose scope ends with no participant
having taken part in the outcome: the value is produced, held, and dropped by
the cleanup of the scope without anyone looking at what it carried. It is the
rule of the extension above seen from the binding instead of from the
statement. The statement `f();` discards the value at the end of the statement;
the binding `erg r = f();` discards it at the end of the scope, and writing the
binding does not change that nobody handled it.

The explicit end of the value is the same act as before: `drop(r);` on the
binding, or `drop(f());` where no binding is needed. A binding whose only use is
`drop(r)` is handled, because `drop` is an action with the binding as its
participant. Actus has no wildcard binding and no name that exempts a binding
(a leading `_` is not special): the author says "ignored" with the verb that
ends a value, not with a spelling of the name.

The check counts the use over the whole scope of the binding and is not path
sensitive. A binding that one branch uses and another does not is used: the
participant takes part in the outcome on a path, and telling the other paths
apart is a different analysis that this step does not make. An assignment that
gives a binding a new value before it was used (`r = g();`) is not examined
either: the name is mentioned, so the binding counts as used, and the value that
was replaced is not reported.

### Rules

[REQ-TYPE-0023] A binding declared with `erg` that holds a `Result` or an
`Option` and is never used in its scope is rejected with `E1120`, with the same
built-in reasons as REQ-TYPE-0018. The binding is used when its name is
mentioned anywhere in its scope after the declaration: read, passed as an
argument in any role, matched by `case`, returned, assigned from, assigned to,
used with `?`, or given to `drop`. The use is counted over the whole scope, not
per path. The error spans the declaration `erg x = EXPR;` and its message names
the binding. A binding of any other type is not affected, and neither is the
value of a verb marked `meta must_use` that is not a `Result` or an `Option`.

[REQ-TYPE-0024] The fix of that `E1120` is `review`, never `safe`, and
`actus fix` lists it and applies nothing. It replaces the whole declaration
`erg x = EXPR;` by the statement `drop(EXPR);` when `EXPR` is a call or a
constructor (a fresh value that `drop` accepts, REQ-TYPE-0020), and also by
`EXPR?;` when the enclosing verb returns a `Result` with the error type of
`EXPR` (the compatibility rule of `?`, REQ-TYPE-0021). An `Option` is offered
only `drop`, and an initializer that is not a call or a constructor gets no
`drop` fix.

### Consequences

The programs that bound a `Result` or an `Option` and never used it are
migrated by meaning, as in the extension above: `?` where the error has to
reach the caller, `drop(f());` where the value is deliberately ignored, and a
`case` where the outcome is handled.
