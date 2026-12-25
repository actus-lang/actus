# Meta attributes

Meta attributes are compiler-facing declarations written with `meta`. They
describe how Actus should discover, select, validate, or measure a declaration;
they are not runtime values and do not add hidden runtime behavior.

This directory documents the currently supported attributes:

- [`meta test`](test.md): marks a verb for the Actus test runner;
- [`meta target(...)`](target.md): selects declarations for a supported target
  family;
- [`meta fault(...)`](fault.md): injects one controlled failure into a strict
  test fixture;
- [`meta limitless(...)`](limitless.md): records a narrowly scoped exception
  to source-size conformance limits.
- [`meta must_use(...)`](must-use.md): requires an explicit use of a marked
  verb result.
- [`meta deterministic`](deterministic.md): rejects the filesystem, network,
  entropy, clock and volatile effects, and floating point, in deterministic
  verbs.
- [`meta realtime`](realtime.md): rejects host-dependent effects, unbounded
  loops, and floating-point operations in latency-sensitive verbs.
- [`meta bounded(...)`](bounded.md): requires a statically proven total
  iteration budget across a verb's checked call graph.

[`meta effect(...)`](effect.md) declares compiler-checked execution effects
such as blocking, clock, filesystem, network, allocation, entropy, and
volatile.

[`meta capability(...)`](capability.md) declares a closed, target-checked
platform capability and propagates that requirement across call boundaries.

[`meta repr(C)`, `meta repr(packed)`, `meta repr(align(...))`, and
`meta repr(transparent)`](repr.md) declare restricted, compiler-checked ABI
and layout representations for concrete value types.

[`meta volatile`](volatile.md) documents the explicit hardware-observable
memory-access contract described in ADR-0101.

[`meta zero_on_drop`](zero-on-drop.md) documents the explicit secret-storage
clearing contract described in ADR-0102.

[`meta copy`](copy.md) declares that a struct, an enum or a pack of plain data may be
duplicated, always by a written `copy(value: abs x)` (ADR-0124).

[`meta intrinsic(...)`](intrinsic.md) marks a verb of the standard library that the language
performs itself (ADR-0134).

[`meta stack_limit(...)`](stack-limit.md) documents the target-specific
machine-stack proof contract described in ADR-0103. No target has the proof
yet, so the attribute is rejected with `E1863`.

## General rules

- Metadata must use a compiler-recognized attribute name and argument shape.
- Metadata is checked before code generation; it cannot bypass parsing,
  semantic analysis, ownership checks, ABI validation, or runtime safety
  contracts.
- Placement is part of the contract. An attribute may be valid before a verb,
  in a file prelude, or only in a test fixture, depending on its definition.
- Unknown attributes, unsupported values, duplicate attributes, and invalid
  placement are compile-time errors.
- New metadata requires parser, semantic, formatter, tooling, documentation,
  and positive/negative regression evidence.

The language does not treat arbitrary `meta` names as user-defined annotations.
Adding a new attribute is a compiler change with an explicit compatibility and
diagnostics contract.

