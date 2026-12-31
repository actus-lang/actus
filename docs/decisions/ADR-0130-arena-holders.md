# ADR-0130: Arena Holders

## Status

Accepted.

## Context

An arena is an owner of its own (ADR-0030): values placed in it carry the
arena's provenance, and the arena may not be moved, dropped or overwritten
while a view of one of its values is live (E1079, bug #48). A struct can hold
an arena in a field, but the analyzer does not treat the struct as the arena's
owner (bug #88):

- `erg h = Hv { a: arena, }; drop(h);` is E1079: the holder inherits the
  arena's provenance, and giving it up is read as a use of a released arena.
- `h.a.place(value: ...)` is E1036 `unknown method place`: a value cannot be
  placed in the arena of a holder at all.

So a struct that holds an arena is unusable, although a struct that holds a
`Buffer` is an ordinary owner of it.

## Decision

[REQ-OWN-0042] A struct that holds an arena is the arena's full owner, as a
struct that holds a `Buffer` is the owner of the buffer.

### 1. An arena field is `erg`

[REQ-TYPE-0011] A field whose type is an arena is declared `erg`. A field of
arena type with another role, or with none, is E1148.

[REQ-COPY-0026] A struct with an arena field cannot be `meta copy`; that is
the existing E1146, because an arena cannot be copied.

### 2. The holder carries the arena's provenance

[REQ-OWN-0043] A value placed through the holder, `holder.a.place(value: ...)`,
has the holder as its provenance root, exactly as a value placed in a local
arena has that arena.

[REQ-VIEW-0041] While a view of such a value is live, moving the holder,
dropping it, assigning to it, moving its arena field out or giving the holder
to a `dat` parameter is E1079, the rule of bug #48 applied to the holder.

[REQ-OWN-0044] A placed value that is not a view does not block the release,
but it may not be read once the holder is gone (E1079 at the read).

[REQ-OWN-0045] When an arena binding moves into a holder, as in
`Hv { a: arena, }`, the values already placed in that arena move their
provenance to the holder.

[REQ-VIEW-0042] A live view of such a value makes the move E1079, as it does
today.

### 3. Giving the holder away moves the provenance

[REQ-OWN-0046] `dat holder`, `erg other = holder` and a field or payload that
takes the holder move its provenance to the new owner. Values placed through
the new owner belong to it.

[REQ-OWN-0047] A value placed before the move cannot be read through the old
name afterwards, because the old name no longer holds the arena.

[REQ-VIEW-0043] An `ins` holder lends its arena for the call: the callee may
place into `holder.a`, and a value placed there follows the rule of an `ins`
arena parameter (E1077: it cannot be returned or stored into another `ins`
parameter).

[REQ-VIEW-0044] An `abs` holder only reads; placing into its arena is rejected
as a mutation through a view.

### 4. Release order

[REQ-CLEAN-0054] A holder is released as every owner is (ADR-0125): its own
drop contract (`perform Drop`) first, if its type has one, then its fields in
reverse declaration order.

The arena field is released in one bulk step (ADR-0030).

### 5. No self-reference

[REQ-OWN-0048] A holder keeps no view of a value that lies in its own arena,
whatever the form of the view: an `abs` field, a payload, a part of a literal,
an element, an arm, or what a verb returned. A view is an observer whose owner
is the arena, and here the arena would be a part of the observer: the holder
would contain a reference into storage it releases itself, and the release order
of rule 4 could not keep both valid. The arena is the one that the holder holds
then: once its arena has left, the holder may observe a value that lies in it.

The rule is about views alone. A placed value that is handed over to a part of
the holder is copied into the storage of the holder (REQ-OWN-0103), in every
form: a name, a placement, an arm, a payload, a part of a literal. The copy lies
in no arena, so it stays what it is when the arena of the holder is replaced or
filled again, and it does not matter in which arena the value lay.

[REQ-OWN-0124] A view that a literal of a holder stores is judged when it was
evaluated, against the arenas that the arena fields of the literal take, in
either order of the fields. The fields are evaluated in the order in which they
are written: once the literal has taken an arena, a value that lies in it can no
longer be read by its name (REQ-OWN-0047, `E1079`), neither to observe it nor to
copy it.

[REQ-DIAG-0006] This is E1149 and points at the field initializer or the
assignment that stores it.

A view of a value placed in another arena follows the existing provenance
rules.

## Consequences

- A struct can own an arena: it can be built, placed into, passed and
  released like any other owner.
- E1079 counts a holder as an arena root; E1148 and E1149 join the catalog.
- Native tests run on both back ends, with valgrind where it is installed, to
  show that each arena is released once and nothing leaks.

## Alternatives Considered

### Forbid structs that hold an arena

Rejected. It keeps the arena a local-only resource and gives no way to build a
graph inside a value that is passed around.

### Let the holder's fields refer into its own arena

Rejected for now. It needs a release order in which the arena outlives the
fields that refer into it, and a rule for moving such a value without
invalidating its own references. That is self-referential ownership, which
Actus does not model.
