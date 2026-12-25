# Actus Alpha Guarantees

This document records the guarantees implemented by the Alpha compiler.

## Ownership

- `erg` is an owned binding and may be read, mutated, observed, lent, moved, or
  dropped.
- `dat` transfers ownership. The caller binding becomes `Moved`, and the
  receiving function becomes responsible for cleanup.
- `ins` creates an exclusive call-scope loan. The source owner becomes
  `Suspended` during the call and returns to mutable access afterward.
- Returning a value transfers ownership to the caller.
- Returning `abs` is allowed only for a single-origin non-owning view.
- Explicit `drop` changes an owned binding to `Dropped`; cleanup never drops
  the same binding twice.

## Views and loans

- `abs name = ref owner` creates a read-only view of `owner`.
- The compiler records every live view with its owner, scope, identity, and
  place in the source.
- An owner that a view observes is `Frozen`: it cannot be mutated, moved, or
  dropped.
- An owner that is lent with `ins` is `Suspended`: it cannot be read, mutated,
  moved, dropped, or observed.
- `ins` may be forwarded to nested helper calls, but one owner is never lent
  twice in one call.
- A returned view is recorded in the scope of the caller. A value that holds a
  view cannot outlive the owner of what it observes.
- A view ends with the scope of its binding.

## Cleanup

Owned bindings are cleaned up in reverse declaration order at scope exit.
Early exits unwind the affected scopes before transferring control. Moved and
already-dropped bindings are excluded from cleanup.

These guarantees are enforced before native code generation. They do not
depend on the native backend or on a garbage collector.

## Struct aggregates

- `open` controls whether a struct declaration crosses a module facade; fields
  do not have a separate visibility modifier.
- Unmarked fields are value fields. `erg` fields are owned mutable subresources
  and are included in the containing owner's cleanup plan. A move-only source
  (a `Buffer`, an `Arena[N]`, a struct or an enum) written into a value field is
  moved into the aggregate like an `erg` field, so no second owner of the same
  resource remains.
- `abs` fields are read-only, non-owning views. Mutation of the field or any
  nested path through it is rejected.
- `ins` fields are rejected because an exclusive loan is call-scoped and cannot
  become persistent aggregate state. `dat` is an operation-level transfer and
  is not a field declaration role.
- Structs are not implicitly copyable. Compatible whole-struct assignment
  transfers the source owner, cleans the destination's previous owned value,
  and reports use-after-move on later source access.
- Partial field moves are tracked by field path: the other fields stay usable,
  the owner as a whole does not, and cleanup, scope end or explicit `drop`,
  skips moved fields exactly once. Self-assignment and overlapping moves are rejected.
- Ordinary struct layout is deterministic by declaration order and target
  alignment. Packed and public C-ABI representations require their explicit
  contracts; unsupported aggregate ABI exposure is rejected or deferred.

## Numeric Comparisons and Output

The relational operators `<`, `<=`, `>`, and `>=` return `Bool`. Signed integer
operands use signed comparison semantics; unsigned integer operands, including
`Usize`, use unsigned comparison semantics; and `f32` and `f64` use their
corresponding floating-point comparison semantics. The semantic analyzer rejects
integer operands of different types (`E1140`, ADR-0120) and mixed numeric
families instead of inserting an implicit conversion.

When `print` receives an `abs Buffer`, the runtime writes exactly the Buffer's
current length. The operation is binary-safe and does not read beyond the live
range or require a null terminator.

## Operators, casts, and bounded storage

Equality, remainder, logical, bitwise, shift, and relational operators are
validated according to their operand families. `&&` and `||` are genuine
short-circuit control flow: the right operand is not evaluated when its value
cannot affect the result. Division and remainder by zero, invalid shift
counts, out-of-bounds indexing, and integer overflow of `+`, `-`, `*` and
negation have deterministic native failure paths in every build profile.
Wrap-around and saturation are explicit: `+%`, `-%`, `*%` and `+|`, `-|`,
`*|`.

`expr as Type` is the only supported primitive integer conversion syntax.
Constant casts are range-checked during semantic analysis; dynamic casts use
native overflow checks. `Array[T, N]` storage is contiguous and bounded, while
`Buffer` indexing is checked against its live length. `ins` loans mutate the
caller-owned storage in place and restore the caller's ownership state after
the call.
