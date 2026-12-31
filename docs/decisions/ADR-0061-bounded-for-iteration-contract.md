# ADR-0061: Bounded `for` Iteration Contract

## Status

Accepted for Phase 33, Gate 33.2.

## Context

Actus already has a verified `loop` construct, but hand-written counter loops
repeat bounds checks, increment logic, and loop control plumbing. A readable
iteration form is useful only if it keeps the same static ownership and cleanup
guarantees. An iterator must not introduce an allocator, an implicit collection,
or an unbounded execution path.

## Decision

Actus supports two bounded forms:

```act
for erg index: u32 in 0u32 .. 8u32 {
    total += index;
}

for erg index: u32 in values {
    total += values[index];
}
```

The range is half-open: `start` is included and `end` is excluded.

[REQ-OWN-0065] The range binding requires an explicit primitive integer type and
an explicit ownership role. The initial profile accepts `erg` only because the
binding is a fresh, mutable scalar that carries the current index. `abs`, `ins`,
and `dat` bindings are parsed but rejected by semantic analysis; they do not
silently change the ownership contract.

The collection form is index iteration over a statically known `Array[T, N]`.
It accepts direct array bindings and pack fields backed by fixed arrays. The
binding type is the integer index type, and the compiler derives the finite
bound `N` from the array layout. Dynamic collections, scalar expressions,
unbounded iterators, and runtime length discovery are rejected.

Empty and reversed ranges execute zero times because the condition is the
typed comparison `index < end`. The compiler requires both range expressions
to match the binding integer type (REQ-TYPE-0070), so a literal that cannot be
represented in that type is rejected before native lowering. The half-open
contract also
prevents an increment after the maximum valid endpoint from wrapping into a
second traversal.

[REQ-CLEAN-0071] `break`, `continue`, nested loops, and early return use the
existing loop cleanup plan.

`continue` targets the generated increment block, so it cannot
skip index advancement. Outer mutable scalar bindings are carried through the
same verified block parameters used by `loop`. The iterator itself is a scalar
block value and has no cleanup allocation.

## Lowering and safety constraints

The compiler preserves the source range or collection span in the AST. Native
lowering emits condition, body, increment, and exit blocks. It performs no
hidden allocation and emits integer control flow only. Collection iteration is
lowered to the same bounded range CFG after the fixed array capacity has been
resolved from the layout registry.

The formatter prints the canonical form. Definition and hover lookup expose
the iterator binding in the same way as other local bindings. Invalid roles,
scalar sources, type mismatches, and unsupported dynamic sources produce
deterministic diagnostics.

## Rejected alternatives

- An unbounded `for item in source` form is rejected because it hides termination
  and makes native cost unreviewable.
- A runtime collection length call is rejected in the initial profile because
  it weakens fixed layout reasoning and can introduce hidden work.
- Implicit ownership roles are rejected for iterator bindings. The role is part
  of the source contract even though only `erg` is currently accepted.
- Rewriting `for` into source-level `loop` text is rejected because it loses
  source spans and can make `continue` skip the increment step.

## Evidence required for the gate

- Parser and formatter tests preserve range and collection syntax.
- Semantic tests reject invalid roles, scalar or unbounded sources, and typed
  bound mismatches.
- Native tests cover ranges, reversed ranges, `break`, `continue`, fixed arrays,
  and pack-backed arrays.
- Strict compiler checks and the full test suite show no floating-point or
  allocation path introduced by the iterator lowering.

## Amendments

### 2026-12-22: the range type is an integer of the language by identity (GitHub issue #226)

The type of a range binding was taken by name. The spelling of the written
type, or the spelling of the type of `start`, was read back and a type of the
language was made of the name, whatever the name named. `Int` and `Usize` are
names that a declaration can take, so a loop over a struct, an enum or a type
parameter of that name was accepted and counted with the integer type of the
same name.

From the model: a `for` over a range is an action that counts. `start` and
`end` are numbers of the language, and the binding holds the number of the
current iteration. A number is a value and carries no role (ADR-0126). A
participant of a declared struct or enum is not a number: the loop cannot
compare it with `end` or step it by one. A value of a type parameter is not
one either: the parameter stands for every type that a caller gives it, the
verb is judged once for all of them, and its name says nothing about what it
stands for. So the type that the loop counts with is the type that the name
names, and it must be an integer type that the language declares.

- [REQ-TYPE-0053] The type that a `for` over a range counts with is the type
  that its binding declares, with the identity of what the written name names,
  or without a declared type the type of `start` with its identity. It is an
  integer type of the language: `Int`, `Usize`, or `u1` to `u128` and `i1` to
  `i128`. A type that a program declares and a type parameter are rejected with
  `E1025` at the binding, also when they have the name of an integer type. The
  message expects `integer` and names what it found; a declared type or a type
  parameter with the name of an integer type is named by its identity
  (`demo::Usize`, `demo::count::Usize` for a type parameter of the verb
  `count`, `<standalone>::Usize` in a program of one file), so that it is not
  read as the type of the language. The same holds for the binding of a loop
  over an array and for `repeat`, which are the same loop.

A start whose every arm leaves the verb or the loop has no value; the loop
never runs and counts with `Int`, as before.

Programs that change, all of them with a declared type or a type parameter
named `Int` or `Usize` (the integer types `u8`, `i32` and the like are
keywords, and no declaration can take their names):

- Accepted before, `E1025` at the binding now:
  `struct Usize { n: Int, } verb main() -> Int { erg t = 0; for erg i: Usize in 0..3 { t = t + 1; } return t; }`,
  the same with `enum Usize { A, B, }`, with a `pack Usize`, with `struct Int`
  or `enum Int`, and with `repeat`. The message is
  ``type mismatch for `range binding` in `for`: expected `integer`, found `<standalone>::Usize` ``.
- Accepted before, `E1025` at the binding now:
  `verb g[Usize](dat x: Usize) -> Usize { for erg j: Usize in 0..3 { } return x; }`
  and the same loop written `for erg j in x..x`, with or without the bound
  `Numeric`; the message finds `<standalone>::g::Usize`. Since REQ-TYPE-0066
  (ADR-0068) the declaration of such a type parameter is itself rejected, with
  `E0031`.
- Rejected before with a message about another place, `E1025` at the binding
  now. A use of the binding as the declared type was
  ``E1025: type mismatch for `value` in `look`: expected `Usize`, found `Usize` ``
  at the use. A loop over an array with such a binding was
  ``E1068: literal `0` is outside the range of `Int` `` at the binding.
- Rejected before and after with `E1025` at the binding, where `start` is a
  participant of such a declared type (`erg p = Usize { n: 1, }; for erg i in p..3 { }`):
  the message found `Usize` and now finds `<standalone>::Usize`.

Nothing else changes. A loop over a type parameter of another name, with or
without the bound `Numeric`, was `E1025` (found `T`) and still is: the bound
says that callers give a number, and the loop is still judged once, for the
parameter. A declared type named `Int` or `Usize` stays a type like any other
where it takes part in an action, and a loop beside it counts with numbers
(`for erg i in 0..3` counts with the `Int` of the language, because a plain
literal is a number of the language).

### 2026-12-24: both bounds have the type that the loop counts with (GitHub issue #242)

The decision asked for bounds of the type of the binding, and the check did
not ask for it. A bound of any type was accepted. A bound of another integer
type was brought to the width of the index, a `Bool` counted differently on
the two back ends, and a `Buffer` or a `String` gave the loop its address.

From the model: the bounds are numbers, and a number is a value without a role
(ADR-0126). The loop compares the index with `end` and steps from `start`, so
the three are numbers of one type, as the operands of a comparison are
(ADR-0119). A buffer, a text or a struct is a participant. Nothing in the loop
observes it or takes it over, so it has no part in the action, and its address
is nothing that a program may see.

- [REQ-TYPE-0070] Both bounds of a range have the type that the loop counts
  with (REQ-TYPE-0053). An integer literal without a suffix takes that type
  and has to fit it (`E1068`). A constant has the type that it declares, a
  const parameter is a `Usize`, and a computed value has the type of its
  operands. A bound of another type is `E1025` at the bound, and the message
  names both types: ``type mismatch for `range end` in `for`: expected `Int`,
  found `u8` ``. A bound whose every arm leaves has no value, and the loop
  never runs.

A program that counts to a number of another type says so: it declares the
type of the index (`for erg i: Usize in 0..count`) or writes the conversion,
which is checked (`for erg i in 0..(count as Int)`).

### 2026-12-24: the index of a loop over an array (GitHub issues #241 and #244)

The check took the index of a loop over an array without a written type for an
`Int`, and the program counted with a `u32`: `i > -1` was `false` for every index.
With a written type of another width than 32 bits the program did not build, and
`Int` itself was rejected as a literal out of range.

From the model: the array is observed, and the index is a number that names one of
its elements. The number has one type, the one that the reader of the loop sees at
the binding.

- [REQ-TYPE-0074] A loop over an array counts the indexes of the array, from 0 to
  its last element, in the type that its binding declares, or in `Int` without a
  declared type. The type has to hold every index: `for erg i: u1 in cells` over
  three elements is `E1025` at the binding, and the message names the last index. A
  capacity that is a const parameter stands for the largest one that an array can
  have. The end of the count is no index, so `u8` counts 256 elements.
