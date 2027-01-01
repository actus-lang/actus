# ADR-0042: Bounded Contiguous Arrays, Dynamic Indexing, and Native Pack Mutation

- Status: Accepted
- Date: 2026-09-29
- Scope: bounded contiguous storage, dynamic indexing, and native packed-field lowering

## Context

Actus already provides fixed-width primitive values, packed layouts, and
lexically scoped arenas. These facilities are sufficient for statically named
fields and arena placement, but they do not yet form a complete primitive for
bounded indexed storage.

Without an indexed storage contract, programs must encode a fixed set of
bindings instead of traversing a contiguous region through a runtime index.
Without complete native pack reads and writes, packed fields cannot serve as a
general data representation: source code can describe a layout, but native
lowering cannot consistently load, update, and preserve individual fields.

The missing capabilities must be added as orthogonal language and backend
primitives. They must not be introduced as application-specific exceptions,
hidden pointer arithmetic, or compiler-generated copies of an entire storage
region.

## Decision

Actus will define a bounded contiguous indexed type using the form
`Array[T, N]`, or an equivalent canonical spelling approved by the language
grammar. `N` is a compile-time capacity and the storage consists of exactly
`N` elements of `T` in contiguous target-defined layout.

The indexed type will provide checked dynamic indexing:

- a read evaluates `array[index]` without copying the complete array;
- a write evaluates `array[index] = value` in place;
- the index is checked against the declared capacity before memory access;
- an out-of-bounds access produces a defined runtime failure or typed result,
  according to the selected API contract, and never performs an unchecked
  load or store;
- constant indices may be rejected at compile time when they are provably
  outside the range `[0, N)`.

The capacity `N` is a non-negative decimal integer in the source grammar, but
the semantic contract admits only positive capacities. `Array[T, 0]` is
rejected before layout because it has no indexable slot and would otherwise
require a target-specific zero-sized representation. Future zero-sized
storage requires a separate decision rather than inheriting this contract.

[REQ-TYPE-0083] An array has an element or more, and 4294967295 elements or
fewer: every layout counts them in 32 bits. A type or a generic verb whose const
parameter is the capacity of an array, itself or through the types and verbs that
it hands the parameter to, is rejected for 0 and for a larger number with
`E1083`, at the place that gives the argument. The message names the parameter
and the declaration that it belongs to. For a number above the limit, written as
the capacity or given to the parameter, the message names the limit.

Array storage may be owned directly by an `erg` binding, embedded in an arena
allocation, or exposed through a documented borrowed view. The representation
must remain contiguous in all supported storage locations.

## Ownership and slot access

[REQ-OWN-0056] The array itself remains the owner of its elements.

An element read produces a value according to the element type's normal
ownership contract; it does not silently create a longer-lived borrow.

Superseded by ADR-0124: a by-value read of an aggregate element is rejected
(REQ-OWN-0031, REQ-OWN-0032).

[REQ-VIEW-0080] An exclusive slot operation may use an `ins` contract. The slot
loan is tied to the source array and call scope:

- the array owner is suspended for the duration of the loan;
- the callee receives exclusive access to one validated slot;
- no second alias to that slot may be created while the loan is active;
- the slot view cannot escape the call or outlive the source array;
- the operation mutates the original storage and does not copy the entire
  array;
- a live slot loan prevents moving, dropping, or relocating the source array.

[REQ-VIEW-0081] An `abs` indexed view is read-only and non-owning. It preserves
single-origin provenance and cannot be stored in a longer-lived owner.

[REQ-OWN-0057] A `dat` operation on an array transfers the complete array
ownership and invalidates the caller's binding.

[REQ-OWN-0058] `erg` remains the only role that can directly mutate an owned
array outside an exclusive `ins` call.

## Layout and placement contract

The layout of `Array[T, N]` is deterministic:

- elements occupy `N * sizeof(T)` bytes, subject to checked overflow;
- element alignment is the target alignment of `T`;
- element `i` has byte offset `i * sizeof(T)`;
- padding, if required by the target ABI, is specified by the array layout
  contract and cannot be inferred differently by frontends or backends;
- zero-length arrays, if admitted by the language, have an explicit layout and
  indexing rule rather than relying on a null or dangling pointer convention.

For the accepted contract, zero-length arrays are not admitted. Accepted
arrays have no inter-element padding, use the alignment of `T`, and publish a
layout only after checking multiplication overflow in `N * sizeof(T)`. Any
ABI tail padding belongs to the containing aggregate and does not change
element offsets. Stack, struct, and arena placement use the same layout
record.

Arena placement preserves the same element order, alignment, capacity, and
provenance rules.

[REQ-VIEW-0082] Arena reset or destruction is rejected while an `abs` view or
`ins` slot loan remains live.

## Bounds-check contract

Bounds validation is part of the language operation, not an optional library
helper. The compiler may eliminate a check only when it proves the same
capacity invariant for the access. Such elimination must preserve observable
failure behavior for all inputs that are not proven safe.

The failure contract must be stable across debug, release, native, and
freestanding targets. It must not become an unchecked access because a target
does not provide a hosted panic or exception runtime. A target may select its
own failure mechanism only through an explicit target contract.

The first native contract is a deterministic non-returning bounds trap. A
dynamic out-of-bounds access lowers to Cranelift's `HEAP_OUT_OF_BOUNDS` trap;
hosted targets surface it as the normal non-zero process failure, while
freestanding targets retain the trap without requiring a host runtime.
Constant violations remain semantic errors and never reach code generation.

## Existing pack implementation baseline

The compiler already validates pack storage width, field width and role,
bit-range coverage, overlaps, reserved regions, and duplicate names during
semantic analysis. The Cranelift layout registry records backing storage,
endianness, field offsets, widths, and native field types. This is an
inventory baseline only: complete native field reads, clear-and-insert writes,
signed extraction, and array/slot composition remain Gate 4 responsibilities.

## Native pack lowering

ADR-0026 is extended so every validated packed field has a complete native
read and write path.

For a field with bit offset `o`, width `w`, and backing integer width `b`:

- reads lower to a shift and mask operation using the pack's declared
  endianness and the target integer representation;
- writes lower to clear-mask and insert operations that preserve all unrelated
  backing bits;
- signed fields apply sign extension only after extraction and only when the
  declared field type is signed;
- a write takes a number of the type of the field (REQ-TYPE-0076), so nothing is
  truncated; a conversion with `as` checks the range before it;
- overlapping fields and fields outside the backing capacity remain rejected
  during layout validation;
- no user-facing Actus code is required to reproduce these bit operations by
  hand;
- the backend must lower field access to native IR rather than route it through
  a hidden heap object or a general-purpose runtime allocation.

Pack field access must work for local values, array elements, arena slots, and
`ins` slot loans. A failed lowering lookup is a compiler error; it must never
produce a default scalar, zero value, or silently unavailable field.

## Pipeline and ABI boundaries

The feature follows the existing one-directional pipeline:

```text
lexer -> parser -> ast -> semantic -> codegen
```

The parser records indexing and packed-field syntax only. Semantic analysis
validates element types, index types, bounds that are statically knowable,
ownership roles, slot provenance, and field ranges. Codegen lowers validated
operations to target IR and must not repair semantic failures.

Indexed access is an internal Actus operation unless an explicit C ABI view is
declared. C ABI bridges must receive a documented pointer, element size,
capacity, and lifetime contract. They must not receive an unchecked index or
an implicit pointer to an array that may be relocated.

## Invariants

1. `Array[T, N]` storage is contiguous, bounded, and deterministically laid
   out.
2. Every dynamic index is validated before memory access.
3. A slot `ins` loan is exclusive, non-escaping, and does not copy the array.
4. Array relocation, move, drop, and arena reset respect live view and loan
   records.
5. Packed reads and writes preserve unrelated backing bits.
6. Packed field values cannot overflow their declared widths silently.
7. No indexed or packed operation inserts a hidden heap allocation.
8. No backend fallback may conceal an unresolved array layout or pack field.
9. Zero floating-point operations are required for these primitives unless a
   user program explicitly selects a floating-point element or field type.
10. All target-specific failure behavior is explicit and deterministic.

## Implementation order

1. Add AST and parser representation for the canonical bounded array type and
   indexed expressions.
2. Define semantic element, index, capacity, ownership, and slot-loan rules.
3. Add accepted and rejected fixtures for constant and dynamic bounds.
4. Extend layout computation for stack, struct, and arena-resident arrays.
5. Implement complete native pack read/write lowering with range checks.
6. Implement dynamic array load/store lowering with target failure paths.
7. Add `ins` slot access without whole-array copies and verify provenance.
8. Add native execution tests for arrays, arena slots, packed fields, and
   failure behavior.
9. Verify deterministic artifacts and cross-target behavior before updating
   the roadmap.

## Acceptance criteria

- Valid fixed-capacity arrays compile with deterministic layout metadata.
- Valid dynamic reads and writes execute against the selected slot.
- Constant and runtime out-of-bounds indices are rejected through stable
  diagnostics or the documented runtime failure contract.
- `ins` slot mutation updates the source array without copying the complete
  backing storage.
- Pack fields can be read and written in locals, arrays, arenas, and slot
  loans while preserving unrelated bits.
- Signedness, width, endianness, and overflow behavior have positive and
  negative tests.
- Native and freestanding targets use explicit, deterministic bounds-failure
  behavior.
- Source limits, architecture checks, documentation checks, and the full
  quality matrix pass without undocumented exceptions.

## Consequences

This decision adds a general systems primitive that can support parsers,
device tables, schedulers, bounded queues, arenas, and other deterministic
data structures without introducing a general-purpose heap abstraction.

The compiler and runtime must carry more explicit layout and provenance
metadata. Bounds checks and slot loans add semantic and code-generation work,
but they prevent unchecked pointer arithmetic and make in-place mutation
reviewable. Existing packed declarations remain valid; declarations that lack
complete native lowering must remain rejected until their lowering contract is
implemented.

## Implementation Evidence

The first native execution milestone is implemented and verified in the
compiler and integration test suite:

- bounded arrays use contiguous stack or arena storage with dynamic bounds
  checks and deterministic out-of-bounds traps;
- indexed reads and writes lower to direct element addresses, without copying
  the complete array;
- packed fields lower to native extraction and insertion operations while
  preserving unrelated backing bits;
- an `ins` indexed argument passes the caller-owned slot address directly;
- a scalar `ins` argument is materialized in a caller-owned stack slot before
  the call, preserving the existing typed ABI for buffer and wide-integer
  values;
- repeated native builds and executions are covered by deterministic artifact
  and exit-code tests.

## Approved Implementation Boundary

The current native lowering accepts scalar `ins` identifiers and indexed slots
as addressable call arguments. A scalar identifier is materialized into a
stable call-scope slot; indexed slots use their existing array address. The
semantic layer remains authoritative for ownership and lifetime validation.
The code generator rejects unsupported non-addressable `ins` expressions with
an explicit error instead of silently copying them. Full SSA-to-storage
write-back for scalar locals after arbitrary nested calls remains a separate
ABI/storage milestone; indexed slots already mutate their source storage
directly and therefore provide the required caller-visible behavior.

## Checked Primitive Casts and Index Type Orthogonality

Primitive conversion is explicit and checked. The source spelling is
`expression as Type`; conversions are represented in the AST and validated by
semantic analysis before code generation. Implicit conversion between integer,
buffer, pointer-like, and unrelated primitive types is forbidden.

Array and buffer indexing accepts the signed language integer `Int` and the
unsigned index types `u8`, `u32`, and `Usize`. The index is converted to the
target machine index width only after its type has been validated, and the
ordinary capacity or buffer-length check remains mandatory.

Constant casts are range-checked during semantic analysis. Non-constant integer
casts emit a native runtime range check and trap deterministically on overflow
or underflow. A cast never changes ownership, creates an allocation, or hides
an ABI boundary.

[REQ-CG-0067] A cast gives a number of the target type at the width of that
type, whatever the width, or stops the program: for a number below the smallest
one of the target as for a number above the largest (`-200i16 as i8`). Both back
ends take these bounds from one function.

[REQ-CG-0068] An index is compared with the capacity in a type that holds both
numbers, not in the type of the index: an array of 300 elements takes every `u8`
index. A negative index is out of bounds.

[REQ-CG-0074] Every integer type of 1 to 128 bits is built by both back ends: a
number of it is written as a literal, computed with, compared, cast with its
range check, counted by a loop, stored in an array, a structure or an enum,
handed to a verb, and used as an index. A number is a value and not a participant
(ADR-0126), so no role depends on its width, and a width that the check accepts
and a back end refuses would be a hole between the two. The remainder of the
smallest number divided by -1 is 0. `print` takes no number of more than 64 bits
(`E1139`).

## Non-goals

- This ADR does not define an unbounded dynamic array or general allocator.
- This ADR does not introduce garbage collection or reference counting.
- This ADR does not change Actus ownership roles or relax non-escaping views.
- This ADR does not define a domain-specific execution engine or application
  model.
- This ADR does not permit user code to bypass bounds checks through ordinary
  indexing syntax.

### 2026-12-10: the value of an element that was never written (bug #277)

`Array[T, N]()` hands its owner `N` elements that no verb has written yet. Every
byte of the array is zero, so what such an element holds is decided by what
zero means in its type. For `Option[T]` the answer was an accident: the tag of
`Some` was 0, so `Array[Option[Int], 2]()` held two values `Some(0)` that no
verb had handed over, and `Array[Option[Buffer], 2]()` held two owners of
nothing. An element that nobody wrote has no participant in it, and `None`
is the value that says so.

[REQ-TYPE-0033] The elements of a new `Array[T, N]()` are zeroed values, at every
depth: a scalar is 0 (`false` for a `Bool`), a struct and an array are zeroed
part by part, an enum of the program is its first variant with a zeroed
payload, and an `Option` is `None`, whatever its payload type is.

[REQ-TYPE-0050] The bytes of a new `Buffer[n]` are zero, for the same reason: no
verb has handed them over, and what the owner holds does not depend on the
storage that it got, which an owner that ended may have left.

No code makes the elements `None`: the tag of `None` is 0 (REQ-CG-0033), so the
zeroed bytes are `None`. The size of the code therefore does not depend on
`N`, and no place that zeroes a value can forget an `Option` inside it.

### 2026-12-24: what a pack field takes, and its width (GitHub issue #269)

A pack is one participant, and a field of it is a number that the pack keeps in
a run of its bits. A write hands the pack a value for those bits. A `Bool`, a
`String` or a `Buffer` is not a number, so no bits stand for it, and an owner
that is written there would have nobody to release it. Such a program passed the
check and then stopped the compiler or crashed when it ran.

[REQ-TYPE-0076] A value that is written into an integer field of a pack, into its
`storage` or into a field of a struct is judged in one way, by what the value is
and not by the kind of the place. A place declares a type and takes a value of that
type (REQ-TYPE-0002). An unsuffixed literal has no type of its own, so it takes the
type of the place and is checked against its range (ADR-0119, `E1068`), also as the
value of an arm of an `if` or a `case` (REQ-TYPE-0056): `if on { u } else { 2 }`
beside a `u: u8` is a `u8`. A binding, a constant, a computed value and a literal
with a suffix have a type, and one of another type is `E1033` at the place that
receives it, a number of another integer type included; arms of two types are
`E1025`. The program converts such a number with `as`, which stops it when the type
does not hold the number. An array field and an array `storage` take an array of
their own type. A value of a type parameter is not known to be a number of the
field, so a generic verb does not write one there.

A default that the declaration writes for a field is judged as a value that the
field receives: a literal out of range is `E1068`, a name that nothing declares is
`E1003`, and a number of another integer type is `E1033`, each at the default. The
default takes no part in an action. It states the value that the bits are meant to
hold, and the `storage` that a literal hands over decides every bit, so a program
that gives another number there reads that number. A default that calls a verb is
only told from what is no number (GitHub issue #342).

Before, a pack took a number of every integer type and checked its range when it
was written, which narrowed a value without a word in the source:
`register.payload = input;` with an `Int` is `register.payload = input as u8;` now.
Newly accepted is a conditional with a literal beside a value of the type of the
field, which was `E1025`.

[REQ-CG-0070] A field is read as a number of its declared type and written as
one, whatever its width. A number that the type does not hold stops the program
before a bit of the pack changes (`9` into a `u3`), and arithmetic on the field
overflows, wraps and saturates at that width (ADR-0115): with `5` in a `u3`,
`field += 4` stops the program and `field +|= 4` leaves 7. Before, the width
was the next one of 8, 16, 32 and 64 bits.

### 2026-12-24: the elements of an array field (GitHub issue #344)

An array field is one part of the pack, and each element of it is a number that
the pack keeps in a run of its bits, as a field with a number is. The verb names
the pack as the participant; the elements beside the one that an index names take
no part in the action, so they come out of it as they went in. Before, an element
was built only when its width was one of a machine number, and in `layout big` the
elements of a field that did not fill the storage lay over the bits of its
neighbours.

[REQ-CG-0075] The bits of a pack are the bits of its storage as one number, bit 0
the lowest: `layout little` has the lowest eight bits in the first byte and
`layout big` in the last one. A field at `at o` with `w` bits is the run that
begins at bit `o`. Element `i` of an array field with `N` elements begins at
`o + i * w` in `layout little` and at `o + (N - 1 - i) * w` in `layout big`, so the
elements follow one another from the first byte on in both, as an array does. A
read, a write and a compound assignment of a field or of an element, for every
width of 1 to 128 bits, by a constant and by a computed index, reaches these bits
and changes no other bit of the storage.

[REQ-CG-0076] An array field as a whole is an array of its declared type for the
action that takes it. An assignment writes each element into its bits, `copy`
gives an array of its own, and a verb that takes the field as `abs` or `ins` gets
the elements as an array and, for `ins`, gives them back into the bits when the
call ends. Where the elements already lie in the storage as they do in an array,
the verb gets that place itself. The program never gets the address of a copy for
longer than the call.

[REQ-VIEW-0120] The elements of an array field lie as those of an array when each
has 8, 16, 32, 64 or 128 bits and begins at a whole byte, when its bytes are in
the order of a number (`layout little`, or elements of 8 bits), and when the
address of each is aligned for its type wherever the pack lies: the storage is a
number that is at least as wide, and the first element begins at a multiple of its
own width. In a storage of bytes, which can lie at any address, this is so for
elements of 8 bits only. The elements of every other array field are bits
of the storage. A view observes a participant where it is, and such a field is
nowhere as an array: only a call can observe it, for as long as it runs. Nothing
keeps a view of it (`E1174`): no `abs` binding, no `abs` field or payload, no `-> abs`
result and no `case` of the field, and it is no `abs` or `ins` participant of a call
whose result is a view or can hold one. An `if` or a `case` that yields the field
in an arm is judged as the field. The pack itself is a participant with a place, so
a view of the pack is kept as any other.

A part of a `repr(packed)` struct is judged by the same rule. The parts of such a
struct follow one another without a gap, so a part at any depth in it can lie at an
address that is not aligned for its type. Who holds a view reads the value as one of
its type, and a machine can stop the program there: a Cortex-M4 does, for a pair of
numbers. Nothing keeps a view of such a part (`E1174`), and a call that observes or
borrows it gets the value at an aligned place for as long as it runs (REQ-CG-0119).
The struct as a whole, a part whose own parts are all single bytes, and a part that
is one word, which is a value, are viewed as any other.
