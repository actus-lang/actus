# ADR-0046: Struct Ownership, Visibility, and Representation

- Status: Accepted
- Date: 2026-09-29
- Scope: Alpha struct field visibility, ownership, moves, references, layout,
  cleanup, and public ABI

## Context

Actus already parses and lowers structs, nested aggregates, field access,
field assignment, generic struct instances, deterministic cleanup, and
caller-allocated struct returns. The implementation has therefore passed the
first structural milestones, but several contracts remain implicit. In
particular, the language does not yet provide one authoritative answer for
field visibility, field-level ownership, aggregate copy, assignment after a
partial move, reference-bearing fields, packed representation, or public
struct ABI exposure.

Implicit behavior is unsafe at the Alpha boundary. A field can own a resource,
borrow a resource, or merely contain scalar data, and those cases require
different cleanup and assignment rules. Likewise, a native layout can be
correct for an internal Actus expression while still being unsuitable for a
public C ABI. These concerns must be separated before standard-library
applications depend on them.

This ADR defines the contract for Phase 19 Gate 19.1. It does not claim that
all rules are already implemented. The implementation gates must add semantic
validation, native lowering, diagnostics, tests, and documentation in the
order defined here.

## Decision

### 1. Struct visibility

`open` remains the only Alpha visibility modifier. Visibility applies to the
struct declaration as a module API boundary; there is no independent `pub`,
`closed`, or field-level visibility keyword in Alpha.

- A declaration without `open` is private to its declaring module.
- An `open struct` makes the type name available to importing modules.
- Fields of an `open struct` are available to importing modules only through
  the field access rules and ownership roles defined below.
- A private struct cannot appear in an `open` verb signature, public role
  contract, public enum payload, or public standard-library declaration.
- Visibility never grants mutation, ownership, or a lifetime extension.
- An imported module may not bypass a private struct through a literal,
  field-access expression, generic argument, or inferred type.

The compiler must diagnose a private-type leak at the declaration that exposes
it. It must not wait for code generation or repair the signature by making the
type public.

### 2. Field categories and ownership

Struct fields have four Alpha categories in the AST. The categories are not
interchangeable and are preserved through semantic analysis, layout, cleanup,
generic specialization, and native lowering.

#### 2.1 Value fields

A field without an ownership marker is a `Value` field.

- Scalar values are stored directly in the containing aggregate.
- [REQ-OWN-0019] Aggregate values are part of the containing owner's move and
  cleanup plan.
- [REQ-OWN-0020] A value field does not create an independent owner binding.
- [REQ-VIEW-0010] Field access follows the containing expression's access
  state.
- [REQ-TYPE-0002] Assignment must preserve the declared field type.
- [REQ-CLEAN-0017] Assignment must account for any existing owned payload
  before replacement.

Value fields are the default representation for passive data. They do not
silently become borrowed or reference-counted fields because their type is
large, pointer-shaped, or externally represented.

#### 2.2 `erg` fields

An `erg` field is an explicitly owned mutable subresource.

- [REQ-CLEAN-0018] The containing struct is responsible for the field's
  cleanup unless the field is moved out through an explicit ownership
  operation.
- [REQ-OWN-0021] `erg` field assignment requires a mutable owner access path.
- [REQ-OWN-0022] Moving an `erg` field marks that field path as moved and
  leaves unrelated fields live.
- [REQ-CLEAN-0019] A struct with partially moved `erg` fields has a partial
  cleanup plan; it must never drop the moved field twice. A struct with a drop
  contract has none: it is whole where it ends (REQ-CLEAN-0107 in ADR-0027).
- [REQ-OWN-0023] A frozen or suspended containing owner cannot mutate, move,
  or drop an `erg` field.

#### 2.3 `abs` fields

An `abs` field is a non-owning read-only view stored with explicit provenance.

- [REQ-CLEAN-0020] It never has destructor responsibility.
- [REQ-VIEW-0045] It is read through the containing struct, as the struct's
  access state allows: through a live owner of the struct or through a view
  of it.
- [REQ-VIEW-0011] Its source origin must remain live and cannot be moved,
  mutated, or dropped while the field view is live.
- [REQ-VIEW-0012] Construction must establish a valid single-origin borrow
  record.
- [REQ-VIEW-0013] The view cannot escape its source scope or be returned as an
  unrelated owner.
- [REQ-VIEW-0014] An `abs` field may not be used to create an `erg`, `dat`, or
  `ins` binding.
- [REQ-VIEW-0015] Its type must be one that can be viewed: a scalar (`Int`,
  `Bool`, `Usize`, a fixed-width integer, a float) has no view, and the
  declaration is rejected (`E1147`).
- [REQ-VIEW-0016] The same holds for `abs` type arguments: `Option[abs Int]`,
  `Result[abs u8, E]` and `Array[abs Int, 2]` are rejected (`E1147`), and so
  is the instantiation `Box[Int]` of a declaration that holds `abs T`, in a field,
  a payload or a declaration that it hands `T` on to. A generic verb that makes
  such a type of its type parameter takes no scalar for it: the call is rejected.
  Aggregates and `Buffer` can be viewed and stay accepted. A `String` is a value
  since ADR-0156 and has no view either (REQ-VIEW-0128).
- [REQ-VIEW-0017] An `abs` field may be present in standard-library view
  aggregates only when the existing single-origin and non-escaping borrow
  rules prove its safety.

[REQ-VIEW-0018] An enum payload may hold an `abs` view under the same rules:
`enum Slot { Held(abs Buffer), Empty, }` stores a view, building
`Slot.Held(b)` freezes `b` while the holder lives, a view of an inner block
binding cannot be stored in an outer holder, and a `case` pattern variable
bound from the payload inherits the views of its subject.

[REQ-VIEW-0019] A scalar payload (`V(abs Int)`) is rejected (`E1147`).

[REQ-PARSE-0002] Only the `abs` role is allowed on a payload: `ins`, `erg` and
`dat` payloads are parse errors, and an `ins` payload in particular is not
allowed because an exclusive loan cannot outlive its call.

[REQ-VIEW-0020] A call whose result type can hold a view (a struct, enum, pack
or generic instance with an `abs` field or payload at any depth, such as
`Option[abs Buffer]`) borrows every non-scalar argument passed to one of its
`abs` parameters exactly as `Holder { view: source }` would: the source is
frozen until the end of the block that receives the result, with the same
diagnostics for a later drop, move or mutation; a result that no binding,
field or element receives is a temporary, and its views end with it
(REQ-VIEW-0099).

[REQ-VIEW-0021] The caller does not track which parameter the result views, so
all of them are frozen; a result that cannot hold a view freezes nothing.

[REQ-VIEW-0022] A chained call such as `make(src: abs first.b)` freezes the
holder `first` that its argument is read from, as a direct construction does.

[REQ-VIEW-0023] A view held by a value belongs to the place that holds the
value. When a value that holds views is stored in a binding, whether declared
with it, assigned to it, or stored in a field or an element of it, every source
of those views is frozen until the end of the scope of that binding, with the
same diagnostics as a direct construction. A value that no binding, field or
element holds is a temporary, and the place that holds its views is the
temporary itself (REQ-VIEW-0099).

[REQ-VIEW-0024] A source declared in a scope deeper than the binding's would be
released before the binding, so storing a view of it there is rejected
(`E1018`).

[REQ-VIEW-0025] The views an `if` or `case` value holds are the views of the
value of every arm.

[REQ-VIEW-0026] A pattern variable bound by a `case` holds the views of its
subject's payload: the views the subject holds, or a view of the subject itself
when the subject holds none; a variable bound from an `abs` parameter therefore
derives from that parameter.

[REQ-VIEW-0027] The Alpha implementation does not infer a general lifetime
relationship from an `abs` field. If the source and destination scopes cannot
be proven by the existing origin model, construction is rejected.

#### 2.4 `ins` fields

[REQ-VIEW-0028] An `ins` role is a temporary exclusive call-scope loan, not
persistent field ownership. Alpha therefore rejects `ins` fields in struct
declarations.

- [REQ-VIEW-0029] An `ins` value may be passed as a parameter or indexed slot
  loan.
- [REQ-VIEW-0030] It may not be stored in a struct, enum payload, array
  element, or returned aggregate. A value that observes the participant for a
  while takes no loan of it (REQ-VIEW-0106).
- The caller's owner must be restored when the loaned call ends.

This restriction prevents a temporary access state from becoming an
undocumented long-lived layout property.

#### 2.5 `dat` and fields

[REQ-PARSE-0003] `dat` is an operation-level ownership transfer, not a
persistent struct-field category. Alpha does not add `dat` fields.

A move from a value or `erg` field must be expressed by an operation whose
semantic result is a transfer; the field declaration itself does not encode a
destination ownership state.

### 3. Aggregate copy, move, and assignment

[REQ-COPY-0001] Alpha structs are not implicitly `Copy`. A struct value is
transferred by an explicit ownership operation or borrowed through `abs`.

- [REQ-OWN-0024] Binding an owned struct to another owned binding transfers
  ownership and invalidates the source according to normal `dat` rules.
- [REQ-OWN-0025] Passing an owned struct to a `dat` parameter transfers the
  aggregate.
- [REQ-VIEW-0031] Passing an owned struct to an `abs` parameter creates a
  lexical frozen view.
- Passing an owned struct to an `ins` parameter creates a temporary exclusive
  loan and restores the caller afterward.
- [REQ-COPY-0002] A struct literal constructs a new aggregate; it does not
  copy another aggregate implicitly.
- [REQ-OWN-0026] Whole-struct assignment is allowed only for a mutable
  destination and a type-compatible source; a destination whose value was
  moved or dropped becomes live again (ADR-0132).
- [REQ-CLEAN-0021] The destination's previous owned fields are cleaned up
  before replacement.
- An assignment to a moved, dropped, frozen or suspended value follows
  ADR-0132.
- [REQ-OWN-0027] Partial field moves are tracked by field path and are joined
  only when all control-flow branches agree on the resulting ownership state.

Future explicit clone or copy contracts may define opt-in behavior. They are
outside this ADR and must not be inferred from bitwise layout or trivial native
copyability.

### 4. Reference-bearing and recursive fields

Alpha permits recursive type references only through the already-supported
bounded, provenance-aware reference representations. It does not permit an
arbitrary reference field to escape lexical proof.

- An `abs` reference field requires a live single-origin source.
- [REQ-VIEW-0032] A reference field may not outlive its source owner or arena.
- [REQ-VIEW-0033] A reference may not be stored in a longer-lived owner when
  its origin is a local binding, temporary, or unresolved external source.
- [REQ-OWN-0028] Self-referential ownership without an explicit
  arena/provenance contract is rejected before code generation.
- [REQ-VIEW-0034] Cross-arena references and mixed-origin aggregate
  construction are rejected.
- [REQ-TYPE-0003] Recursive definitions must remain layout-finite or use the
  existing pointer-niche representation with explicit `Option` ownership
  semantics.

[REQ-DIAG-0001] The compiler must report the field, source origin, and
blocking scope in a stable diagnostic.

[REQ-CG-0002] A backend must never accept a representation that semantic
analysis rejected as escaping.

### 5. Layout and representation

The semantic type and field role determine layout inputs; the backend chooses
the target-native machine representation from the validated layout registry.

- Field declaration order is semantic and determines logical layout order.
- Each field receives a deterministic offset, size, alignment, and ownership
  cleanup classification.
- Natural structs use target-native alignment and padding documented by the
  selected target contract.
- Packed bit layouts use `pack` declarations and ADR-0026 rules; an ordinary
  struct must not be silently packed.
- `abs` fields use the documented borrowed-view representation and do not add
  destructor work.
- `erg` fields retain the ownership metadata required for deterministic drop.
- `ins` fields do not have a layout because they are rejected as declarations.
- Generic struct layouts are specialized only after field roles and types are
  validated.
- Layout identifiers, field offsets, and aggregate sizes must be deterministic
  across repeated compilations for the same target contract.

The code generator consumes `StructLayout` and cleanup metadata. It must not
infer visibility, ownership, packing, or lifetime validity from a raw field
type or pointer shape.

### 6. Public C ABI

Alpha keeps the C ABI boundary explicit and conservative.

- A public struct may cross the C ABI only when its representation is fully
  specified by an accepted target contract.
- Structs containing `abs` or other non-owning internal views are not exported
  as public C aggregates unless a dedicated ABI record defines the view
  representation and lifetime contract.
- Structs with `erg` fields are not exported as opaque ownership-free C values
  without an explicit destructor and transfer contract.
- `pack` values may cross the boundary only through their documented backing
  integer representation and endian contract.
- Aggregate returns use the caller-allocated `sret` convention from ADR-0031.
- Raw pointers, hidden ownership flags, and host-specific padding must not be
  exposed accidentally through a public declaration.
- Unsupported public layouts are rejected during semantic/configuration
  validation before native linking.

Until a public aggregate ABI is explicitly accepted, Alpha supports structs as
Actus-internal values and exposes C-compatible scalar/packed bridges or
explicit pointer contracts instead.

### 7. Diagnostics and phase ownership

The lexer and parser recognize declarations and expressions only. They do not
decide whether a field ownership transition is valid.

The semantic phase owns:

- visibility leakage checks;
- field-role validation;
- copy/move/assignment state transitions;
- borrow-origin and escape checks;
- partial-move joins;
- public ABI eligibility.

The code generator owns:

- target-specific layout lowering;
- field address/load/store operations;
- deterministic cleanup emission;
- caller-allocated aggregate return lowering.

Diagnostics remain renderer-independent and use stable `E####` codes. Codegen
must not repair an invalid field operation or silently insert a copy.

## Invariants

1. Every struct field has exactly one validated category: `Value`, `erg`, or
   `abs`; `ins` fields are rejected and `dat` is operation-level only.
2. A frozen or suspended owner cannot be mutated, moved, or dropped through a
   field path.
3. A moved field is excluded from cleanup exactly once.
4. An `abs` field cannot outlive its single-origin source.
5. A struct layout is deterministic for a fixed target contract.
6. Ordinary structs are not silently packed or exposed as C aggregates.
7. Public aggregate returns use ADR-0031 caller-allocated storage.
8. Semantic rejection occurs before code generation and linking.
9. No implicit copy, clone, ownership transfer, or lifetime extension is added
   by field access.

## Verification plan

Gate 19.1 must add the following evidence before it is complete:

- accepted and rejected visibility leakage programs;
- accepted `Value`, `erg`, and `abs` field programs;
- rejection of `ins` field declarations and invalid `dat` field syntax;
- field mutation through mutable owners and rejection through frozen owners;
- whole-struct move, partial field move, replacement assignment, and cleanup;
- overlapping move and branch-join diagnostics;
- escaping, self-referential, cross-arena, and mixed-origin reference cases;
- deterministic natural layout and nested cleanup tests;
- sret and public-ABI rejection/acceptance tests for supported representations;
- native execution tests proving field values and cleanup behavior.

All tests belong under the repository test tree. Struct implementation modules
must not contain embedded test fixtures.

## Consequences

This decision makes struct behavior more explicit and temporarily rejects
convenient but unsafe representations, especially persistent `ins` fields and
unproven public aggregate ABIs. It requires additional semantic state for
field paths and partial cleanup, but it prevents backend-specific guesses from
becoming language behavior.

The resulting Alpha struct model is intentionally conservative: internal
natural structs, explicit ownership, lexical views, deterministic layout, and
documented aggregate returns are supported; general lifetimes, implicit copy,
and opaque public aggregates remain future design work.

## Non-goals

- General lifetime parameters or unrestricted reborrowing.
- Implicit `Copy`, `Clone`, reference counting, or garbage collection.
- Persistent `ins` fields or implicit mutable iteration.
- ABI stability for unsupported or host-dependent aggregate layouts.
- Editor-side struct ownership analysis.
- A new ownership role or a replacement for `erg`, `abs`, `dat`, and `ins`.

## 2026-12-08: an `ins` argument does not reach through an `abs` field (bug #209)

A holder with an `abs` field observes the participant it was built from; the
holder never becomes its owner and never acts on it. REQ-VIEW-0014 already
rejected an `erg` or `dat` participant made from the field (E1010) and an
assignment through it (E1095), but an `ins` argument whose place went through
the field (`fill(held: ins holder.held)`) was accepted: the callee received an
exclusive loan of a value the holder may only read, and wrote to a source that
the holder keeps frozen. The loan is now rejected with E1095, the code of the
assignment it is equivalent to, whatever the depth of the path: a field or an
element under the `abs` field, or an `abs` field of a nested holder. The rule
REQ-VIEW-0014 is unchanged; the analyzer now applies it to the `ins` role.

## 2026-12-08: the escaping-view diagnostic names the field and the scope (bug #212)

A value whose field holds a view takes part in an action that would carry the
view past the participant it observes: a return, a store through an `ins`
parameter or a store in a place that lives longer. REQ-DIAG-0001 asks the
diagnostic to name the three things the reader needs to see that: the field
that holds the view, the participant the view observes, and the scope that
ends that participant. E1018 named only the participant. The error now has its
own kind, `EscapingFieldView`, with the field path inside the escaping value
(`b`, `inner.b`, or the variant of an enum payload such as `Some`), the origin,
where the origin is declared and where its block ends. The message reads
`borrow `local` cannot escape its scope: field `b` holds a view of `local`,
which ends with the block that declares it`, and a temporary value is named as
such and ends with its statement. The JSON diagnostic carries two related
locations, "`local` is declared here" and "`local` ends here". The code stays
E1018, the start of the message is unchanged, and a direct `return view` of an
`abs` binding keeps its message.

## 2026-12-08: a fresh owner is not the value of an `abs` field (bug #215)

The participants of `erg held = Held { b: make() }` show why the program cannot
be accepted. The verb `make` hands a new `Buffer` to its caller. The holder
`held` takes part through its `abs` field `b`, which only observes a
participant that another owner keeps (2.3, REQ-CLEAN-0020). No other
participant receives the buffer: no binding owns it and no scope's exit list
names it. The holder can be handed on with `dat`, so the buffer cannot belong
to the scope that builds the holder either. The buffer therefore had no owner
and leaked: valgrind reported 24 bytes, plus 3 indirect, definitely lost. The
same happened with `Buffer[3]`, with `ref make()`, with an `if` that makes a
buffer in a branch, and with an `abs` enum payload (`Slot.Kept(make())`).
Releasing it from a hidden owner would be the hidden state that ADR-0125
rejects.

An `abs` binding differs (ADR-0146 [B8], REQ-CLEAN-0082): a binding has a
scope, so the binding's scope owns a fresh value the binding observes and
releases it at every exit. A field has no scope of its own.

[REQ-VIEW-0098] A value that makes a fresh owner of a type that owns a resource
is rejected as the value of an `abs` field of a struct literal, of an `abs`
enum payload or of an element whose slot is written with `abs`, with `E1160`.
Such values are:

- a buffer literal;
- the owned result of a verb or a role method, and the value of a placement;
- a struct literal or an enum constructor;
- a field or an element read out of a value that nothing holds
  (`make_pair().left`, REQ-CLEAN-0090);
- any of these written with `ref`.

An `if` or `case` value is rejected when any branch makes a fresh owner, and
so is a branch whose value is an `erg` or `dat` binding declared in that
branch. A value whose branches all yield views is accepted.

A later field, payload or element that can leave the verb or the loop changes
nothing about the value before it (REQ-OWN-0138 in ADR-0129): in
`Held { b: make(), n: ask()?, }` the program names no owner of the buffer, so the
literal is `E1160` as it is with `n: 1`. (2026-12-27, GitHub issue #413: the step
that held the buffer until the `?` had acted was taken for its owner.)

Whether a type owns a resource is judged by role: an `abs` field observes and
owns nothing. A struct whose fields are all `abs`, or hold no resource, owns no
resource, so `Outer { h: Held { b: ref a } }` is accepted. A pack holds only
scalars and is not affected. A `?` that is the whole value of the field
(`Held { b: make_result()? }`) is not affected either: the statement is
rewritten first, so a generated `erg` local owns the payload and the field
observes that local. A `?` that is the value of an arm of an `if` or `case`
makes that arm fresh (ADR-0146, 2026-12-08, bug #217): `Held { b: if c {
make_result()? } else { make() } }` is rejected like the same value without the
`?`. Inside a `return`, the check of the returned
value runs first, so a returned holder of a temporary keeps its `E1018`
(REQ-DIAG-0001).

The fix is to bind the value to an `erg` binding first and let the field
observe it: `erg buffer = make(); erg held = Held { b: buffer };`. When the
holder should own the value, the field is declared `erg`.

States, for `erg buffer = make(); erg held = Held { b: buffer };`:

```text
buffer = erg, Active + Frozen     released at the end of its scope
held   = erg, Active              held.b observes buffer, releases nothing
```

### 2026-12-28: a part of a new value ends with it (GitHub issue #418)

```actus fails=E1160
struct Note { n: Int, }
struct Shelf { note: Note, erg page: Buffer, }
struct Seen { abs p: Note, }

verb make() -> Shelf {
    return Shelf { note: Note { n: 2, }, page: Buffer[4], };
}

verb main() {
    erg seen = Seen { p: make().note, };
    println(int: seen.p.n);
}
```

Who takes part: `make` acts and hands over a new `Shelf`. The program gives it
no owner, so it belongs to the statement, which ends it (REQ-CLEAN-0040): its
contract runs and its page is released. `note` takes part as `abs`, a
participant that is only observed. What is observed belongs to somebody, before,
during and after the action, and here the owner ends first. `seen` lives on and
observes a part of a `Shelf` that is no more.

Two ways to accept the program were rejected. The part does not leave its value
for the view: `abs` takes nothing, and a `Shelf` whose part was taken would end
without its contract. The value does not live longer for the view either: a
participant that the program does not name would end at a place that the program
does not show (ADR-0125).

[REQ-VIEW-0127] A view that is still there after the statement observes no part of a new value
that no participant holds, when the end of that value acts: when its type has something to release
or a drop contract. An `abs` binding of such a part, `abs note = ref make().note;`, is `E1010`. An
`abs` field, an `abs` payload and an element that is written with `abs` are `E1160`, because their
holder can be handed on. A part is a field or an element at any depth, whatever role the field is
declared with, and an arm of an `if` or a `case` is judged like the value itself. What a pattern of
a `case` binds out of such a value leaves the `case` neither as a view nor in a holder (`E1018`).

Accepted stays:

- a view that ends with the statement: an `abs` argument, a comparison, the
  subject of a `case`;
- a scalar, which is a value and no participant (ADR-0126);
- a part of a value whose end does nothing;
- a view that the new value holds, because it observes another participant;
- a part of the payload of a `?`, because the payload has an owner
  (REQ-CLEAN-0047).

The fix is the one of REQ-VIEW-0098: name the owner, `erg shelf = make();`, and
observe its part, `Seen { p: shelf.note, }`.

## 2026-12-09: a field of type `Result` has a layout (bug #228)

`struct H { erg r: Result[Int, Int], }` declares a holder whose `erg` field
owns a `Result` participant. The holder is the owner that acts; the field is
part of it (REQ-OWN-0020) and takes part in every action the holder takes part
in: it is observed when the holder is passed `abs`, handed over with the holder
when it is passed `dat`, and replaced by an assignment through the active
holder (REQ-OWN-0021). Nothing in this is new to the model: a `Result` field is
an `erg` field like an `Option` field or a field of a declared enum, and
analysis already accepted it. Code generation did not: the neutral layout
registry of section 5 had a layout for `Option[T]` and for every declared enum
but none for `Result[T, E]`, so `erg h = H { r: Result[Int, Int].Ok(5) };`
passed check and stopped the build with "aggregate `H` has no neutral layout",
on both back ends. A `Result` held in an enum payload, in an `Option` or in
another `Result` stopped the build the same way.

[REQ-CG-0022] Every type that analysis accepts as a value stored by value has a
neutral layout, whether it is a binding, a struct field, an array element or an
enum payload. `Option[T]` and `Result[T, E]` are laid out like a declared enum:
a 4-byte discriminant at offset 0, then the bytes of the largest payload at the
largest alignment that any payload needs (REQ-CG-0032), the whole rounded up to the larger of 4 and that alignment. A layout
is computed with the declarations whose layout is already being computed, so a
struct that holds itself by value through an `Option` or a `Result` field has
no layout and the build stops with an error instead of recursing without end.
2026-12-10: the value of the discriminant of each variant is REQ-CG-0033
(ADR-0147); `None` is 0.

The program now builds, and the states are those of any `erg` field:

```text
erg h = H { r: Result[Int, Int].Ok(5) };   h = erg, Active   h.r holds Ok(5)
h.r = Result[Int, Int].Err(3);             h.r's old payload is released first
take(h: dat h);                            h = Moved, h.r handed over with h
```

A `Buffer` in the field's `Ok` is released once: when an assignment replaces
it, when the holder is handed over, or at the end of the holder's scope
(REQ-CLEAN-0017, REQ-CLEAN-0018). No program changes its check result.

The note covers the qualified constructor, `Result[Int, Int].Ok(5)`. A
contextual `Ok(5)` or `Err(2)` written as the value of a field or assigned to a
field takes the field's type through the rewrite of REQ-CG-0015 since bug #227
(ADR-0136).

### 2026-12-09: a type parameter was taken for a recursive type (bug #232)

The check of REQ-TYPE-0003 (`E1044`) built its graph of which declaration
holds which from the spelling of each field and payload type, and it read the
payloads of `Result[T, E]`, `Option[T]` and of the generic structs and enums of
the program as they are declared, with their parameters. A struct named `T` or
`E` that holds a `Result[Int, Int]`, an enum named `E` with a
`Result[Int, Int]` payload, or a struct `S` that holds a `Box[Int]` of a
`struct Box[S]` was then rejected as recursive: the walk met the parameter and
took it for the program type spelled like it. The model decides what a value
holds: a `T` that holds a `Result[Int, Int]` holds two `Int`s at most, and no
`T` takes part in it. A type parameter now names no declaration, and the type a
field or payload names is found by its canonical identity (ADR-0108,
ADR-0141), so a type of another module is never confused with a type of the
program that shares its spelling.

The graph was also walked in the order of a hash table, so a cycle of two types
named one or the other from run to run, and the error pointed at the type the
walk started from, not at the type it named. The types are now walked in the
order of their names, and the message names the type at which the cycle closes
and points at that type's declaration.

### 2026-12-09: a type held through a type argument was not seen (bug #231)

The same check never looked into type arguments, so `struct S { erg o:
Option[S], }`, a field of type `Result[S, Int]`, a `Box[S]` of a
`struct Box[T] { item: T, }`, an enum `L` with a payload `Option[L]`, and two
types `A` and `B` where `A` holds an `Option[B]` and `B` holds an `A` were
accepted, and code generation then failed on them. In the model a value of
`S` is a participant whose owner (`erg`) holds every part of it; `Some(s)`
holds a whole `S` as its part, which holds an `Option[S]` again, so no value
of `S` is ever complete. REQ-TYPE-0003 rejects it: a definition must stay
layout-finite.

A type now holds in place each field and payload that is not a view, and, of
each generic type it holds in place, every type argument whose parameter that
type holds in place: the arguments are put in place of the parameters.
`Option[T]` and `Result[T, E]` hold their parameters in place; a generic struct
holds the parameter of an `erg` or plain field; a parameter that only an `abs`
field or an `Option[abs T]` mentions is not held in place. A view takes no
part in the size: `Option[abs S]` holds the address of an `S` that an arena
owns and the link only observes (`examples/arena_tree.act`), and an `abs`
field holds an address. Both stay accepted, as before.

An `abs` or `ins` field, or a payload written `abs L`, that names a
declaration still closes a cycle through it: `struct S { abs o: S, }` and
`struct W { s: S, } struct S { abs w: W, }` were rejected before and are
rejected now. Its type arguments are behind the address and are not walked, so
`struct S { abs o: Option[S], }` stays accepted. Whether a view field that
names its own type directly should be accepted is a separate decision that
this fix does not make.

A fixed array `Array[T, N]` holds its `N` elements in place, so under
REQ-TYPE-0003 its element type counts like a type argument held in place:
`struct S { erg a: Array[S, 2], }`, `Array[Option[S], 2]`, an enum payload
`Array[L, 3]`, a `struct Buf[T, N: Usize] { items: Array[T, N], }` used as
`Buf[S, 2]`, and `Option[Array[S, 2]]`, `Result[Array[S, 2], Int]` or
`Box[Array[S, 2]]` are rejected with `E1044`. An array of views,
`Array[abs S, N]` or `Array[Option[abs S], N]`, holds addresses; an `abs`
field of an array type holds an address; an array of a type that does not
hold `S` holds no `S`. These stay accepted.

### 2026-12-09: an assignment to a moved owner never reaches the value it moved (bug #235)

```actus
erg x = P { a: 1, };
erg y = x;
x = P { a: 2, };
```

`erg y = x;` hands the value of `x` to `y` (REQ-OWN-0024): `y` is the active
owner of `P { a: 1 }` and `x` is moved. `x = P { a: 2, };` gives `x` a new
value and makes it active again (REQ-OWN-0049); it releases nothing, because
`x` holds nothing (REQ-CLEAN-0055). The value `y` owns takes no part in this
action, so it must stay `P { a: 1 }`. It did not: `y.a` read 2 on both back
ends.

A move of a struct shares its storage instead of copying it, which is right as
long as only one active owner uses that storage, and a moved owner never uses
it again until it is assigned. The assignment of a struct literal to a whole
owner wrote the new fields into the owner's storage, one by one, also when the
owner was moved; that storage was the storage of `y`. A large struct, whose
storage is a heap block of its own, was released twice, by `y` and by `x`, and
after `drop(x)` the literal was written into the block the drop had released.
An assignment from a call, another binding, an `if` or a `case` value, or a
constructor already gave the owner the storage of the new value; only the
struct literal was written in place.

[REQ-CG-0024] An assignment to an owner whose value was moved or dropped
builds the new value in storage of its own and gives the owner that storage;
it never writes into the storage the owner had, which may belong to the owner
its value moved to or may have been released. An assignment to an owner that
holds its value may still write the new value into the owner's own storage,
after the old value's owned fields are released (REQ-CLEAN-0021).

Analysis records the span of every assignment to a moved or dropped owner in
`SemanticModel::reviving_assignments`, and code generation builds a struct
literal assigned at such a span like the value of a declaration. A move keeps
sharing the storage, so no move copies a value; only the owner that receives a
new value gets new storage. Every kind of struct is covered: a plain struct, a
generic struct, a struct that owns a `Buffer` (released once, by its new owner)
and a large struct, after a move into a binding, a field, a struct literal, an
`Option`, a `Result`, an enum payload, an array element or a `dat` parameter,
after `drop`, and inside every loop form together with the copy that the loop
header makes of its carried values (REQ-CG-0023). No program changes its check
result.

### 2026-12-09: a struct literal reads its owner before it writes it (bug #245)

```actus
erg x = P { a: 1, b: 2, };
x = P { a: x.b, b: x.a, };
```

The assignment is one action with one participant: `x`, the active owner
(`erg`), is given a new value made from the value it holds. The fields the
literal reads, `x.b` and `x.a`, are parts of the value `x` holds before the
action; the new value replaces it only when the action ends (REQ-OWN-0026,
REQ-CLEAN-0021). The program must print `2` and `1`. It printed `2` and `2` on
both back ends: the literal was written field by field into the storage of
`x`, so `b: x.a` read the field that `a: x.b` had already written. A nested
field (`x = N { a: x.inner.b, inner: I { b: x.a, .. } }`) and an `Option` built
from `x` before such an assignment were wrong the same way, and a large struct
that owns a `Buffer` was released by the assignment before the new fields were
written into the released heap block.

[REQ-CG-0025] A struct literal assigned to a whole owner is built in storage of
its own before the owner is written, so every field it reads, also a field of
the owner itself, is read before any part of the owner changes. The owner then
takes the new value, after the value it held was released as analysis planned.

The owner takes the literal's storage, so the literal is not copied. Only a
large struct (a heap block of its own) whose value owns nothing else keeps its
block: the literal is copied into it and the literal's block is freed, because
an assignment releases no heap block of a value that owns no resource. A
literal assigned to a field (`h.p = P { a: h.p.b, .. }`) and an enum or a
`Result` rebuilt from the value it held were already built before they were
stored. No program changes its check result.

### 2026-12-09: a value field leaves only with its struct (bug #251)

`x = P { p: x.q, q: x.p, };` swaps two fields of `x` through a literal of the
owner. With `erg` fields it is accepted and every value is released once; with
value fields (no role) it was rejected with `E1010` "invalid dat argument
`q`", a message that names neither the path nor the reason, and no `dat` is
written in the program.

The participants decide it. The action is the assignment: `x` is the `erg`
destination, the literal reads the old value of `x`, the old value is
released, the new one is stored (REQ-CLEAN-0036, REQ-CG-0025). Reading `x.q`
by value hands `x.q` on, and only a participant can be handed on. An `erg`
field is declared as a sub-owner that can leave its struct (2.2,
REQ-OWN-0022): while the literal runs `x` is partly moved, and the assignment
makes it whole before anything reads it. A value field is declared as part of
its struct, not as a participant of its own (2.1, REQ-OWN-0020): it moves only
with the whole struct. The role that lets the field take part on its own is
written at the field, so the swap of value fields stays rejected and the
message says where to write the role.

[REQ-OWN-0084] A struct, enum, pack, array or buffer is not read by value out
of a value field on its own: not into a binding, an argument, a literal field
or a return, and not by a literal assigned to the same owner. It is rejected
with `E1010`. A scalar value field is read as a value (ADR-0126) and is not
affected.

[REQ-DIAG-0023] The message names the path that is read, the struct that
declares the field and the declaration that would let the field be handed on:
`` `x.q` is a value field of `P`: it leaves only with the whole `P`; declare it
`erg q: I` to hand it on ``.

States, for `struct P { erg p: I, erg q: I, }` and
`x = P { p: x.q, q: x.p, };`:

```text
before the statement:        x = Active
while the literal is built:  x = PartiallyMoved { p, q }
after the assignment:        x = Active          nothing was left to release
```

No program changes its check result; only the message of a move out of a
value field changes. An owner whose `erg` fields were moved out by earlier
statements can now be assigned a whole value as well (ADR-0132, 2026-12-09).

### 2026-12-10: a view of a field that is still there

```actus
erg left = pair.left;
abs right = ref pair.right;
```

`pair` is partly moved, and `pair.right` is a participant that it still owns.
`look(x: abs pair.right)` was accepted and the binding was `E1005`.

[REQ-VIEW-0101] A field that its owner still holds can be observed when another
field has left: by `ref`, by an `abs` field or payload, by a `case abs` and as
the source of a view that a call returns. The view freezes the owner like any
other.

Newly accepted are such views.

### 2026-12-27: a view of a part of what a binding observes

```actus
verb first(abs pages: Array[Page, 2]) -> Int {
    abs page = ref pages[0];
    return page.count;
}
```

`pages` is observed by the verb, and so is each page in it. A page is a participant of its own,
so naming one of them says something new; `ref pages` names nothing that `pages` does not name
already. The declaration asked whether the place ends with a field, so `ref pages[0]` was `E1004`
where `ref pages[0].text`, the argument, the result and the arm `pages[0]` were accepted
(GitHub issue #410).

[REQ-VIEW-0126] `ref` of a part of what an `abs` parameter or binding observes, a field or an
element at any depth, is a view of that part wherever a view is written: in a declaration, a
field, an argument, a result and an arm. It observes the place itself, for as long as the
binding may. `ref k` of the whole binding makes no new view: a declaration and a field reject
it with `E1004`.

Newly accepted are such declarations and fields.

### 2026-12-10: a field handed to an `erg` parameter

`seal(page: dat book.cover)` was accepted and `own(page: erg book.cover)` was
`E1016`, unless the field was a `Buffer`. A call hands its `dat` and its `erg`
participants over alike (ADR-0124), and the `erg` field is a participant of its
own (2.2), whichever of the two roles takes it.

[REQ-OWN-0095] An `erg` field of an owner is handed to an `erg` parameter as
it is to a `dat` one: it leaves the owner, which keeps its other fields, also
when another field has left before.

Newly accepted are such calls; nothing is newly rejected.

### 2026-12-09: a view held by a temporary ends with the temporary (bug #101)

`len(v: dat V { b: a, }); append(ins a, 1u8);` was rejected with `E1016`: the
`abs` field of the literal froze `a` until the end of the block, although the
literal was handed to `len` and nothing observed `a` after the call. The same
held for an enum payload (`count(s: dat S.Held(a))`), a call result that can
hold a view (`len(v: dat wrap(b: abs a))`) and a literal that a statement
discards (`V { b: a, };`).

The participants decide where the view ends. The literal makes a new
participant, a holder that observes `a` in the role `abs`. It is handed to
`len` in the role `dat`: from then on `len` owns it and releases it at its
own exits (REQ-OWN-0039). `len` returns an `Int`, which cannot hold a view
(REQ-VIEW-0021), and a view cannot leave `len` through its `dat` parameter
(REQ-VIEW-0013). After the call no participant observes `a`, so `a` is
mutable again. A holder that a statement discards is released at the end of
that statement (REQ-CLEAN-0040), and its view ends there. The end stays where
the text shows it, at the call or at the `;`, so no last-use analysis and no
run-time state is needed.

[REQ-VIEW-0099] A view held by a temporary, a struct literal, an enum
constructor or a call result that no binding, field or element receives, ends
when the temporary ends: after the call it is handed to with `dat` or `erg`,
when that call's result cannot hold a view, or at the end of the statement
that discards it. An action of the language is such a call: the number that
`append` gives holds no view. A read that gives a scalar ends the temporary it
reads from, and its views with it: `erg n = wrap(b: abs a).b[0];` gives `n` a
number, which observes nothing, and `a` is mutable again after the read. A temporary whose views another value receives, a call
result that can hold them, a binding, a field or an element, keeps its
sources frozen as long as that holder lives (REQ-VIEW-0020, REQ-VIEW-0023).

States, for `println(int: len(v: dat V { b: a, })); append(ins a, 1u8);`:

```text
before the statement:     a = Active + Mutable
while len runs:           a = Active + Frozen     the holder observes a, len owns it
after the call to len:    a = Active + Mutable    the holder was released by len
append(ins a, 1u8):           accepted
```

Newly accepted:

- `println(int: len(v: dat V { b: a, })); append(ins a, 1u8);`
- `erg n = len(v: dat V { b: a, }); drop(a);`
- `V { b: a, }; append(ins a, 1u8);`
- `println(int: count(s: dat S.Held(a))); append(ins a, 1u8);`
- `println(int: len(v: dat wrap(b: abs a))); append(ins a, 1u8);`
- the first of these in the body of a loop;
- `if len(v: dat V { b: a, }) > 0 { append(ins a, 1u8); }`
- `println(int: len(v: dat V { b: a, }) + grow(b: ins a));`
- `erg n = wrap(b: abs a).b[0]; a[0] = 1u8;` (GitHub issue #369).

[REQ-VIEW-0123] An owner that is taken out of a temporary holds the views that its
own type can hold (REQ-VIEW-0104), and no other view of the temporary goes with
it. `erg c = both(b: abs a, p: abs p).c;` with a field `erg c: Buffer` makes `c`
the owner of a buffer, which observes nothing. The rest of the temporary is
released after the read (REQ-CLEAN-0090) with its views, so `a` and `p` are
mutable again. A field of a type with a view of a `Page` keeps `p` frozen and not
`a`. A generic verb does not know what a type parameter `T` can hold, so an owner
that is a `T`, or owns one at any depth, keeps every view of the temporary: with
`struct Tagged[T] { erg own: T, abs page: Page, }`, `erg t = tag(own: dat x, page:
abs p).own; drop(p);` is `E1009` in the verb, whatever type a call gives. The rule holds wherever the owner goes: into a binding, a field, a payload, a
`return`, or a verb with `dat` or `erg`, where the parts after it may already
change `a`. An action that observes the part, `see(c: abs both(..).c, ..)`, takes
nothing out, so the whole temporary lives until the action has ended. The value of
a `?` is no temporary: it is a step of its own that lasts for its block
(REQ-CLEAN-0045). (GitHub issue #380)

States, for `erg c = both(b: abs a, p: abs p).c; a[0] = 1u8;`:

```text
before the statement:     a = Active + Mutable
while the read runs:      a = Active + Frozen     the temporary observes a
after the read:           a = Active + Mutable    c left the temporary, which ended
```

Still rejected: a holder bound to a binding (`erg h = V { b: a, };`), stored
in a field (`o.v = Option[V].Some(V { b: a, });`) or received from a call
(`erg h = wrap(b: abs a);`) keeps `a` frozen to the end of the block, also
after the binding is handed on (`len(v: dat h);`); a holder and a loan of its
source in the same call (`both(v: dat V { b: a, }, x: ins a)`, `E1016`); a
literal that views and moves the same source (`V2 { b: a, c: a, }`, `E1011`);
and a binding declared before an `if` that takes a view in a branch.

### 2026-12-10: the type written on a binding keeps its roles (bug #275)

`erg seen: Option[abs Page] = find(...);` says that `seen` owns an `Option`
whose payload only observes a `Page`. The `abs` was read and then lost: the
binding was taken for an `Option[Page]`, which owns the page, and `actus fmt`
wrote the line back without the role. What a program says about a participant
is its role, so it must not be lost on the way.

- [REQ-TYPE-0034] The type written on a binding has the roles that its type
  arguments are written with, in every check of the binding, in code
  generation and in the source that `actus fmt` writes.

```text
erg seen: Option[abs Page] = find(page: abs page);      accepted; was E1027
erg seen: Option[abs Page] = Option[Page].Some(page);   E1027; was accepted
erg seen: Option[abs Int] = Option[Int].Some(4);        E1147 (REQ-VIEW-0016); was accepted
erg held: Boxed[abs Page] = box(value: dat page)?;      E1165 (REQ-STD-0021); was accepted
```

### 2026-12-10: the largest value

A value is a participant in one place, and every part of it is reached from
that place by a distance. A distance of 2 GiB or more is not one that every
target and back end expresses. A struct larger than that, or larger than 4 GiB,
passed `actus check` and stopped the build with an internal message.

- [REQ-TYPE-0038] A value takes at most 2 147 483 647 bytes. A struct, an enum,
  an array or an instance of a generic type whose values take more is rejected
  with `E1170`, where it is declared or written, or at the call that gives a
  generic verb, of any module, the type argument that makes it. Every
  pointer-sized part counts 8 bytes, so every target rejects the same programs.
  The storage of an `Arena[N]` is such a value: its `N` bytes, and the word that
  counts the used ones.

### 2026-12-11: what a view observes

A participant that only observes another one is safe as long as the place it
observes is there and stays what it was. Everything that keeps it so reads one
fact, what the view observes: the freeze of the participant it observes, the
rejection of a view that outlives that participant, and the choice of what a
verb may return. The fact was found in three places, each for some of the ways
to make a view, and where none of them knew the way the answer was "nothing is
observed". The result of a role method, of a generic verb and of a
conditional, a view in a pack or a deep type, and what a loop left in a place
outside it were such ways: the program was accepted, and the view observed a
place that had ended, moved or been written again.

- [REQ-VIEW-0102] What a value observes follows from the expression that makes
  it, for every expression. A place, and a part of it, is the participant that
  it starts from, or what that one observes when it only observes. The result of
  a call declared `-> abs`, of a verb, a role method, a generic verb or a C
  function, observes what its `abs` arguments do; an `if` or a `case`, what any
  of its arms does; a variable of a `case` that observes, what its subject does.
  Every other value is made where it is written, and the binding that receives it
  keeps it. The views that a value holds observe what its `abs` fields and
  payloads were given, what its binding was given, and for a call what every
  argument observes and holds. A value whose answer is not known is an internal
  error, never a program that is accepted.
- [REQ-VIEW-0103] A type holds a view when it is written with `abs`, or when any
  part of it, at any depth, is or has an `abs` field or payload.
- [REQ-VIEW-0104] A participant that was lent with `ins` goes back to the caller
  with everything that it holds, and the caller does not see what was put into
  it. So it goes back with what it came with: what its own views observe may be
  stored in it, `l = Lexer { src: l.src, at: l.at + 1, };`, and no other view: none
  of a participant of the action, of one that it only observes as well, of one
  that it owns, or of a value that the action makes (`E1018`).
- [REQ-VIEW-0105] Participants are released in the order opposite to their
  declaration. A participant that is declared after a holder of the same scope
  ends before the holder, so the holder keeps no view of it when the release of
  the holder runs a drop contract that could read it (`E1018`). The release of a
  view ends nothing, so the contract of the type that it observes is none of
  these, and a view of a part of the holder itself ends with the holder.
- [REQ-VIEW-0106] A participant that was lent with `ins` can be observed while
  the action lasts, by `ref` or through a value that holds a view, and is frozen
  like an owner until the last view ends. A field or a payload that observes it
  ends with the action: a value that leaves the verb holds no view of it
  (`E1018`), but may hold what the views in it observe, which the caller knows:
  `verb word(ins l: Lexer) -> Word { return Word { text: l.text, at: l.at, }; }`.
- [REQ-VIEW-0107] A view that a turn of a loop stores in a place outside the loop
  lives on: in the next turn, and after the loop when the body ends or leaves with
  `break` or `continue`. What the view observes is frozen there, so a change that
  the body makes before it stores the view is rejected as well (`E1011`). The
  participant is not handed over either, with any role and in any form, while a
  place outside the loop may still observe the part that leaves; another part may
  leave. A view that a verb gives observes the whole participant that the verb was
  given. What a place observes where a turn begins is what any turn may have left
  in it (REQ-VIEW-0110), and giving the place another value ends the observation.
- [REQ-VIEW-0108] An array constructor zeroes its elements, and a zeroed view
  observes nothing. `Array[T, N]()` is rejected with `E1166` when a value of `T`
  has an `abs` field or payload in its zeroed form; an element that holds an
  `Option` of the view starts as `None` and is accepted.

[REQ-OWN-0096] A field of an owner whose other field has left can be lent with
`ins`: it is a participant of its own that the owner still holds. A frozen owner
lends no field.

[REQ-OWN-0130] An action of the language that is given a place takes it as a verb
with the same roles does. `append(handle: ins line.text, byte: b)` is lent
`line.text` where a verb with `ins handle: Buffer` would be: beside a field that
has left, in an element, `append(handle: ins parts[1], byte: b)`, and behind
parentheses, and not while a view observes its owner. `buffer_length`, `crc32`,
`crc32_matches`, `validate_fixed_frame`, `raw_slice`, `copy` and `place` were
judged so already. One difference stays: `append` takes the place only when its
byte is computed, so the byte may be computed with a loan of the same place, as
in `append(handle: ins b, byte: first(b: ins b))`, which is `E1065` for a verb.
(GitHub issue #378)

Newly rejected, each of which read a place that was gone or had changed:

```text
abs v = ref shown(self: abs o);  o = make();  see(x: abs v);       E1011
erg h = any[View](x: dat view(x: abs o));  drop(o);  h.seen        E1009
out.kept = Hv { b: src, };            out is an ins participant    E1018
erg kept = Keeper { ... };  erg b = make();  kept.b = some(x: abs b);
                                      Keeper has a drop contract   E1018
loop { change(x: ins o);  keep = some(x: abs o); }                 E1011
abs v = ref p.part;  change(x: ins p);    p is an ins participant  E1016
erg all = Array[Hv, 2]();             Hv has an abs field          E1166
```

Newly accepted: `abs v = ref p;` and `abs v = ref p.part;` of an `ins`
participant `p`, a verb that returns the `abs` result of a role method of its
`abs` parameter, and an `ins` loan of a field of a partly moved owner.

### 2026-12-11: what a holder holds on each path

A holder takes part in an action with what it holds at that moment, and what it
holds is given to it by the actions before. The compiler asked the last
assignment that the text shows. An assignment in one branch of an `if` then
hid what the other branch had left, a turn of a loop did not know what the turn
before it had left, and a holder of an ended place was returned, stored or read
by a drop contract.

- [REQ-VIEW-0110] A binding holds the views that the last assignment of the
  whole binding gave it, and those that were stored in a part of it since.
  Where paths meet, after an `if`, a `case` and the right operand of `&&` or
  `||`, where a turn of a loop begins and after a loop, it may hold what any of
  them left. What is returned, what is stored and which participants are frozen
  is judged for all of it.
- [REQ-VIEW-0111] The error that `?` hands to the caller leaves the verb like a
  returned value, so it holds no view of a participant of the verb or of a value
  that nothing holds (`E1018`).
- [REQ-VIEW-0112] The payload of an `Option[abs T]`, of a `Result[abs T, E]` or of
  an enum of the program that is written with `abs` is a view wherever it is
  met. The variable of a pattern that binds it observes, in a `case dat` too,
  and so does the binding of what `?` takes out: `abs page = ref find(book: abs
  b)?;`. It is never an owner, in no place that owns: `erg page = find(book: abs
  b)?;`, the assignment `page = find(book: abs b)?;` to an owner and `eat(page:
  dat found)` are rejected like any view (`E1019`, `E1010`).
- [REQ-VIEW-0113] The value of an arm holds no view of a participant that the arm
  declares, which ends with the arm (`E1018`).
- [REQ-VIEW-0114] A participant does not outlive itself. An assignment ends the
  value that its place had, whether the place is a binding, a field, an element
  or a part of what a box holds, so the new value holds no view of a place of it
  (`E1011`): `p = renew(p: abs p);` and `w.p = renew(p: abs w.p);` are rejected
  when a `p` owns a value of a type that a view in it observes, and the same type
  can be given for a type parameter. A new value that can only observe what the
  old one observes is accepted, and so is one that is made of other fields alone,
  `w.p = renew(p: abs w.q);`, and a view that is stored in a part which owns
  nothing. Such a view of one part in another freezes the participant for as long
  as it lives.
- [REQ-VIEW-0116] The type of a view tells what it can observe: a verb of Actus
  hands out a view of a value of that type, which a participant of the call owns
  or observes. A C function is not bound by that: `unsafe extern "C" verb
  bytes(abs s: Array[u8, 4]) -> abs Buffer;` gives a view of the bytes of `s`. So a
  view that a C function gives, or a verb none of whose participants has a part of
  the type of the view, is taken for one of any place of what the call observes,
  in REQ-VIEW-0104 and REQ-VIEW-0114. A verb that gives a view and calls such a
  verb may hand its view on, so it gives one too, as a verb or as the method of a
  role, in the module that declares it and in every other. What a call takes is
  the declaration that it resolves to, whatever its name is.

- [REQ-VIEW-0115] A generic verb does not know whether a value of its type
  parameter holds a view. It may return what it was handed, or put it into a
  participant that it was lent, and the call that gives the type parameter a type
  that holds a view takes it so: the result, and every participant lent with `ins`
  whose type names the type parameter, hold the views of the arguments that were
  handed over or lent for it.

A participant that was handed over with `dat` or `erg` may hold views. The caller
knows what they observe, and hands them over with the participant, so a verb
may return such a participant and what it holds:
`verb step(erg l: Lexer) -> Lexer { l.at += 1; return l; }` is accepted.

Newly rejected, each of which read a place that was gone or released it twice:

```text
erg v = case p { Option.Some(x) => x, _ => make(), };              E1019
if c { h = view(x: abs a); } return h;      h holds a local        E1018
loop { out = h;  h = view(x: abs inner); }                         E1018
check(x: abs local)?;          its error holds the view            E1018
case dat r { Result.Ok(y) => eat(x: dat y), ... }                  E1010
erg y = find(x: abs o)?;       find gives a Result[abs T, E]       E1019
m.k.seen = some(x: abs m.t);   m.k has a drop contract             E1018
```

Newly accepted: a holder that is handed back; an `Option` of a view whose type
has a drop contract, declared before what it observes; a field that takes a
pattern variable of an `Option[abs T]`; and `return Ok(find(x: abs x)?);`, where
`find` gives a view of a parameter. A
participant that was lent with `ins` is observed by a field or a payload
(REQ-VIEW-0106), which was `E1082`. A view that is read out of a field of a
holder observes what the holder observes and not the holder, so it lives on
when the holder ends with its block or with the verb:

```text
{ erg k = hd(t: abs a);  h = hd(t: abs k.t); }        h observes a
verb f(abs a: T) -> abs T { erg k = hd(t: abs a);  return ref k.t; }
verb f(abs a: T) -> H { erg k = hd(t: abs a);  return H { t: k.t, n: 1, }; }
```

The holder that is read stays frozen until then (REQ-VIEW-0022).

### 2026-12-24: one name for two types (GitHub issue #352)

A participant is declared with a role and a type, and the name of the type says
what takes part in the action: which parts it has, and what is released when it
ends. `struct Mark { n: Int, }` beside `enum Mark { On, Off, }` gave one name to
two types. The declarations were accepted, every use of the name meant the
struct, and `erg m = Mark.On;` was rejected at the use (`E1031`), far from the
fault. A pack is a type too, and beside a struct or an enum of its name it was
the same.

- [REQ-TYPE-0080] No two types of one module have the same name, in one file or
  in two. Of a struct, an enum and a pack that share a name the second
  declaration is rejected (`E1029`), whatever the order of the two, and the
  message says what both are. Two modules may each have a type of the name,
  because they are two types (REQ-MOD-0011). A role is no type: it names what a
  participant can do, so it may have the name of the type that performs it.
- [REQ-TYPE-0099] A struct is declared once. A second declaration of its name in one
  file is rejected (`E1029`), also when both write the same fields: a participant is
  of the type that one declaration makes, and equal text does not make two declarations
  one. A struct that several imports reach is still one declaration, and two modules
  that each declare it have two types (REQ-MOD-0011).

2026-12-27, on REQ-TYPE-0099 (GitHub issue #404): `struct A { n: Int, }` written twice
passed the check, though a second enum, pack, verb, constant or role was always
rejected. The analysis took equal fields for the same declaration.

### 2026-12-25: a part that only observes (GitHub issue #357)

A slot that is written with `abs` holds a view: the field `v` of a
`Hold[abs Page]`, an element of an `Array[abs Page, 2]`. Two actions reach such a
slot. One stores a value in it, and the slot observes the value from then on, as
an `abs` field and an `abs` payload do. The other reads it, and what it reads is
a participant that another owner keeps, so it is still observed after the read.

- [REQ-VIEW-0121] An element whose type is written with `abs` is a view. Storing a
  value in it moves nothing: the element observes the value, which stays with its
  owner and is frozen while the array lives. The value outlives the array, and an
  array that was lent with `ins` takes a view of no participant of the action
  (REQ-VIEW-0104), so any other value is `E1018`, as in an element of the type
  `Option[abs Page]`.
- [REQ-OWN-0127] A place that owns takes no participant that is only observed. An
  element or a field whose slot is written with `abs`, and a conditional with
  such an arm, makes no owner: not by a declaration (`E1027`), an assignment to a
  name (`E1027`) or to an element (`E1087`), nor as the result of a verb that hands
  over an owner (`E1026`). The participant stays with the owner that keeps it, and
  the reader observes it with `abs` or hands it on in a slot that observes.

Newly rejected. Each made a second owner of one participant, which was then
released twice, or stored a view that no back end builds:

```text
erg z: Page = h.v;        h is a Hold[abs Page]                    E1027
z = xs[0];                xs is an Array[abs Page, 2]              E1027
return xs[0];             in a verb `-> Page`                      E1026
xs[1] = n;                n is an owner of the verb, xs is lent    E1018
```

### 2026-12-25: a change through a part that observes (GitHub issue #324)

- [REQ-VIEW-0122] A part that only observes leads to a participant that another
  owner keeps. No action changes the participant on that way: no assignment and
  no compound assignment to a part of it, no exclusive loan with `ins` and no
  `append` (`E1095`). The part is a field that is declared `abs`, or a field or an
  element whose slot is written with `abs`, as in `Hold[abs Page]` and in
  `Array[abs Page, 2]`, and it is found at every depth of the path. The owner
  changes the participant where it holds it.

Newly rejected. The first two changed a page that the holder only observed, and
the third gave its buffer new storage, so the owner read storage that was gone:

```text
t.row.cells[1].n = 3;             row is an `abs` field            E1095
t.row.cells[1].n += 3;                                             E1095
append(handle: ins h.p, byte: 7); p is an `abs` field              E1095
h.v.n = 3;                        h is a Hold[abs Page]            E1095
```

### 2026-12-25: an owner for a slot that only observes (GitHub issue #361)

The parameter `dat v: T` of a generic verb is a participant that takes over what
it is handed. In `id[abs Page]` the slot is `dat v: abs Page`, and what it takes
over is a view: the callee observes a page that another owner keeps, so it
releases nothing. An owner that was handed to it left its place, was `Moved`, and
no participant released it. The same is true of an element of an
`Array[abs Page, 2]` that was given a page which nobody holds.

- [REQ-OWN-0128] An owner is not handed over to a parameter that is declared
  `erg` or `dat` and whose type is written with `abs`, whether the call writes that
  type or infers it from another argument (`E1025`). The rule holds for every form
  of the owner: a name, a field, the result of a call, a literal. A scalar has no
  owner and its type is not written with `abs` (`E1147`). A participant that the
  callee only observes takes part with `abs`: `id(v: abs p)` for a parameter
  `abs v: T`.

REQ-VIEW-0098 covers the element: a fresh owner that is stored in an element
whose slot is written with `abs` is `E1160`, as in an `abs` field and an `abs`
payload. A value that has a name stays with its owner (REQ-VIEW-0121).

The code of the call is `E1025`, because its sentence is the fault: the parameter
is of the type `abs Page` and the argument is of the type `Page`.

Newly rejected. The first four never released the page:

```text
id[abs Page](v: dat p);           id takes `dat v: T`              E1025
id[abs Page](v: mk());                                             E1025
pair(a: abs held, b: dat p);      T is `abs Page` by `held`        E1025
id[abs T](v: dat t);              in a generic verb                E1025
xs[1] = mk();                     xs is a `dat` Array[abs Page, 2] E1160
```

### 2026-12-26: a view for a type that a verb hands on (GitHub issue #371)

A generic verb that hands a participant of the type `T` on, `take(v: dat v)`, needs a
participant that it can hand over: one that it owns. With `T` as `abs Page` the
participant is a page that somebody else keeps. The verb observes it, so it has
nothing that a new owner could take. The body of the verb is right for every type
that owns its value, so the fault is the call that chooses `abs Page`.

- [REQ-OWN-0129] A call gives no type written with `abs` for a type parameter whose
  participant the called verb owns or lends, itself or through another generic verb
  (`E1025` at the call). The verb owns the participant when it hands it on with `dat`
  or `erg`, binds it to an `erg` binding, assigns it to a binding or to a field, stores
  it in a field that is written with `erg`, drops it or returns it. It lends it with
  `ins`. It makes no difference whether the call writes the type or infers it, and in
  which module the verbs are. A verb that only observes the participant, or that builds
  a value with a slot that takes the type argument as it is given, such as the payload
  of an `Option` or the field `v: T`, takes the type: with `abs Page` that slot observes
  (REQ-VIEW-0124).

Newly rejected. `check` accepted all of them, and the build of the instance failed:

```text
verb first[T](dat g: Option[T]) -> Int     hands v on with `take(v: dat v)`
first[abs Page](g: dat pages);                                        E1025
first(g: dat Option[abs Page].Some(p));    infers `abs Page`          E1025
verb second[T](dat g: Option[T]) -> Int    calls first(g: dat g)
second[abs Page](g: dat pages);                                       E1025
```

The same holds for the other actions that need an owner (GitHub issue #377). With `v`
the payload of a `dat g: Option[T]`, each of these verbs was accepted for `abs Page`
and its instance was not built:

```text
erg h = v;            the binding owns what it takes
o = v;                so does the binding `erg o` or `ins o: T`
drop(v);              only an owner is dropped
return v;             in a verb `-> T`, which hands the caller an owner
lend(v: ins v);       an instrument is lent by the one that has it
Own[T] { v: v, }      with `struct Own[T] { erg v: T, }`
```

A verb that was lent `ins v: T` may lend `v` on: the caller of the verb owns it.

### 2026-12-26: a slot that a type argument makes observing (GitHub issue #382)

A struct has a slot for every participant that it holds, and the slot has a role: it
owns the participant or it only observes it. The role is written on the field,
`abs v: Page`, or it comes with the type that the slot is given, as in
`struct Cell[T] { v: T, }` with `Cell[abs Page]`. In both the holder observes a page
that somebody else owns, so both take the same participants.

- [REQ-VIEW-0124] A slot that observes takes every participant of its type that can
  be observed: an owner, a field or an element of one, and a view of one. It makes no
  difference whether the field is written with `abs` or its type is a type parameter
  that is given `abs Page`. The slot freezes the owner (REQ-VIEW-0011), keeps no owner
  that nobody holds (REQ-VIEW-0098), is assigned no other participant (REQ-VIEW-0122)
  and releases nothing when the holder ends.

States, for `erg c = Cell[abs Page] { v: page, };`:

```text
before the literal:       page = Active + Mutable
while c lives:            page = Active + Frozen     c.v observes page
after c has ended:        page = Active + Mutable    page was never moved
```

Newly accepted:

```text
erg c = Cell[abs Page] { v: page, };          the slot of a type parameter observes an owner
erg s = Seen { v: pages[0], };                `abs v: Page` observes an element of an Array[abs Page, 2]
erg n = Nest[abs Page] { c: Cell[abs Page] { v: page, }, };
```

Each was `E1033`: the slot took only a participant that was held as the type argument
writes it, and the field written with `abs` took none that was observed as an element.
Still rejected: `eat(p: dat page)` while `c` lives (`E1011`), `Cell[abs Page] { v: mk(), }`
(`E1160`) and `c.v = other;` (`E1095`). A field written with `erg` owns what it
takes, so `Own[abs Page] { v: page, }` stays `E1033`.

- [REQ-OWN-0132] A field that owns takes no part of a place that only observes it
  (`E1033`). The field `v` of a `Cell[abs Page]` and an element of an
  `Array[abs Page, 2]` have an owner somewhere else, so they cannot give their page to
  another struct. A field that is written with `erg` owns whatever its type argument
  says, so a literal of `Own[abs Page]` with a field `erg v: T` takes neither a page
  nor a view of one; the field that observes is written without a role or with `abs`.
  An arm of a conditional gives what it would give alone. (Added 2026-12-27.)

```text
struct Own[T] { erg v: T, }      erg c = Cell[abs Page] { v: page, };
erg o = Own[abs Page] { v: c.v, };              E1033; was accepted as an owner of a view
erg o = Own[Page] { v: if q { c.v } else { mk() }, };
                                                E1033; was accepted, `page` was released twice
erg t = Text { v: seen.v, };                    `erg v: Buffer` from a Cell[abs Buffer]:
                                                E1033; was accepted, released twice
```

- [REQ-OWN-0135] No action takes a participant out of a slot that only observes it. An
  argument that names such a field or element is `E1010` with `erg` as it is with
  `dat`, at every depth: the holder has a view, so it has nothing to hand over, and the
  page stays with its owner. It is so for a verb, a generic verb, a role method with
  `erg self` and a role bound. The operand of a `?`, which hands its `Result` over, is
  judged in the same way. A number and a `String` are values that no owner releases, so
  `erg` takes them from such a slot as before. (Added 2026-12-27, GitHub issue #393.)

```text
erg c = Cell[abs Page] { v: page, };
te(p: dat c.v)                   E1010, as before
te(p: erg c.v)                   E1010; was accepted, `page` was released twice
te(p: erg d.c.v)                 E1010; `d` is a Nest[abs Page]
erg p = r.v?;                    E1010; `r` is a Cell[abs Result[Page, Fault]], its page was
                                 released twice
```

- [REQ-VIEW-0125] An operator that compares two participants observes both, so it does
  not ask who owns them: a slot that observes is compared with every value that a field
  written with `abs` is compared with. (Added 2026-12-27.)

```text
enum Side { Left, Right, }       erg c = Cell[abs Side] { v: side, };
c.v == Side.Left                 accepted; was E1025, `abs Side` beside `Side`
sides[0] != c.v                  accepted for an Array[abs Side, 2], as before
```
