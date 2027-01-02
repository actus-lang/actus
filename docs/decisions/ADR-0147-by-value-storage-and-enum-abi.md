# ADR-0147: Where a By-Value Participant Lives, and One Enum ABI

- Status: Accepted, implementation in 0.8.0
- Date: 2026-12-09
- Scope: storage of by-value aggregates of any size, the rejection of
  by-value types of 64 KiB or more, the standard owner `Boxed[T]`, the native
  representation of declared enums, `Option[T]` and `Result[T, E]`, and the
  result contract of `unsafe extern "C"` verbs
- Supersedes: ADR-0081; the enum storage statements of ADR-0031, ADR-0064,
  ADR-0069, ADR-0076 and ADR-0077

## Context

### Large structs and arrays

`LARGE_AGGREGATE_THRESHOLD` (64 KiB) decides inside code generation that a
struct or an array at or above it lives in a heap block from
`actus_aggregate_allocate` (ADR-0081). The analysis does not know the blocks
exist; code generation plans their release itself (REQ-CLEAN-0031,
REQ-CLEAN-0084, REQ-CG-0026, REQ-CG-0027). Bugs #235 to #250 were all about
these blocks, and bug #256 is still open: a large struct literal that is read
as a temporary through one of its fields leaks its block. Measured on `97553ca2`, LLVM back end, hosted x86-64:

| program | `actus check` | object |
| --- | --- | --- |
| a `meta realtime` verb that builds a 70 000-byte struct | accepted | calls `actus_aggregate_allocate` twice |
| a `meta deterministic` verb that takes such a struct from a call | accepted | allocates |
| a verb without `meta effect("allocation")` that does the same | accepted | allocates |
| freestanding: `return make().a;` where `make` returns a 70 000-byte struct | accepted | builds and imports `actus_aggregate_allocate` |

Effects are read only from callee signatures, so nothing in a body produces
the `allocation` effect, and ADR-0091 forbids inferring one. The freestanding
rejection of ADR-0081 runs only at build time, has no diagnostic code and
walks only named bindings, so an unbound call result escapes it.

### Enums

The ADRs disagree. ADR-0031, ADR-0064 and ADR-0069 describe enum values as
compiler-owned heap objects; ADR-0052 and REQ-CG-0022 describe a frame slot.
The code does this:

1. A declared enum, `Option[T]` and `Result[T, E]` built by Actus code uses
   the layout of REQ-CG-0022 and lives in a frame slot of the verb that builds
   it, or in the caller's return slot, at any size. A 70 KiB enum constructor
   reserves a 70 KiB frame without a stack probe and zero-fills it with
   17 502 unrolled stores. The compiler never calls `actus_enum_allocate`.
2. `Option[abs T]` and `Option[ins T]` are one nullable pointer.
3. An `unsafe extern "C"` verb that is not a module import and returns
   `Result`, `Array`, `Pack`, a struct or `Region` returns a pointer to a block
   that its C side allocated with `actus_enum_allocate`; the caller copies the
   bytes into a frame slot and calls `actus_enum_drop` at once. The region and
   volatile bridges of the standard library use this path, so every checked
   region read makes a hidden `malloc` and `free`, although ADR-0091 declares
   region reads effect-free, and a freestanding target must provide a result
   slab (ADR-0077).

## The model

The participant is a value of a type `L`. Its owner is the binding that holds
it as `erg`; the verbs that take part with it build it, observe it (`abs`),
lend it (`ins`), receive it (`dat`) or end it.

```text
erg x = L { .. };       x = Active + Mutable, in the frame of this verb
look(v: abs x);         x = Active + Frozen during the call
fill(v: ins x);         x = Active + Suspended during the call
eat(v: dat x);          x = Moved; eat's parameter is the owner
end of scope            x released once, if it is still the owner
```

Nothing in this table depends on the size of `L`. A heap block that holds the
value is a second participant: a resource with an owner, a release and a
failure of its own. Today that participant exists without a source line that
names it, a role written for it, or a binding in the analysis, and the code
generator plays its owner. That breaks three promises: no hidden run-time
ownership state (REQ-CLEAN-0024), code generation executes the analysis's
release lists and derives nothing (REQ-CG-0007), and no hidden allocation
(chapter 01 of the Manuscript, ADR-0091). Every action in the table needed its
own code-generation rule for the hidden participant, which is why each of the
sixteen fixed bugs above was a new case.

A runtime bridge's result block is the same: the result of a region read is a
participant handed to the caller, and the caller is its owner. The C block
between the two is an owner that exists for two instructions.

So one storage holds a by-value participant, and data that does not fit a
frame is held through an owner that the reader can see: a participant whose
resource is the block, with its own role, effect and drop contract.

## Decision

### Storage

[REQ-CG-0031] A participant stored by value (a binding, a parameter, a
return value, a field, an array element or an enum payload) lives in the
frame of the verb that owns it, or in the return slot that its caller lends
for the return (ADR-0031). Code generation never moves a by-value participant
to other storage and never allocates for one.

[REQ-TYPE-0031] `actus check` rejects with `E1161`, on every target, every
place that stores a value by value whose layout is 64 KiB or more: the type of
an owner, a parameter, a return value, a field, an array element, an enum
payload, and a type argument stored by value (`Option[L]`, `Result[L, E]`,
`Array[L, n]`, a generic struct's field type after substitution). An `abs`
view of such a value is not stored by value and is not rejected. The size is a
target-independent upper bound in which every pointer-sized part counts
8 bytes, so the same program is rejected on every target. The diagnostic is
placed at the spelling of the type.

2026-12-10, amendment of REQ-TYPE-0031: declaring a struct is not storage. A
declaration says what a value of the struct would hold, and no participant
exists yet, so a struct with a field of 64 KiB or more is accepted; only such
a struct can be boxed. Holding a value of it is storage: the rule applies
where a verb would hold the value in its frame (a binding, a parameter, a
return value, a literal, and a type argument, an element or a payload of a
value held there), and not to the contents of a `Boxed[T]`.

[REQ-DIAG-0025] The message of `E1161` names the type, the size bound in
bytes, and the owners that hold data that large: `Boxed[T]`, `Region[T]` and
`Buffer`.

A frame below the limit that is still too large for a target's stack is the
business of `meta stack_limit` (ADR-0103); this ADR does not change it.

### An explicit owner for large data

[REQ-STD-0018] The standard library provides `Boxed[T]`, an owner of one `T`
in a block of its own. Creating a `Boxed[T]` has the `allocation` effect, so
`meta realtime` rejects it (`E1125`) and an under-declared caller is rejected
(`E1121`) as for any effect. Its drop contract ends the `T` and releases the
block. A `Boxed[T]` takes part in actions like any owner: `erg` holds it,
`dat` hands it over (moving a pointer, never the `T`), `abs` observes the
contents and `ins` lends the contents for the call.

[REQ-STD-0019] A `Boxed[T]` is built in place: its constructors write the
`T` into the block (a zeroed value, or a struct literal given as the
constructor's argument), never into the caller's frame first. The exact
spelling of the constructors is settled in the implementation step and
recorded in this ADR.

Data that does not need a single contiguous owner continues to use
`Region[T]` (whose opening already has the `allocation` effect) or `Buffer`.

### One enum ABI

[REQ-CG-0032] A declared enum, `Option[T]` and `Result[T, E]` is laid out by
REQ-CG-0022 (a `u32` tag at offset 0, behind it the bytes of the largest payload
at the largest alignment that any payload needs, the size rounded up to the
larger of 4 and that alignment) and is
stored like any by-value participant (REQ-CG-0031). `Option[abs T]` and
`Option[ins T]` are one pointer, null for `None`; a view of a `Buffer` is its
header instead (REQ-CG-0045), and a view of an enum without payloads is its tag
(REQ-CG-0069). No enum value is ever held
in a block that no owner names.

[REQ-CG-0033] The tag of `Option.None` is 0 and of `Option.Some` 1; the tag of
`Result.Ok` is 0 and of `Result.Err` 1. An enum that a program declares counts
its variants from 0 in declaration order, whatever their names are, and the
type of a value, never the name of a variant, says which rule holds.

2026-12-10, on REQ-CG-0033: the order of `Option` is deliberate. `None` says
that no participant is there, and a value whose bytes are all zero holds none:
a null `Option[abs T]` is `None`, and so is every `Option` inside a zeroed
value, at any depth and for any payload (REQ-TYPE-0033). Before this note an
`Option` with a tag had the opposite order, so a zeroed one was a `Some` that
nobody made (bug #277). `Result` has no such reading and keeps `Ok` first. No
released version documents the tags, and the fixture of the C contract changed
with them.

[REQ-FFI-0001] The C function behind an `unsafe extern "C"` verb that returns
an aggregate (a declared enum, `Option[T]`, `Result[T, E]`, an array, a pack or
a struct) writes its result into a result slot that the caller provides,
passed as a hidden first argument as for a returned struct (ADR-0031), and
returns nothing else. A handle, such as `Region[T]`, is one pointer and is
returned directly. The runtime symbols `actus_enum_allocate` and
`actus_enum_drop` are removed, and so is the result slab of the freestanding
target support (ADR-0077).

2026-12-10, amendment of REQ-FFI-0001: the first text also sent a returned
`Region` through the slot. A `Region[T]` is a handle, one pointer, like
`Buffer`; returning it directly hands the same participant to the caller
without a second storage, so handles return directly and aggregates through
the caller's slot. No standard-library bridge returns a bare `Region`.

2026-12-10, on REQ-FFI-0001: a C function that returns a view of an aggregate
(`-> abs T`) returns no aggregate: it returns the address of the one that the
view observes (REQ-CG-0043).

2026-12-10, on REQ-CG-0022 and REQ-FFI-0001: a pointer in a value (a handle
or a view) has the size and the alignment of a pointer of the target that
the program is built for. The layouts used the pointer of the machine that the
compiler runs on, so a program for a 32-bit target read the payload of
`Result[Region[T], RegionError]` four bytes after the place where a bridge of
the target writes it.

[REQ-CG-0086] The value of a `String`, a `VolatileAddress[T]`, a
`VolatileWriteAddress[T]` and a `Boxed[T]` is one address. A participant that is
lent with `ins` comes back as the verb leaves it, and a new value of such a type is
another address. So the verb is lent the place that holds the address, the
binding, the field or the element of its owner, and never what the address names. A C
function has no place of its owner to change: a `String` and an address of device
memory reach it as the address itself, and it works on what is there.

2026-12-27, on REQ-CG-0086 (GitHub issue #398): only a box was lent so. A `String`
and an address of device memory were lent as the address, and `text = "b";` in a
verb with `ins text: String` copied the new address over the characters of the old
value. The program stopped with a memory fault, on both back ends; for an address of
device memory the new value was lost.

[REQ-CG-0087] The value of a `Region[T]` is one address too, that of its descriptor,
wherever the region is: in a binding, a field, an element, the payload of an enum or the
result of a verb. A verb that is lent a region with `ins` is lent the place that holds the
address, and a C function gets the address itself.

2026-12-27, on REQ-CG-0087 (GitHub issue #403): the back ends took the place of a field,
an element or a payload for the descriptor, and a verb copied the first bytes of the
descriptor into its result. A region read from such a place gave a failure or the bytes of
something else, and a new region that a verb gave to an instrument was lost.

2026-12-11, on REQ-CG-0032: an `Option[abs T]` is one pointer, the address that
the view is, for every `T` but a `Buffer` (REQ-CG-0045). It had a second form,
with the value itself, for a `T` of two words or more that a C function
returned, and a program that received one as a parameter did not build. A C function that makes its value itself has
no place to point at. The components of a path are such values, so `std::path`
returns `Option[PathComponent]`: the component is a value, and it is its field
`source` that observes the path.

2026-12-24, on REQ-CG-0032: the payloads of one enum take turns in the same
bytes, so the place suits every one of them. The alignment was that of the largest
payload alone: in `enum Msg { Wide(u64), Three(Int, Int, Int), }` the `u64` lay
at offset 4, where a C function that shares the type has it at offset 8, and an
enum with a `Buffer` beside three `Int` did not build.

2026-12-11, on REQ-CG-0032: two values that a verb returns on different paths
are two participants, and only one of them leaves the verb. The Cranelift back end
built every enum value of the returned type in the caller's result slot, so the
second one took the place of the first, which had been made and was returned.

- [REQ-CG-0042, retired by ADR-0148] REQ-CG-0122 replaces it: the result of a verb has
  its place at the caller, and every owner of the verb has another one. The rule said that every value is built in storage of its own and
  is copied into the result slot of the caller where it is returned.

### What this retires

The freestanding rejection of ADR-0081 is replaced by REQ-TYPE-0031, which
rejects the same programs earlier, with a code and on every target. In the
step that removes the heap blocks, REQ-CLEAN-0031, REQ-CLEAN-0084,
REQ-CG-0026 and REQ-CG-0027 are marked retired by this ADR in the ADRs that
define them, together with the tests that cite them. Until then they stay
live and tested.

## Programs that change

Newly rejected with `E1161` (each was accepted by `check`; on freestanding
targets most already failed to build, without a code):

```actus
struct L { a: Int, pad: Array[u8, 70000], }            // accepted: a declaration is not storage
erg x = L { a: 1, pad: Array[u8, 70000](), };          // at the literal, held in the frame
verb make() -> L { .. }                                // at the return type
verb eat(dat l: L) { .. }                              // at the parameter type
erg x = Option[Array[u8, 70000]].None;                 // at the type argument
enum E { Small(Int), Big(Array[u8, 70000]), }          // at the payload
erg storage: Storage[65536] = Storage[65536] { .. };   // a generic struct of 65 536 one-byte cells
```

A `meta realtime` or `meta deterministic` verb that built such a value is
rejected by the same rule.

Bug #256 is closed by this rule rather than by a fix of its own: the program
that leaks, a large struct literal read as a temporary through a field
(`return L { a: 1, pad: Array[u8, 70000](), }.a;`), becomes a compile-time
error, `E1161` at the literal, and no block exists to leak.

Newly accepted: programs that use `Boxed[T]` (see the section of 2026-12-10).

REQ-CG-0032 and REQ-FFI-0001 change no check result; region and volatile
reads stop allocating.

Not decided here: `Buffer[n]` in a `meta realtime` verb is accepted and
allocates through `actus_buffer_allocate`; the buffer literal carries no
effect. That gap is recorded for its own ADR.

## Implementation steps

1. REQ-CG-0032 and REQ-FFI-0001: runtime bridges write into a caller slot;
   remove `actus_enum_allocate`, `actus_enum_drop` and the freestanding result
   slab. No program changes its check result.
2. REQ-STD-0018 and REQ-STD-0019: `Boxed[T]`, its runtime bridge pair and its
   effect.
3. REQ-TYPE-0031 and REQ-DIAG-0025: the size bound in analysis and `E1161`.
   Downstream code that holds such a type by value moves it into `Boxed[T]`
   or `Region[T]` before this step lands.
4. REQ-CG-0031: remove the heap-block code (`heap_blocks.rs`, the block cases
   of the cleanup and release registries, the parameter and call lowering,
   the loop-header exception, the freestanding preflight,
   `actus_aggregate_allocate`/`actus_aggregate_drop`) and retire the rules
   listed above.

Rough size: +1 000 lines of compiler, runtime and standard library, -1 300
lines of heap-block code, about 60 native tests removed or converted and 35
added.

## Consequences

- One storage rule for every by-value participant; the analysis is again the
  only planner of every release (REQ-CG-0007 and REQ-CLEAN-0024 hold).
- `check` rejects what a target could not build, with a code.
- `meta realtime` and the `allocation` effect see every block that Actus code
  creates through `Boxed[T]` or `Region[T]`.
- Programs with large by-value data must use an explicit owner.
- Region and volatile reads stop allocating, and freestanding targets need no
  enum result slab.
- The standard library has no type that reaches the limit.

## Alternatives Considered

- **Keep the heap block and infer the `allocation` effect.** Reports the
  hidden participant but keeps it, keeps the ownership machinery in code
  generation, ties an effect to a target-dependent size and reverses
  ADR-0091.
- **Keep the heap block and document it.** Accepts a class of bug that
  produced sixteen fixes in one week, and a realtime contract that
  allocates.
- **Raise the threshold or make it per target.** Moves the line without
  changing what happens across it, and makes the same source compile
  differently per target.
- **Comparison only.** Rust and C keep every by-value object on the stack and
  let a large one overflow it; Zig does the same and passes allocators
  explicitly. The reason here is the model: a hidden block is a participant
  without a role.

## 2026-12-10: `Boxed[T]` and the verb `box`

Step 2 settles the spelling that REQ-STD-0019 left open and the rules of the
owner. The spelling was approved by the maintainer on 2026-12-10.

### Who takes part

The block that holds a large value is a participant of its own. `Boxed[T]` is
its owner, so the reader sees it: it has a role, a state, an effect and a
release. The contents are not a second owner beside it. They take part in
actions through the role of the box, as the fields of a struct do through
theirs.

```actus
import { open std::boxed, };

struct Fabric { cells: Array[u8, 70000], count: Int, }

meta effect("allocation")
verb make() -> Result[Boxed[Fabric], BoxedError] {
    return box(value: dat Fabric { cells: Array[u8, 70000](), count: 0, });
}
```

| action | the box before | after | the contents |
| --- | --- | --- | --- |
| `erg b = make()?;` | does not exist | active, mutable | active, owned by the box |
| `look(fabric: abs b)`, `fabric: Fabric` | active | active (frozen during the call) | observed |
| `fill(fabric: ins b)`, `fabric: Fabric` | active | active (suspended during the call) | lent |
| `b.count = 4;` | active | active | changed in place |
| `finish(fabric: dat b)`, `fabric: Boxed[Fabric]` | active | moved | handed over with the box |
| `erg t = b.title;` (an owner field) | active | partly moved | the field is moved out |
| the end of the scope | active | ended | ended, then the block is freed |

Building is an action, so its name is a verb: `box`, beside the type `Boxed`,
which names the state the action leaves. One constructor is enough, because
the argument says what the block holds: a struct literal, or an array
constructor for a zeroed array. Its argument has the role `dat`: the value and
the owners inside it are handed over to the block. Only the language can write
a value into a block that no frame held, so `std::boxed` declares `box` as an
intrinsic, `meta intrinsic("box")`, and the language performs it (ADR-0134).

The argument must be written in the call. A value that a binding or a call
already holds has a frame, and moving it into a block would be the copy
through a frame that REQ-STD-0019 forbids.

### Rules

[REQ-STD-0020] The contents of a box take part in an action through the role
of the box. `b.field` and `b[i]` read and assign the contents like those of a
struct or array owner. At a call of a verb or a role method whose parameter
is declared with the type `T`, `abs b` observes the contents and `ins b` lends
them; a parameter of the type `Boxed[T]` takes the box, and an `ins` parameter
of it takes the place that holds the box, so the box the callee leaves there
is the caller's. Freezing and suspension are states of the box. The same
holds wherever an action observes or borrows the contents:

- a `for` loop over a box of an array runs over the index space of the array;
- where a view of `T` is taken, `ref b` observes the contents: an `abs` binding
  (`abs page: Page = ref b`), an `abs` result, and an `abs` field or payload.
  The view freezes the box, which owns what it observes.
  When each arm of the observed `if` or `case` makes a box, the binding holds
  the box, as it holds every fresh owner (ADR-0146, REQ-CLEAN-0082): its scope
  releases the contents and the block once, at every exit (GitHub issue #293). An `abs`
  field or payload has no scope that could hold the box, so it is rejected
  there (REQ-VIEW-0098, `E1160`);
- a bare type parameter takes the box, and is inferred as `Boxed[T]`, never as
  `T`; a parameter of a type that applies type parameters (`abs s: Store[T]`)
  takes the contents, and the parameters are inferred from them;
- an `abs dynamic` parameter takes a box that performs the role or whose
  contents do;
- a box satisfies the bound `T: Role` when its type performs the role, or when
  its contents do and no method of the role takes its receiver as an owner
  (`erg` or `dat`): the contents of a box are never handed over
  (REQ-STD-0021). Any other box is `E1054`.

[REQ-STD-0021] A box has no state in which its contents have another owner or
none, so the forms that would make one are rejected: `copy` of a box
(`E1021`, and `E1146` for `meta copy`); its contents given to a `dat T` or
`erg T` parameter (`E1025`); a view as its type argument, `Boxed[abs T]`
(`E1165`); a type that holds itself through a box (`E1044`), whose release
would have no static depth; and an array constructor whose zeroed elements
would hold a box without a block (`E1166`). An `Option` of a box in a zeroed
element is `None` (REQ-TYPE-0033). In a generic verb the elements may be values
of a type parameter; a call that gives a type that holds a box for a parameter
whose values the verb zeroes, itself or through the verbs it calls, is `E1166`
at that type.

[REQ-STD-0022] When no block can be allocated, `box` returns
`Err(BoxedError.AllocationFailure)` and never traps. Each owner that was
handed over for a part of the value is released once on that path, in the
reverse declaration order of the fields that would have held it. The value
itself was never built, so its own drop contract does not run.

[REQ-STD-0023] An owner field of the contents moves out of a box by the rules
of a partly moved struct owner: until it is assigned again the box cannot be
observed, lent or handed over as a whole, and the end of the box releases the
remaining fields and the block. Contents with a drop contract get the field back
before the box ends (REQ-CLEAN-0107 in ADR-0027).

[REQ-STD-0024] On a freestanding target the block comes from the target
support. A target support without an allocator answers every request with the
error of REQ-STD-0022.

[REQ-STD-0025] The release of a box is its last action and is fixed: it ends the
contents and frees the block (REQ-STD-0018). A drop contract for `Boxed[T]` is
rejected (`E1169`); a contract for `T` runs when the contents end.

[REQ-CG-0046] A release reaches a box inside another owner through the box's
pointer. When a variant of an enum owns the box, the pointer is read and
followed only under the test of that variant, and no other run-time state
decides whether a release runs (REQ-CLEAN-0024).

### What follows

- The argument of `box` that is not a struct literal or an array constructor is
  `E1164`. A pack literal is one scalar, not parts, and is rejected too.
- A literal, or a variant of an enum, that is written for a field is a part of
  the value and is written into the block with it, whatever its size. Only the
  owners it receives are handed over. Without a block it was never built, so
  its drop contract does not run, like that of the value itself.
- The effect is on the signature of `box`, so `E1125` in `meta realtime` and
  `E1121` for an under-declared caller need no inference (ADR-0091).
- The type is found by identity, and the verb by its declaration as an
  intrinsic. A program that declares a type `Boxed` or a verb `box` of its own
  keeps it; the standard owner may take part in the same program, where
  the name is the type that the program declares (REQ-TYPE-0026).
- Linked data (`struct Node { erg next: Option[Boxed[Node]], }`) is a separate
  language feature with its own ADR.

Other languages give such an owner reference types and an implicit
dereference. Here nothing is dereferenced: the action names the participant
and its role, and the parameter's type says whether the action is about the
contents or about the box.
