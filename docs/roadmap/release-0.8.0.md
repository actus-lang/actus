# Release 0.8.0

Release 0.8.0 is about language correctness. It fixes every known fault of the
compiler that let a program free memory twice, read memory after it was freed,
leak, give a wrong result, or pass `check` and then fail to build. It adds
`Boxed[T]` (ADR-0147, step 2) and writes the roles of the participants at every
call (ADR-0151). The plans of [release 0.5.0](release-0.5.0.md) are unchanged.

## Language

- A participant writes its role at every call; a value (a scalar) needs none
  (ADR-0151).
- Every part of a statement is evaluated once, in the order it is written
  (ADR-0133, REQ-CG-0038 to REQ-CG-0040).
- One complete rule says what every view observes: a view freezes what it
  observes on every path, never outlives it and is never copied (ADR-0146).
- `Boxed[T]` and `std::boxed`: the owner of one value in a heap block of its
  own; `box` is declared with `meta intrinsic` (ADR-0147, ADR-0134).
- A value of a type parameter bounded by `Numeric` is read like a scalar
  (REQ-COPY-0032).
- A value copied out of an arena is independent of it; a place in an arena
  keeps the arena alive (ADR-0030).
- Modules and packages: a call resolves in the module that writes it, a path is
  the spelling of one declaration, and a performance is known wherever its
  role and type are (REQ-MOD-0026 to REQ-MOD-0030).
- Whole-program checks: drop contracts that start themselves again across
  modules (E1157), endless generic instances (E1171), values larger than a
  target holds (E1170), recursion and budgets across modules under `realtime`,
  `bounded` and `stack_limit` (ADR-0149, ADR-0095).
- The compiler gives the same diagnostics in the same order on every run.

## Compatibility

- Programs that the earlier compiler accepted and that freed memory twice, read
  freed memory or gave wrong results are now rejected; each pull request lists
  them.
- C ABI: `Option` has the tags `None = 0` and `Some = 1`; an `extern "C"` verb
  that returns `abs Struct` returns a pointer; `Option[abs Buffer]` is a tag and
  a header.
- `std::path` returns `Option[PathComponent]`.

## Not in this release

- The machine proof of `meta stack_limit`. This release accepts the attribute for
  Linux x86-64 and Cortex-M without comparing a frame with the limit (GitHub
  issue #333).
- ADR-0147 steps 3 and 4 (E1161 and the removal of hidden heap blocks).
- Integers wider than 64 bits.
