# ADR-0074: Source-Level Runtime Region Type and Native ABI

## Status

Accepted.

## Context

ADR-0073 defines a runtime-backed logical region as a separate representation
from `Array[T, N]`. Gate 37.6 requires a native ABI and executable coverage,
but the language currently has no source-level type that can name this
resource. Treating a region as an array would silently change contiguous
storage, cleanup, indexing, and call-boundary semantics. Treating it as an
untyped buffer would discard the element layout identity required for checked
offset calculation.

The compiler therefore needs a source contract before native lowering can be
implemented. The contract must keep the public Actus model target-neutral,
preserve ownership roles, and avoid exposing a pointer or an implicit page
fault.

## Decision

### Public type

Introduce `Region[T]` as a first-class runtime-backed resource type with one
type argument. `T` identifies the element layout and semantic type. The type
does not contain the resident elements inline and is not an alternate spelling
for `Array[T, N]`.

`Region[T]` has no implicit indexing, iteration, conversion to `Array[T, N]`,
filesystem access, page fault, or allocation. All access uses explicit region
operations that return typed success or failure results.

`T` must be a fully resolved sized type with a checked, fixed native layout.
The semantic analyzer rejects incomplete, unsized, dynamically sized, or
opaque element types before generic registration or native lowering. A region
may contain a fixed-size struct or array only when every nested field and
element is itself sized. Dynamic `String`, `Buffer`, `Map`, and another
runtime-backed region are not valid direct element types in the first profile.

### Native representation

The first native representation is a compact value equivalent to the reviewed
`RegionDescriptor`:

- fixed-width `u64` capability handle;
- fixed-width element stride and logical length;
- fixed-width resident window start and count;
- fixed-width publication generation;
- fixed-width dirty and address-profile fields;
- no operating-system pointer or process address.

The compiler lowers the descriptor as one bounded ABI value. It must not
specialize a function or symbol per logical element and must not materialize
resident storage from logical capacity. `Region[T]` and `Array[T, N]` have
different semantic identities, layout identities, and call-boundary contracts.

### Ownership

- [REQ-OWN-0069] `erg Region[T]` is the mutable owner and cleanup authority.
- [REQ-VIEW-0085] `abs Region[T]` is a read-only region operation view and cannot mutate,
  publish, evict, or reuse the region.
- [REQ-VIEW-0086] `ins Region[T]` is the exclusive call-scoped mutable loan used by explicit
  mutation or publication operations.
- [REQ-OWN-0070] `dat Region[T]` transfers terminal ownership through an operation that
  documents whether the capability is closed or transferred.
- [REQ-OWN-0137] A `Buffer`, an `Arena[N]`, a `Region[T]` and a `Boxed[T]` are the owners
  of the language. A value of one of these types, and every value that holds one, has
  one participant who answers for it. An assignment `a = b;` hands `b` over: `a` holds
  what `b` held, `b` is moved, and what `a` held before is released once. A view hands
  nothing over.

  2026-12-27, on REQ-OWN-0137 (GitHub issue #403): the lists that the move of an
  assignment was judged by did not name `Region`. After `a = b;` both bindings owned one
  region: `b` could be used and dropped, `a = v;` from a view was accepted, and the region
  ended with the first of the two. One question answers for all four types now.

[REQ-VIEW-0087] An `abs` or `ins` view cannot escape its call scope. The
compiler must reject aliasing, use after move, publication while a view is live,
and an owned region stored inside a borrowed view.

The runtime still validates handle and
generation because type checking alone cannot validate stale external state.

[REQ-CLEAN-0073] An owned `erg Region[T]` registers a cleanup action at
initialization. The normal LIFO teardown path lowers that action to the private
runtime close/drop bridge, which releases the capability slot exactly once.
Moves remove the source cleanup action; failed initialization does not register
one; and explicit close transfers or consumes the cleanup responsibility
according to the operation contract. A region must never leave a live capability
slot behind merely because its lexical scope ended.

### Initial operation surface

The first language integration exposes only explicit operations:

1. create or open a region from a checked descriptor or backend capability;
2. borrow a bounded resident window;
3. read or write one element through a checked logical index;
4. publish or cancel the current dirty window;
5. close or transfer the owned resource.

The operation surface must use typed `Result` failures for invalid handles,
stale generations, unavailable windows, bounds errors, arithmetic overflow,
buffer-size mismatch, and publication failure. No valid input may reach a
compiler-generated trap.

### Source contract prerequisite

The compiler must not invent source syntax for these operations. Before the
operation surface is lowered, the standard library contract must approve the
canonical public facade, operation names, generic view type, typed error enum,
and ownership transitions for create/open, borrow, read, write, publish,
cancel, close, and transfer. The contract must state which values are `erg`,
`abs`, `ins`, or `dat`, and must define whether a borrowed window is a value
or a scoped view. Until that contract exists, compiler support is intentionally
limited to type recognition, descriptor ABI layout, and owner cleanup. A
private runtime bridge or an undocumented intrinsic would create an unstable
language surface and is therefore not an acceptable substitute.

### Accepted first facade contract

The first public facade is `std::region`. It exposes `Region[T]` and the
following bounded operations:

- `region_open[T](dat backing: Buffer, logical_length: u64,
  window_start: u64, window_count: u64) -> Result[Region[T], RegionError]`;
- `region_read[T](abs region: Region[T], index: u64,
  ins destination: Buffer) -> Result[Int, RegionError]`;
- `region_write[T](ins region: Region[T], index: u64,
  abs source: Buffer) -> Result[Int, RegionError]`;
- `region_publish[T](ins region: Region[T]) -> Result[u64, RegionError]`;
- `region_cancel[T](ins region: Region[T]) -> Result[Int, RegionError]`;
- `region_close[T](ins region: Region[T]) -> Result[Int, RegionError]`.

`region_open` consumes the caller's backing `Buffer`; the runtime capability
owns it after a successful result. Read and write require an exact element
byte width and return a typed `BufferSize` failure when the caller's buffer is
wrong. `region_close` is an exclusive operation that marks the owner closed;
lexical cleanup then observes the closed state and cannot release the same
capability twice. No operation performs filesystem access, allocation, or
window replacement on the inference path. The initial `RegionError` domain
contains invalid descriptor, invalid handle, stale generation, out-of-window,
offset overflow, buffer-size, capability exhaustion, generation exhaustion,
and backend failure variants.

### Lowering boundary

The compiler implementation proceeds in this order:

1. register `Region` as a distinct generic semantic type with arity one;
2. define its structural identity and role compatibility rules;
3. add target layout and ABI mapping for the bounded descriptor value;
4. add private runtime bridges for explicit operations;
5. expose only facade-approved public verbs;
6. add native executable tests for read, write, bounds failure, publication,
   cleanup, symbol boundedness, and inline-array ABI separation.

The facade may obtain an element stride only through the compiler-provided
`size_of[T]()` intrinsic. This intrinsic is compile-time only, returns a `u64`,
accepts only fully sized primitive, array, pack, or struct types, and emits no
runtime call or user-controlled stride field. Dynamic storage types such as
`Buffer`, `String`, `Map`, and nested `Region` are rejected during semantic
analysis.

[REQ-TYPE-0048] `size_of[T]()`, `align_of[T]()` and `Region[T]` take a type
whose size is fixed where the program is compiled: a scalar, a pack, an array
or a struct of such types, `Int` included. A generic verb that takes one of its type
parameters for `T`, itself or through a verb it calls, gets such a type from
every call (`E1088`). A struct counts by the types of its fields, also of one
that is a view. A field `Region[T]` of a generic struct asks nothing of the
types that the struct is given: the verb that uses the field does.

[REQ-TYPE-0052] A written type is checked as a type, whole, before the size of
any element in it is asked: every name in it names a declaration, has the
number of type arguments that declaration takes, and has arguments that are
allowed there. A fault in how any part of the type is written is reported with
its own diagnostic (`E1023`, `E1053`, `E1076`, `E1134` and the like), the same
one that part gets wherever else it is written. `E1088` is reported only when
the whole written type is well formed and an element in it has no fixed size.
So `size_of[Map[Int, Int]]()` is `E1053` (`Map` takes no type arguments),
`Region[VolatileAddress[R]]` with `R` not `meta volatile` is `E1134`,
`Result[Region[Buffer], Map[Int, Int]]` is `E1053` although the region stands
first, and `size_of[Map]()` and `Region[Buffer]` are `E1088`. The rule orders
the faults of one written type. Two types written in different places are
reported in the order of the source, like any two faults.

### Descriptor call ABI

The descriptor is a small fixed aggregate, but it is an internal runtime
object, not the source-level call representation. `Region[T]` crosses an
Actus call boundary as one opaque pointer-sized capability on every target.
This lets the target ABI classify one pointer consistently; the compiler does
not manually split the six `u64` descriptor words into assumed registers and
does not expose a descriptor pointer in serialized state or the public source
model. The `RegionDescriptor` `#[repr(C)]` layout is used only by the private
runtime bridge.

Role-qualified calls receive the appropriate capability address: `abs` is
read-only, `ins` is exclusive mutable, and ownership cleanup remains attached
to the owner rather than to a temporary call representation. Target-specific
aggregate classification remains relevant to inline aggregates and any future
descriptor-by-value API, but is outside the current `Region[T]` ABI contract.

The runtime bridge remains private to the standard library/runtime facade.
Application modules cannot import raw bridge symbols or bypass the canonical
facade.

## Rejected alternatives

- **`Array[T, N]` alias:** changes inline storage and ABI semantics.
- **`Buffer` alias:** loses typed element layout and region generation rules.
- **Raw pointer field:** violates position independence and target neutrality.
- **Implicit indexing:** hides window availability and can introduce hidden
  I/O or unbounded latency.
- **Compiler-only magic without a source type:** makes ownership and cleanup
  invisible at call boundaries.

## Consequences

The compiler gains a precise path to support logical capacities larger than
resident memory while preserving the existing array contract. The first
implementation is intentionally explicit and serialized. Convenience
iteration, concurrent views, mapped storage, and target-specific acceleration
remain later decisions.

The semantic type, descriptor layout mapping, capability table, private
cleanup bridge, and hosted `std::region` operation bridges are implemented as
the first compiler boundary. The hosted bridge keeps resident bytes in a
bounded in-memory store, transfers the opening buffer into that store, returns
typed native `Result` objects, validates exact element widths and generations,
and performs no filesystem I/O. Explicit close releases the backend slot while
leaving the descriptor for lexical cleanup, so the owner is released exactly
once even when close is called before scope teardown.

Gate 37.6 now has hosted object and executable evidence for the descriptor
boundary: object sections, initialized data, symbol names, relocations, large
logical extent, Region-versus-inline representation, read/write, typed bounds
failure, closed-state rejection, publication, and cleanup are covered. The
current Region ABI is pointer-sized and target-neutral; target-specific inline
aggregate classification and the full scale and compatibility gates remain
open. The
current native evidence proves hosted Actus source execution on the configured
host; it does not prove embedded target behavior.

## Verification contract

- Semantic tests distinguish `Region[T]` from `Array[T, N]`.
- Semantic tests reject unsized or dynamically sized region element types.
- Role tests cover `erg`, `abs`, `ins`, and `dat` lifecycle rules.
- Cleanup tests prove that lexical teardown emits one capability-release bridge
  call and that move/explicit-close paths do not double-release.
- Layout tests assert one bounded descriptor ABI independent of logical length.
- ABI tests cover the target-neutral pointer-sized Region capability and its
  separation from inline aggregate classification without exposing a raw
  pointer in the public or serialized representation.
- Native tests execute explicit read, write, publication, close, and lexical
  cleanup paths; the runtime bridge test rejects a repeated drop.
- Object tests verify bounded symbols, relocations, sections, initialized data,
  output size, large logical extents, and separation from inline aggregates.
- Invalid descriptor, closed-state, and stale-generation paths return typed
  failures without compiler-generated traps.
