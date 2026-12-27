# ADR-0136: Constructors and the Dotted Spelling

## Status

Accepted.

## Context

ADR-0134 makes `verb(self: ROLE x, ...)` the only form of a call and rejects
the spelling `x.verb(...)` with E1152. The syntax tree still has one node,
`Expr::MethodCall`, for every `target.name(arguments)`, and that node carries
two different things:

- a method spelling, `counter.bump()`, which is no longer a call;
- an enum constructor, `Shape.Circle(2)`, `Option[Int].Some(1)` or
  `Result[Int, IoError].Ok(n)`, which builds a value.

The parser cannot tell them apart: whether `Shape` names a type is known only
once declarations and imports are resolved. The analyzer decides it in many
places, and code generation lowers constructors through the same node. The
audit of ADR-0134 step B0 found 17 places that read a constructor from a
`MethodCall`, among them the contextual `Ok(x)`/`Err(e)` normalization and the
generated serialization code, which build the node themselves. A variant
without a payload, `Mode.Idle`, is a field access, so a field access carries
constructors too.

A constructor is not an action. It has no signature with roles; it assembles
a value of an enum type from its payload. In the ergative model a verb acts
and its participants carry roles; a constructor names a value. Keeping it in a
node named after a method call, or after a field read, describes it as
something it is not, and it keeps a second call path alive in every analysis
that handles the node.

## Decision

### The spelling as written

[REQ-PARSE-0004] The parser records `target.name(arguments)` as a dotted call,
`Expr::DottedCall`: the spelling as written, before names are resolved. It
records `target.name` without arguments as a field access.

### Resolution before analysis

[REQ-TYPE-0015] Before analysis, a dotted call or a field access whose target
names an enum type (a declared enum, a generic enum such as `Outcome[Int]`,
`Option[T]` or `Result[T, E]`, with or without a module path) becomes a
constructor, `Expr::Constructor`, with the type, the variant and the
arguments; a variant without a payload has no arguments. A field access whose
target is a value stays a field access.

[REQ-TYPE-0094] `Ok(value)` and `Err(value)` without a type are constructors of a
`Result` too, and the place that receives the value says which `Result` it is: a
declared type, the place of an assignment, a field, a payload slot, a parameter of
the callee that the call takes, the result of the verb, or an arm whose
conditional such a place receives. There the constructor is the one with that type
written, in what is judged, what is built and what a message says. A place that
expects no `Result` gives it no type: a `?`, a statement that drops the value, an
operator, a binding without a type. It is then `E1067`. (Changed 2026-12-27: they
stayed calls of a verb `Ok` through the analysis.)

The argument from the model: a `Result` has room for one of two participants, and
`Ok(value)` hands one of them over. What the other could have been is a statement
about the place, not about the value, so the place makes it. A `?` opens the
`Result` and keeps one participant; it receives no `Result` and says nothing about
one. `Err(fault)?` therefore names no type, and what it means has a form of its own:
`return Err(fault);`, where the result of the verb is the place.

[REQ-TYPE-0095] A role method may have the name `Ok` or `Err` (REQ-TYPE-0092 in
ADR-0134). Its call writes the participant that acts, `Ok(self: abs task)`. A
constructor has no participant that acts, so the label `self` tells the two apart,
and nothing else does.

[REQ-TYPE-0096] The first letter of a name says nothing about what the name stands
for. A verb `Load` and a verb `load` are judged and built in the same way: the
declaration says that it is an action, and its roles what happens to each
participant.

[REQ-TYPE-0093] Whether the target names an enum is answered by the declaration
that the name stands for in its place, never by the name. A unit may declare a
struct or a pack with the name `Option` or `Result`, or with the name of an enum
of another module. It has no variants, so `Option[Int].Some(4)` is then the
method spelling (E1152), and `Option.None` reads a field that no struct has
(E1031), as for a struct with any other name. So it is for a type parameter: in
`verb f[Mode](abs x: Mode)` the name `Mode` is the parameter and no declared enum
(REQ-TYPE-0081 in ADR-0148). (Added 2026-12-27, GitHub issue #397: the compiler
stopped with an internal error.)

Every dotted call that is not a constructor is the method spelling, rejected
with E1152 and its fix (REQ-DIAG-0013, ADR-0134).

[REQ-TYPE-0016] The analyzer receives constructors, calls and field accesses,
never a dotted call.

### Code generation

[REQ-CG-0015] Code generation receives constructors, calls and field
accesses; a dotted call that reaches it is an internal error. Code that the
compiler generates (the serialization verbs, the normalized `Result`
constructors) builds `Expr::Constructor` directly.

## Implementation

1. Add `Expr::Constructor` and the resolution, and move every place that
   reads or builds a constructor through `Expr::MethodCall` or
   `Expr::FieldAccess` to it. No program changes meaning; every test passes
   unchanged.

   Step 1 resolves in the annotation pass of the declaration registry
   (ADR-0108), which every path that analyzes a program runs, and decides that
   a name is an enum as the analysis always did: by the simple name of an
   enum of the program, one that a namespace qualifies, or one of the
   compiler's own (`Option`, `Result`, `SerializationError`). The contextual
   `Ok(x)` and `Err(e)` become constructors here too (REQ-TYPE-0094).

2. Remove the method-call path from the analyzer and code generation, and
   rename the remaining syntax node `Expr::DottedCall`: the parser, the
   formatter, the spans and the pass that reports E1152 are its only readers.
   That pass is the first step of the semantic phase, after the constructors
   are resolved and before the analysis and the case guards are checked; it
   takes the facts of the fix from the declarations only (the declared role
   of `self`, the verbs and methods of that name, the declared role of the
   receiver's binding), and a fix it cannot establish from them is `review`.
   `Expr::MethodCall` no longer exists.

## Consequences

- A constructor has one node, named for what it is; no analysis decides again
  whether a dotted call builds a value.
- The analyzer and both back ends have one call path, `Expr::Call`; the rules
  that applied to the method spelling stay covered by the explicit-form
  parity tests of ADR-0134 step B0.
- ADR-0134's sentence that the parser keeps the spelling only to report it is
  implemented by `Expr::DottedCall`.

## Alternatives Considered

### Decide in the parser by the case of the name

Rejected. A type name in PascalCase is a convention, not a rule the parser can
rely on, and a module path or a generic argument list does not settle it
either. A wrong guess would turn a method spelling into a constructor or the
reverse.

### Keep one node and rename it

Rejected. One node for a value and for a rejected call keeps every reader
deciding which one it holds, which is the second path this decision removes.

## 2026-12-09: a contextual `Ok` or `Err` in the arm of an `if` value (bug #224)

`return if c { Ok(5) } else { Err(2) };` was accepted by the analysis and
failed in code generation on both back ends with the internal error "unit call
`Ok` cannot produce a value". The normalization that builds a contextual `Ok`
and `Err` as `Expr::Constructor` (REQ-TYPE-0015, REQ-CG-0015) passed the
expected type into a `return`, an owner's initializer, a verb's argument and
the arms of a `case` value, but not into the arms of an `if` value, into a
value assigned to a binding, or into the arms of an `else if` statement, so an
`Ok` there reached the back end as a call of a verb named `Ok`. The arm of an
`if` value yields the value the whole `if` takes part with, so its `Ok` or
`Err` is now built at the type that place expects, as in a `case` arm; a
`return` inside such an arm, and in the arms of an `else if` statement, expects
the verb's own return type; a value assigned to a binding is built at the
binding's type. No program changes from accepted to rejected or back. A
rejected payload in these places is now reported with `E1043`, the code that a
mismatched payload in a `return` already had, instead of `E1025`.

## 2026-12-09: a `return` in a block arm of a `case` value (bug #225)

`erg x: Result[u8, Int] = case c { true => { return Ok(7); }, false => Ok(3), };`
in a verb that returns `Result[i64, Int]` was rejected by `check` with `E1026`.
`check` analyzes the normalized program, and the normalization passed the type
the `case` is expected to be to every statement of a block arm, so the `Ok` of
the `return` was built as a `Result[u8, Int]`. In the role model a `return`
ends the verb's own action: whatever arm it stands in, the value it hands over
is the verb's result, so it has the verb's return type. The block arm of a
`case` value is now normalized like the arm of an `if` value: its value at the
type of the `case`, every other statement, a `return` included, as a statement
of the verb (REQ-TYPE-0015, REQ-CG-0015). The same arm with no expected type,
`erg x = case c { true => { return Ok(7); }, false => 3, };`, built its `Ok`
at no type and failed in code generation with "unit call `Ok` cannot produce a
value"; it now builds. Newly accepted: a `return` with a contextual `Ok` or
`Err` in a block arm of a `case` value whose expected type differs from the
verb's return type. No program changes from accepted to rejected.

## 2026-12-09: an `Ok` or `Err` assigned to a binding without a declared type (bug #227)

`erg x = pick(c: true); x = Ok(5);` passed `check` and stopped code generation
with the internal error "unit call `Ok` cannot produce a value". The
normalization knew the type of a binding only from its annotation, so the
assigned `Ok` had no expected type and stayed a call. In the role model the
owner `x` is the participant that receives the value of its initializer; the
verb it calls declares what it hands over, so that return type is the owner's
type, and a value later assigned to the owner is built at it. The
normalization now gives an owner without an annotation the type its
initializer settles before analysis: the return type of the verb, the generic
verb (with its generic arguments written or inferred from the types of its
arguments) or the role method it calls, the type of another binding, a field,
a struct literal, a constructor, or the first arm of a conditional value whose
type is settled. A value assigned to a field, and the value of a field in a
struct literal, are built at the field's declared type, with the generic
arguments of the struct in place of its parameters, as in
`G[Int] { r: Ok(1) }` for `struct G[T] { erg r: Result[T, Int], }`
(REQ-TYPE-0015, REQ-CG-0015). A type that the declarations do not settle is not used, and the
binding keeps what the normalization knew before.

Newly accepted: an owner without an annotation that reuses the name of an
annotated owner of another `Result` type whose scope has ended, such as
`if c { erg x: Result[u8, Int] = Ok(1); drop(x); } erg x = pick(c: true); x = Ok(5);`.
`check` rejected it with `E1027`, because the normalization kept the type of
the ended owner. No program changes from accepted to rejected. `Some` is not a
contextual constructor, so `x = Option[Int].Some(5);` is written in full and
was not affected.

## 2026-12-09: the spans of a type argument in the dotted spelling (bug #179)

In `Result[Int, Option[Fault]].Ok(1)` the parser recorded the target as the
flattened spelling `Result[Int,Option[Fault]]` with the span of `Result`, so
a diagnostic about `Fault` pointed at `Result`: `E1119` when only a plain
import supplies `Fault` (REQ-MOD-0002 places it at the spelling) and `E1023`
when no declaration does. The dotted call and the field access now also carry
the type application as written, with the span of each type argument at every
depth, and the type of the constructor keeps those spans (REQ-TYPE-0015). The
same fix covers the other places where a type argument lost its span: the
declared type of an owner and the generic arguments of a call are checked for
`E1119` at their spelling, and `E1109` reports a private type written as a type
argument of an owner's type, a cast or a generic call at that type. The type
itself, outside any type argument, keeps the span it had. Only spans change; no
program changes from accepted to rejected or back, and no code or message
changes.

## 2026-12-09: an argument of a generic verb takes its instantiated type (bug #238)

```actus
verb give[T](dat t: T) -> T { return t; }
erg r = give[Result[Int, Int]](t: dat Ok(5));
```

The call hands `Ok(5)` to `give` as `dat t`, and the call's generic argument
says what `t` is: a `Result[Int, Int]`. The normalization that builds a
contextual `Ok` and `Err` as `Expr::Constructor` (REQ-CG-0015) looked the
parameters of a call up by the callee's name, which for a call with generic
arguments is the name after the type application (`give[Result[Int, Int]]`),
found none, and passed no expected type, so the `Ok` reached code generation as
a call of a verb named `Ok` and failed with "unit call `Ok` cannot produce a
value". The normalization now gives each argument the type of its parameter
with the call's generic arguments in place of the generic parameters or,
without them, with the types the other arguments settle; a parameter whose type
still names an unbound generic parameter has no expected type, as before. A
generic argument may name a generic parameter of the calling verb, such as `T`
in `give[Result[T, Int]](t: dat Ok(t))` inside a generic verb; the `T` of the
callee is still bound by it, so the argument expects `Result[T, Int]`.
Analysis already accepted these programs; no program changes its check result.

## 2026-12-09: the span of a loop binding's type (bug #243)

The declared type of a loop binding, `for erg i: Option[Fault] in 0 .. 3`, was
kept only as its flattened spelling, so `E1119` about `Fault` pointed at the
binding's role, `erg`, and the visibility check did not look at the type at
all. The binding now also keeps the type as written, with the span of the type
and of each type argument, as the declared type of an owner does since bug
#179. `E1119` (REQ-MOD-0002) reports the type and each argument at its
spelling, at every depth, in `for` over a range and over an array, and a
private type of an imported module written in that type is `E1109`
(REQ-MOD-0020) at its spelling, in both spellings, `Secret` and `m::Secret`.
Before, that program was rejected with `E1025`, because a range binding of a
type that is not an integer is a type mismatch; it is now rejected first with
`E1109`. No program changes from accepted to rejected or back.

## 2026-12-24: every place that receives an `Ok` or `Err` gives it its type

`Option[Result[Int, Int]].Some(Ok(7))` passed `check` and stopped the build:
the normalization that builds a contextual `Ok` and `Err` as
`Expr::Constructor` (REQ-CG-0015) gave no expected type to the argument of a
constructor. In the role model the payload slot receives the value, so it says
what is built, as a field, a parameter and an owner do. The argument is now
expected at the type of the slot that it stands for (REQ-CG-0056 in ADR-0154),
with the arguments of the enum type in place of its type parameters. Two other
receiving places were missed in the same way and give their type now: the
owner that a pattern binds, which has the type of its payload slot in its arm
(`Option.Some(r) => { r = Err(3); ... }`), and the parameter of a role method,
of the type that performs the role or, for a receiver of a type parameter, of
the role itself. Two roles may each declare a method of one name, so the
receiver says which one acts: a type parameter performs the roles that bound it,
a `dynamic` object the role that its type names, and a box that performs no role
of its own lends its contents. The analysis accepted these programs
(REQ-TYPE-0015) and accepts them now; no program changes its check result.

`Option[Int]` and `Option[Bool]` are two types, and each may perform a role of
its own, so the type arguments of the receiver take part in the choice as its
name does. The normalization compared the names alone, took the verb of the
first `perform` and built the constructor at the type that this verb receives:
`take(self: abs b, r: dat Ok(true))` with a `b` of type `Option[Bool]` was
`E1043` (GitHub issue #351). It is accepted now.

## 2026-12-24: a pass visits every part of an expression

The length of a `Buffer` is an expression like any other, and the analysis
judges it as one. Three passes between the analysis and the lowering treated
`Buffer[..]` as a leaf: the one that settles contextual `Ok` and `Err`, the one
that names the callee of a receiver call and the one that puts the value of a
constant in its place. An `Ok` in an arm that leaves, a call of a role method
and a constant inside the length passed `check` and stopped the build.

[REQ-CG-0072] Every pass between the analysis and the lowering visits every
part of an expression, the length of a `Buffer` included.

The argument from the model: an action takes part in the program wherever it is
written, and its participants have the roles that its signature declares there.
What the analysis settled about it is true in every position, so no position
may be passed over on the way to the program. The check accepts `Buffer[SIZE]`
with a constant `SIZE: Int`, which it rejected (GitHub issue #247, REQ-TYPE-0078
in ADR-0058). No other verdict changes.

## 2026-12-27: one judgement of `Ok` and `Err`

`Ok(x)` and `Err(e)` were typed twice: by the analysis at the place where it judged
them, and before it by a pass of code generation that looked for the type of the
place by the names of bindings and verbs. Where the two disagreed, `check` judged a
program that the build did not make. `erg b = wrap(item: k + 1); b = Ok(6);` passed
`check` and was not built, and a role method `put` beside a verb `put` gave
`put(self: abs a, r: dat Ok(5))` the type of the verb's parameter.

The declarations resolve the two words now, the analysis finds the type once
(REQ-TYPE-0094) and writes it into the program that it judged, and every later phase
reads it there. The pass of code generation is deleted.

One question comes before the judgement. Before the analysis the compiler writes the
steps of a statement and, where a slot observes what a conditional chooses, a `ref`
at each arm (REQ-VIEW-0109). `Ok(if k > 0 { x } else { y })` for a place of the type
`Result[abs Page, Int]` needs the `ref`, and the slot is known only when the place is.
The analysis writes the type there first and judges the program again. This ends with
the rewriting before the analysis (step M5 of ADR-0148).
