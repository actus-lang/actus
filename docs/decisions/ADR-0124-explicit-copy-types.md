# ADR-0124: Explicit Copy Types

## Status

Accepted.

## Context

ADR-0059 forbids the compiler from inventing a copy: a value is duplicated
only by an explicit operation, and only when its type is declared safe to
duplicate. Its first gate added `copy(value: abs x)` for `Int`, `Bool` and
fixed-width integers, and `erg b = a` on an `Int` moved `a` (superseded by
[ADR-0126](ADR-0126-scalars-are-values.md): a scalar is copied by a binding).

The rule was not applied to structs. A struct that holds no resource was
duplicated silently by an assignment, a plain field initializer, an `erg`
argument and an enum payload, while the same operations on a resource moved it
(bugs #79, #89, #90, #96). Tests relied on it: one passed a plain struct to
an `erg` parameter and then read it, another stored a record into an array
element and kept using it.

A `pack` (ADR-0026) was left out of that change and kept the old behaviour: an
assignment, a field initializer, an element assignment, an `erg` argument and an
enum payload duplicated it silently while the same operations moved a struct
(bug #102). The standard library's wire header is a pack and relied on it.

A hidden copy is a defect class of its own: code changes the copy while the
reader believes it changes the original, or the reverse. Standards for
safety-critical software, such as DO-178C for airborne software and MISRA C,
ask for code whose data flow can be traced from the source alone. Actus aims
to meet that standard: nothing that duplicates a value may be invisible.

## Decision

### No implicit copy of a struct, an enum or a pack

[REQ-COPY-0008] No struct, enum or pack value is ever duplicated implicitly.

[REQ-OWN-0029] A binding, an assignment, a struct field initializer, an enum
payload, an `erg` or `dat` argument and a return move their source, whether
the type holds a resource or only plain data.

[REQ-OWN-0030] Reading a value does not move it: an operand, a comparison, a
field read (`header.payload_len`), an `abs` argument and a `case` on an `abs`
subject leave the source usable.

### Reading through a view is not a copy

A field read by value does not copy either, and through a view it cannot move.
Reading a struct, an enum, a pack, an array or a resource from a field or an
element whose path starts at an `abs` view or an `ins` loan (`return
parser.header;` with `abs parser`, `erg x = parser.header;`, an argument, a
struct field initializer, an enum payload, an assignment) would neither give up
ownership, since a view owns nothing, nor write a copy, so two names would share
one value silently.

[REQ-VIEW-0037] The compiler rejects such a read with `E1010` for an `abs`
view and `E1082` for an `ins` loan (bug #108; the same rule replaces the use of
a moved view, `E1005`, that moving a field out of an `abs` binding used to
report, bug #113).

[REQ-DIAG-0003] The message names the path. When the type is a copy type the
fix is the written copy, `copy(value: abs parser.header)`; otherwise the value
cannot leave the view, which can only be borrowed with `abs` while the owner
keeps it.

[REQ-VIEW-0038] Scalars read through a view are unchanged, and so is taking a
view of the field (`abs h = ref parser.header`, an `abs` argument, `-> abs`).

### Reading an array element is not a copy

An array element is owned by its array, and the language does not track moves
of single elements: the array releases every element at its own cleanup
(ADR-0125). Reading an element of a struct, enum, pack or array type BY VALUE
(`erg p = points[i];`) is therefore a move out of an indexed element, which
cannot be honoured, and nothing writes a copy, so it is not a copy either. This replaces the
element-read sentence of ADR-0042.

[REQ-OWN-0031] The compiler rejects such a read with `E1010` for every such
type, whether it holds a resource or only plain data (bug #123; bug #126 first
closed it for the types that hold a resource, which a move would release
twice).

[REQ-OWN-0032] The rule applies at a constant or a run-time index, through a
field of an element (`lines[i].start`), and in every position that stores or
hands over a value: a binding, an assignment, an element assignment, a struct
field initializer, an enum payload, an `erg` or `dat` argument, a return and
the value of an `if` branch or a `case` arm.

[REQ-DIAG-0004] The message names the path. When the element type is a copy
type the fix is the written copy, `copy(value: abs points[i])`; otherwise the
element can be borrowed with `abs`, or replaced in place by an assignment,
which releases the value it held.

[REQ-VIEW-0039] A scalar element (`counts[i]`, `points[i].x`) is a value and is
unchanged, and so is a read by view (an `abs` argument, `ref points[i]`).

### Declared copy types

[REQ-COPY-0009] A struct, an enum or a pack can declare that it may be
duplicated:

```actus
meta copy
struct Header {
    kind: u8,
    payload_len: u16,
}
```

[REQ-COPY-0010] `meta copy` is accepted only when every field and every
payload is itself a copy type: `Int`, `Usize`, `Bool`, fixed-width integers,
floats, `String` (REQ-COPY-0035 in ADR-0156), another `meta copy` type, or an `Array`
of copy types.

[REQ-COPY-0011] A type that holds a `Buffer`, an `Arena`, a type with a drop
contract, an `abs` or `ins` view, or a non-copy struct, enum or pack cannot be
`meta copy`; the declaration is rejected with a new code, `E1146`, that names
the field which prevents it.

[REQ-COPY-0033] `meta copy` is written once for a generic declaration and holds
for every choice of its type arguments, so a drop contract for any one of them
prevents it: `meta copy struct Row[T] { count: Int, }` beside
`perform Drop for Row[Int]` is `E1146`. The contract says how the one owner of a
`Row[Int]` ends. A copy would be a second owner of what the first one releases, and
the contract would run for both. (Added 2026-12-27, GitHub issue #389: only a
contract for the declaration without type arguments was looked for.)

### The copy is written

[REQ-COPY-0012] A copy type is still moved by every operation listed above. It
is duplicated only by the existing intrinsic, which now accepts every copy
type:

```actus
record.header = copy(value: abs header);
print(header.payload_len);
```

`copy` on a type that is not a copy type keeps its existing rejection.
`meta copy` does not make any copy implicit; it only allows the written one.

### Packs

A `pack` follows the same two rules as a struct, whatever its storage (a
fixed-width integer or `Array[u8, N]`):

- [REQ-OWN-0033] A pack value moves in every place a struct moves: a binding,
  an assignment, a field initializer, an enum payload (`Option` and `Result`),
  an `erg` or `dat` argument, an element assignment and a return. Reads leave
  the source usable: a field read (`header.payload_len`), an operand, an `abs`
  argument.
- [REQ-COPY-0013] A pack can declare `meta copy`, written before the
  declaration, and is then duplicated only by `copy(value: abs x)`:

```actus
meta copy
pack Control {
    erg storage: u32;
    layout little;
    fields {
        erg enabled: u1 at 0;
        abs _reserved: u31 at 1 = 0;
    }
}
```

[REQ-COPY-0014] `meta copy` is the only attribute a pack accepts.

The fields of a pack are fixed-width integers and bounded arrays of them
(ADR-0026), and its storage is a fixed-width integer or `Array[u8, N]`, so
every pack satisfies the field rule of the previous section and the
declaration is always valid, apart from a drop contract, which `E1146` rejects
as for any other type.

[REQ-COPY-0015] A pack that is not declared `meta copy` keeps the rejection of
`copy` (`E1021`).

[REQ-COPY-0016] The copy has storage of its own on every back end, for a pack
backed by an integer as for a pack backed by a byte array: changing the copy
does not change the original.

### Scalars

This decision does not change scalars. They are copy types without a
declaration, `copy(value: abs x)` duplicates them, and a scalar passed to a
parameter is a value, as in Ada, the language of most airborne software. Where
a scalar binding moves and where it is read was left to a separate decision,
[ADR-0126](ADR-0126-scalars-are-values.md): a scalar has no ownership state,
every read of it is a copy, and `copy(value: abs x)` is optional for it.

## Consequences

- Every duplication of a struct, an enum or a pack is visible in the source as
  `copy(...)`, and every such type that can be duplicated says so at its
  declaration.
- Code that relied on a silent copy no longer compiles and reports the use
  after move (`E1005`) at the later use. The test fixtures and the downstream
  application that did so change to write the copy. The standard library's wire header, a pack,
  is declared `meta copy` and its four implicit copies (the two returns of
  `wire_header_decode` and `wire_decode_frame_with_header`, the header that the
  parser stores and the header that `wire_parser_header` returns) are written
  as `copy(value: abs header)`; the examples, the benchmarks and the test
  fixtures did not rely on it.
  No existing behaviour that was correct changes.
- An element read by value is rejected for every aggregate type (bug #123).
  Two compiler tests that copied a plain struct out of an array element
  (`Point`, and the large `Fabric` with its `Cell`) declare those types
  `meta copy` and write `copy(value: abs ...)`; the standard library, the
  examples and the downstream application did not rely on it.
- `E1146` is added to the diagnostic catalog.
- ADR-0059 item 1 ("an explicit copy or clone operation for values whose type
  is declared safe to duplicate") is completed for structs, enums and packs.

### 2026-12-05: the qualified spelling was a hole (bug #189)

The move rule of REQ-COPY-0008 and REQ-OWN-0029 was decided from the name of
a type as it is written. `type_moves_on_store` and `is_move_only_aggregate`
looked the written name up in the maps of structs, enums and packs, so a type
written with a qualifier (`io::IoError`, `stats::RunMetrics`) was not found and
was stored without moving: a payload taken from an `abs` view into a new value
was accepted, while the same value written `IoError` (opened) was `E1019`
(`E1011` when its source was frozen). Both spellings name one declaration and
the rule holds for every spelling: they now decide by the declaration they
name. A copy is written, `copy(value: abs error)`, and needs the type to be
`meta copy` (REQ-COPY-0009, REQ-COPY-0012). `IoError` of the standard library
is declared `meta copy` because its callers hold it through `abs` views. The
standard library did not rely on the hole. A downstream application relied on it at two sites,
which now write the copy. No program that the rule accepted rightly changes.

### 2026-12-10: a view on the way to the field

REQ-VIEW-0037 looked only at the binding that a path starts from. A path also
reads through a view when it starts from the `abs` result of a call
(`page(of: abs book).title`), and when a field on the way observes its value
(`holder.seen.title`, with `abs seen` in the holder). The participant that the
read would take the value from is the owner that is observed, and it takes no
part in the action: its state cannot change. Such a read was accepted, the
owner kept the value that the reader had taken, and both released it.

- [REQ-VIEW-0100] The rule of REQ-VIEW-0037 holds wherever a path reads through
  a view: the binding it starts from, the `abs` result of a call it starts
  from, or an `abs` or `ins` field on the way.

Newly rejected are the programs that released a value twice.

### 2027-01-01: every type that is no value moves

What moves was decided from a list of types: structs, enums, packs, arrays,
type parameters and resources. `VolatileAddress[T]`, `VolatileWriteAddress[T]`
and `Map` stood in no list. A binding of such a type moved, but a field or an
element of it did not: `erg first = port.address; erg second = port.address;`
gave one exclusive write address of a device register to two owners, and a
verb that only observed `port` could take the address out of it. The contract
of ADR-0101 (one owner of a write address, no second view during a write) did
not hold for such programs.

- [REQ-OWN-0141] A participant of every type that is no value (ADR-0126,
  ADR-0156) moves when it is stored, passed to an `erg` or `dat` parameter or
  returned, wherever it is read from: a binding, a field or an element. So
  REQ-VIEW-0037, REQ-OWN-0031 and the use of a moved place (`E1005`) hold for
  the address of a volatile register as for a `Buffer`.

There is no list any more: a type is a value or its participants move. Newly
rejected are the programs that gave such an address, or a `Map`, two owners or
took it from a view, a loan or an array. The standard library has none.

## Alternatives considered

### Copy every plain struct implicitly

Rejected. It is how C and Go treat structs and it is the defect class this
decision removes: a reader cannot tell from an assignment whether the source
is still the same value.

### Implicit copy for types declared `meta copy`

Rejected. It is how Rust's `Copy` works: the declaration is explicit, but
each copy is not. Actus keeps each copy visible, so a reviewer sees every
place where two values that were one diverge.
