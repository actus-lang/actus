# ADR-0030: Lexical Scoped Arenas for Zero-Cost Cyclic Allocations

- Status: Accepted
- Date: 2026-09-26
- Scope: bounded arena allocation and lexical bulk release

## Context

Graphs, trees, and other cyclic structures cannot always be represented as a
simple ownership tree. A per-object ownership protocol would make these
structures verbose and can introduce reference-counting or interior-mutability
overhead. Actus still needs deterministic reclamation and must not require a
garbage collector.

## Decision

Actus will provide `Arena[N]` as an owned `erg` resource with a compile-time
capacity or target-defined bounded storage contract. Objects allocated from the
arena are addressed by arena-derived references. `ins` permits exclusive
construction or mutation during a call, while `abs` permits read-only graph
traversal.

A value placed in an arena is bound with `erg`, as in
`erg node = arena.place(value: Node { value: 1, });`. The binding owns the
placed value (ADR-0125) and carries the provenance of the arena; a call lends
it with `ins` or views it with `abs` like any other owner. A local binding is
never declared `ins`, because `ins` is an instrument lent for one call
(REQ-VIEW-0090, E1151); before E1151 an arena reference could be written
`ins node = arena.place(...)`, and that form is now rejected with a fix that
writes `erg`.

[REQ-OWN-0098] The value that a placement gives is a participant like any
other. Its owner hands it on with `dat`, stores it in a field, an element or a
payload, lends it, observes it, gives it another value and ends it, and each of
these is what it is for the same value in the frame of the verb: the arena
tells where the value lies, not what it is.

[REQ-VIEW-0073] References cannot outlive the arena's lexical scope and cannot
be stored in an owner with a longer lifetime.

[REQ-CLEAN-0067] At scope exit, the arena releases its backing storage in one
deterministic bulk operation. Individual objects do not receive independent drop
actions unless their type explicitly declares a required external cleanup
contract. The common case therefore has constant-time arena teardown and no
per-object deallocation walk.

## Allocation and safety contract

Arena capacity exhaustion is a checked operation and returns a typed failure
or is rejected when the capacity is statically known to be insufficient.

[REQ-VIEW-0074] Arena references carry provenance tied to one arena root.
Combining references from different arenas into one view is rejected.

[REQ-VIEW-0075] Moving or dropping the arena while a derived view is live is
rejected by the ownership state machine.

The representation and alignment of arena objects are target contracts. The
arena API does not define a general-purpose global allocator and does not
permit hidden process-wide storage.

## Arena parameters

[REQ-VIEW-0076] An arena received as an `ins`, `erg` or `dat` parameter is a
lexical arena of the callee: it carries provenance, so the callee can `place`
into it (bug #81).

[REQ-VIEW-0077] An `ins` arena stays the caller's; a value placed in it cannot
be returned and cannot be stored into another `ins` parameter, because both
would outlive the call while the callee cannot see how long the caller keeps the
arena (`E1077`).

[REQ-OWN-0002] An `erg` or `dat` arena parameter is owned by the callee and
may be returned as the arena itself, which hands the caller's storage back
whole; a value placed in it follows the same rules as a value placed in a
local arena.

[REQ-CLEAN-0068] Assigning a new arena to an arena binding keeps the binding's
provenance and releases the arena it replaces (bug #80, ADR-0125).

## Local arenas stay in their verb

The storage of an arena that a verb creates, `Arena[N]()` in its body, is a
fixed slot of that verb's frame on both back ends (ADR-0125). It ends when the
verb returns, so the arena cannot outlive the verb.

[REQ-OWN-0001] An arena created by a verb is local to that verb: returning it,
alone or inside a value that holds it (a struct that owns it, ADR-0130, an
enum payload or an array), or storing it into a place the caller owns, such as
a field of a holder parameter, a whole `ins` holder parameter or an element of
a parameter array, is `E1077`. Only an arena the verb received as an `erg` or
`dat` parameter can be handed back (REQ-OWN-0002); once such a parameter is
given a new arena, it holds a local arena and can no longer be returned.

[REQ-CLEAN-0069] Assigning a new arena to an `ins` arena parameter itself stays
accepted: the caller's arena is emptied in place and keeps its storage (bug
#80), so nothing refers into the callee's frame.

Until bug #143 this was not checked: `verb make() -> Arena[64] { return
Arena[64](); }` compiled, and the returned arena referred to the released
frame of `make`.

## Constraints and verification

- [ ] Define `Arena[N]` layout and target alignment rules.
- [x] Track arena provenance in semantic analysis (declared and inferred
  bindings, assignments, `ins`/`erg`/`dat` parameters).
- [ ] Enforce non-escaping `ins` and `abs` references.
- [x] Lower teardown to one deterministic bulk release operation (ADR-0125:
  the arena is emptied at every exit of its scope; its storage is a fixed
  slot of the verb on both back ends).
- [ ] Test cyclic graphs, exhaustion, nested scopes, and cross-arena rejection.
- [ ] Verify bare-metal operation without a host allocator.
