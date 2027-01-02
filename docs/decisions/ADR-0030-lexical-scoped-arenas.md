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
rejected by the ownership state machine. A view that an earlier turn of a loop
stored in a place outside the loop is live until that place is given another
value (`E1079`).

The representation and alignment of arena objects are target contracts. The
arena API does not define a general-purpose global allocator and does not
permit hidden process-wide storage. The storage of an arena is aligned for 16 bytes,
which is the widest alignment of a type of the language (REQ-CG-0124 in ADR-0148).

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

[REQ-CLEAN-0068] Assigning a new arena to an arena binding, or to the field of
a holder, releases the arena it replaces (bug #80, ADR-0125), and the binding
places into the new one. An `Arena[N]()` empties the arena that the place has,
and the storage stays; a place whose arena moved away gets new storage. A value
that was placed in the released arena ended with it, so it is not read any more
(`E1079`): not after the assignment, nor after an `if` with a path that
assigns, nor in the next turn of a loop.

[REQ-CLEAN-0099] Which owner has an arena, and in which arena a value lies, are
facts of the path. Where the paths of an `if`, a `case`, `&&`, `||` or a loop
meet, a value lives on if, on every path that arrives, the arena in which it lies
on that path has a living owner. These can be different arenas and different
owners: a path that empties the arena and places the value again leaves it alive.
From there on the value ends with each owner that may have its arena (`E1079`).
An owner that a path gives another arena has one arena after the join, and places
into it, and so has the value of a conditional whose arms hand over different
arenas. An arena that comes back to an owner that had it before (`c = b; b = c;`)
has had a living owner all the way, so what lies in it lives on. A turn of a loop finds a value where the turns before it left it. A path
that leaves the verb does not arrive.

## What ends an arena

The owner of an arena takes part in an action with its arena and everything
placed there. The owner of a placed value keeps the value (REQ-OWN-0098), but
not the place that it lies in. So what ends an arena, `drop(arena)`, an
assignment, or a verb that takes it over with `dat` or `erg`, takes place only
where nobody reaches into it any more.

[REQ-OWN-0100] An arena does not end, and is not given to a verb that may end
it, while the owner of a value placed in it still has something to release: a
`Buffer`, a box, a drop contract. The release of that value would read the
arena after its end. It is `E1079`; `drop` the value first, or hand it on. An
owner that moves to another name or into a holder takes its values along
(REQ-OWN-0045) and ends nothing. Only what the owner still holds counts: a part
that has left is released by its new owner, and nothing here reads it.

[REQ-OWN-0125] `place` takes its arena when it acts, after its value was
evaluated (REQ-CG-0039). A value that hands the arena over, drops it or takes it
out of its holder leaves nothing to place in (`E1016`), and one that gives the
participant another arena changes what the placement was lent (`E1065`). Both
point at the arena. A part of the value that lends the same arena with `ins`
gives it back whole (REQ-VIEW-0117) before `place` acts, so a placement may stand
inside the value of another one.

[REQ-OWN-0101] A verb that takes an arena over does not get a value placed in
it, or a view of one, beside the arena: the verb may end the arena while it
still has the other participant (`E1079`).

[REQ-VIEW-0119] An action takes its participants when it acts, after its last
part was evaluated (REQ-CG-0039). A participant that it takes or observes, or
that is reached through a view that one holds, lies in an arena that still lives
then; a later argument that ended the arena leaves nothing to take part
(`E1079`, at the participant). A literal and a payload under construction hold
the views of their parts: a later part that ends an arena while an earlier part
observes a value placed in it is rejected as well (`E1079`, at the later part).
A scalar was read when it was written, and is not judged again.

[REQ-VIEW-0117] A participant that the caller lent with `ins` comes back with
the arenas it had: the verb may place into them, and does not give it another
arena (`E1079`). The owner keeps what it placed in the arena during the loan and
reads it after the loan, and the verb cannot see that. A value that holds an
arena is therefore not lent with `ins` to a generic verb, for a participant of a
type parameter, beside another participant of one: the verb may put the other in
its place.

[REQ-OWN-0102] The storage of an `Arena[N]()` is made once for all turns of a
loop. An arena that a turn makes ends with the turn: storing it, alone or in a
value, in a place that is declared outside the loop is `E1077`. The exception is
the assignment of an `Arena[N]()` to a place whose arena did not move away,
which only empties that arena (REQ-CLEAN-0068).

[REQ-OWN-0099] An array constructor zeroes its elements, and a zeroed arena
would be an owner without storage. An element that is an arena, or owns one in a
field or in its first variant, is `E1166`; let each element hold an `Option` of
it.

An arena itself has a provenance too (REQ-VIEW-0074): a value that holds an arena is not placed
in another one (`E1078`).

## Local arenas stay in their verb

The storage of an arena that a verb creates, `Arena[N]()` in its body, is a
fixed slot of that verb's frame on both back ends (ADR-0125). It ends when the
verb returns, so the arena cannot outlive the verb.

[REQ-OWN-0001] An arena created by a verb is local to that verb: returning it,
alone or inside a value that holds it (a struct that owns it, ADR-0130, an
enum payload, an element or a box), or storing it into a place the caller owns, such as
a field of a holder parameter, a whole `ins` holder parameter or an element of
a parameter array, is `E1077`. Only an arena the verb received as an `erg` or
`dat` parameter can be handed back (REQ-OWN-0002); once such a parameter is
given a new arena, it holds a local arena and can no longer be returned.

[REQ-CLEAN-0069, retired by ADR-0030] REQ-VIEW-0117 replaces it: it accepted the
assignment of a new arena to an `ins` arena parameter, which ended values that the caller had placed
in its arena and could still read.

Until bug #143 this was not checked: `verb make() -> Arena[64] { return
Arena[64](); }` compiled, and the returned arena referred to the released
frame of `make`.

## Constraints and verification

- [x] Define `Arena[N]` layout and target alignment rules (REQ-CG-0124 in ADR-0148).
- [x] Track arena provenance in semantic analysis (declared and inferred
  bindings, assignments, `ins`/`erg`/`dat` parameters).
- [ ] Enforce non-escaping `ins` and `abs` references.
- [x] Lower teardown to one deterministic bulk release operation (ADR-0125:
  the arena is emptied at every exit of its scope; its storage is a fixed
  slot of the verb on both back ends).
- [ ] Test cyclic graphs, exhaustion, nested scopes, and cross-arena rejection.
- [ ] Verify bare-metal operation without a host allocator.

## 2026-12-11: what depends on an arena

A placed value is a participant whose storage the arena lends. Where the place
goes, the arena goes along: a new name that the owner moves to, `erg y = x;` or
an assignment `y = x;`, and the value of a conditional whose arm is that place
take the same bytes in the arena, and so do the views and the patterns of it.
Where the participant is handed into another value, it takes the storage of
that value: a field of a literal or of an assignment, the payload of an enum or
of `Option` and `Result`, an element, and the parameter of a verb, which gives
back a value of its own. The bytes are copied there, and the arena has no part
in the new holder. A run shows it: after the arena is emptied and filled again,
such a copy reads what it was given, and a moved name reads the new bytes.

- [REQ-OWN-0103] Only a place that is in an arena keeps it from ending: the
  binding that `place` gives, a name that it moves to, a conditional whose
  value is such a place, and the views and patterns of them. A placed value
  that is moved into a field, a payload, an element or the parameter of a verb
  is copied into the storage of its new holder: the arena may end while the
  copy lives, and the copy may be returned. An arena, and a value that holds
  one, carries its arena wherever it moves (REQ-OWN-0043).

Newly accepted: reading such a copy after its arena was emptied, dropped,
replaced or given away; returning a struct, an `Option` or a payload that holds
one from the verb that made the arena; a struct of copies of values of two
arenas; a field of an `ins` participant given a placed value; a field of a holder
given a value placed in the holder's own arena or in another one; an element of
an array that outlives the arena, given a placed value, also by arms whose values
lie in two arenas (GitHub issue #356). An element that is itself a view observes
the value, so it stays `E1077`. A holder that
is given a view of a value of its own arena stays `E1149` (REQ-OWN-0048), and
`y = x` into an `ins` binding stays `E1077`.
