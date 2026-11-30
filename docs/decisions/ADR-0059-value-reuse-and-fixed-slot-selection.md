# ADR-0059: Ownership-Safe Value Reuse and Fixed-Slot Selection

- **Status:** Accepted through Gate 32.5; Gates 32.6–32.9 in progress
- **Date:** 2026-10-04
- **Decision owners:** Actus language and compiler maintainers

## Context

Actus makes ownership roles explicit at every binding and call boundary. This
is correct for aggregates and mutable state, but small scalar values become
awkward when the same read-only value must be passed to several calls. A
caller currently has to manufacture expression-level copies, often with
identity arithmetic such as `value + 0u32`, when a callee accepts an owning
`erg` parameter. That obscures intent and produces repetitive source code.

The same problem appears when a fixed-layout type exposes several named slots.
Code that evaluates all slots must manually duplicate the same operation for
each field. A loop or a small accessor should express the iteration, while the
compiler must preserve bounds, ownership, layout, and native address rules.

The language needs a deliberate solution that keeps ownership explicit and
does not silently turn every scalar into an implicit copyable value.

## Decision

Actus will add an explicit, compiler-checked value reuse contract for eligible
small scalar types and a first-class bounded fixed-slot access pattern.

The implementation must provide:

1. [REQ-COPY-0003] an explicit copy or clone operation for values whose type
   is declared safe to duplicate;
2. [REQ-VIEW-0035] read-only scalar parameters that can be declared with `abs`
   without requiring an artificial ownership transfer at the call site;
3. [REQ-TYPE-0004] a bounded accessor or equivalent compiler-supported
   lowering for selecting one field from a fixed slot set by an integer index;
4. [REQ-CG-0003] native lowering that preserves the declared aggregate layout
   and emits bounds checks according to the selected safety profile;
5. [REQ-DIAG-0002] diagnostics when a value or aggregate is not eligible for
   the requested reuse operation.

[REQ-COPY-0004] The compiler must not infer a deep copy for an owning
aggregate, a resource handle, a buffer, or any type with a cleanup obligation.

[REQ-COPY-0005] A value reuse operation is valid only when the type contract
proves that duplication is safe and deterministic.

## Ownership contract

- `erg` remains an owning mutable binding and a call using `erg` may move it.
- `abs` remains a read-only view and does not consume the caller binding.
- `dat` remains an ownership transfer and never becomes copyable by default.
- `ins` remains a scoped exclusive loan and does not create a second owner.
- Explicit scalar reuse produces a new value only for types approved by the
  compiler's copy contract.
- Any unsupported reuse attempt is rejected during semantic analysis.

## Fixed-slot access contract

[REQ-CG-0004] The compiler may lower a fixed-slot accessor to direct field
address selection, but it must retain:

- the declared slot count;
- the element type and ownership role;
- the packed layout and alignment contract;
- an explicit out-of-range behavior;
- deterministic native code generation.

[REQ-VIEW-0036] The accessor must not expose raw operating-system pointers or
allow a caller to bypass the ownership role of the selected field.

## Alternatives considered

### Identity arithmetic as copying

Rejected. It is type-specific, visually misleading, and can fail for values
where arithmetic is not defined. It also hides the ownership decision from
the reader.

### Implicit copy for every scalar

Rejected at the time, because a future resource-like scalar type would have
been duplicated silently by default. Superseded by
[ADR-0126](ADR-0126-scalars-are-values.md): a resource is never a bare scalar,
it is a struct that declares a `Drop` contract, so a scalar carries no
ownership and every read of it is a copy. `copy(value: abs x)` stays valid for
a scalar but is no longer required.

### Manual source unrolling

Rejected as a language-facing solution. Generated or compiler-lowered
unrolling may be an implementation detail, but users should not have to
duplicate every fixed slot operation by hand.

### Raw pointer based indexing

Rejected. It would bypass layout safety, bounds checks, and the position
independence guarantees of Actus aggregates.

## Acceptance evidence

The implementation is accepted only when all roadmap gates pass, including
accepted and rejected semantic fixtures, native executable coverage, layout
and bounds checks, ownership diagnostics, and a source-level example that
uses explicit reuse without identity arithmetic or manual repeated calls.

## Consequences

The feature adds a small amount of type metadata and semantic checking. In
exchange, Actus source can express repeated read-only scalar use and bounded
slot traversal directly, while aggregate ownership and cleanup remain
fail-closed.

## Gate 32.1 implementation evidence

The first accepted form is:

```act
erg repeated: u32 = copy(value: abs value);
```

The compiler accepts `Int`, `Bool`, and fixed-width integer values.

[REQ-COPY-0006] The compiler rejects calls without an explicit `abs` role.

[REQ-COPY-0007] The compiler rejects cleanup-bearing aggregates.

Semantic coverage is in `tests/semantic_intrinsics.rs`; native executable
coverage is in `tests/arrays_cli.rs`.

This gate made the written copy the only way to reuse a scalar that a binding
had moved. [ADR-0126](ADR-0126-scalars-are-values.md) supersedes that part: a
binding such as `erg b = a` copies a scalar and leaves `a` usable, so
`copy(value: abs x)` is an optional explicit form for a scalar.

## Gate 32.3 implementation evidence

[REQ-TYPE-0005] The existing indexed place form, `values[index]`, is the
bounded fixed-slot access form. It preserves the array element type and
declared capacity during semantic analysis, retains packed layout metadata for
pack-backed storage, and enforces ownership roles for indexed views and
mutations.

[REQ-TYPE-0006] Constant invalid indexes are rejected during semantic
analysis; computed indexes use the existing deterministic native bounds
checks.

Semantic evidence is in `tests/semantic/arrays.rs`,
`tests/semantic/packs.rs`, and `tests/semantic/loans.rs`. Native indexed access
evidence is in `tests/arrays_cli.rs`.

## Gate 32.4 implementation evidence

[REQ-CG-0005] Native lowering keeps explicit scalar reuse as a value
operation: the validated operand is lowered directly without identity
arithmetic.

[REQ-CG-0006] Indexed selection uses the declared element size for address
calculation and retains the native bounds check.

Existing packed-field and aggregate tests verify that
stride and field offsets remain stable, while deterministic object tests and
architecture checks cover reproducibility and the absence of raw pointer
escape paths.

Native executable evidence is in `tests/arrays_cli.rs`, including
`executes_explicit_scalar_copy_natively` and
`executes_direct_and_computed_fixed_slot_selection_natively`.

## Gate 32.5 implementation evidence

Parser and formatter fixtures preserve explicit scalar reuse and indexed
selection. The language server exposes the reuse intrinsic through completion,
hover, signature help, and semantic tokens. The language guide and coding
guide document the accepted type set and stable diagnostics `E1016`, `E1021`,
and `E1085`.

The accepted conformance fixture is
`tests/fixtures/phase32/value_reuse_and_fixed_slots.act`. Strict checking,
native executable emission and execution, semantic analysis, native indexed
tests, LSP tests, architecture checks, and ownership tests all pass.

[REQ-TYPE-0007, retired by ADR-0134] Compatibility impact: the declaration
namespace permits a module-scoped verb named `copy` so existing
standard-library APIs remain valid. The standard library's generic `copy` is
now `copy_stream`, so the exemption has no reason left, and `copy` is a
reserved intrinsic name (REQ-TYPE-0014).

Intrinsic dispatch is a fallback when no local signature exists; the explicit
scalar form remains available in sources without a local `copy` declaration.

## Follow-up: imported generic `copy` and intrinsic dispatch

Historical note: the imported generic `copy[R, W]` that this section describes
is now `copy_stream[R, W]` in `library/std/src/io/copy.act`, and Gate 32.9 is
the record of a fixed bug. Items 1 and 3 below remain in force; the rest of
the section records how the dispatch rule came about.

Gate 32.5 established that a module-scoped verb named `copy` may coexist with
the scalar reuse intrinsic. Native module aggregation exposed a second case:
an imported standard-library generic `copy[R, W]` can be visible in the same
semantic environment as a scalar call written as
`copy(value: abs scalar)`. That call must not be inferred as a two-parameter
reader/writer generic invocation. The compiler must resolve the call by shape
and provenance:

1. [REQ-TYPE-0008] a local module-scoped `copy` declaration keeps
   source-level precedence;
2. a two-argument `reader`/`writer` call resolves to the imported generic verb;
3. [REQ-TYPE-0009] a one-argument scalar `value` call resolves to the
   compiler-checked copy intrinsic when no local declaration shadows it;
4. unsupported intrinsic values remain rejected by the existing copy contract.

This rule applies before generic specialization so an unresolved parameter such
as `W` cannot leak into the second native semantic pass. Gates 32.6–32.8 add
the regression and native evidence for this boundary.

The first native run after this dispatch fix exposed the next compiler
boundary: during the second semantic analysis after specialization, an
imported aggregate member declared as `u32` can be reported as
`Result[Int, IoError]`. This is tracked in Gate 32.9 and must be fixed in the
compiler's type propagation path rather than by changing the application
source.
