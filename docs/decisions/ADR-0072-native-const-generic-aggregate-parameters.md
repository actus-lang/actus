# ADR-0072: Native ABI for Const-Generic Aggregate Parameters

## Status

Accepted.

## Context

Const-generic aggregate values already had native layout support when they
were created locally or returned through a caller-owned slot. A downstream
scale fixture exposed a missing composition: a specialized aggregate such as
`Fabric[256]`, whose storage contains a bounded array of packed elements, was
passed through an `ins` or `abs` parameter of a generic verb.

Strict semantic checking accepted the program, but native emission reported:

```text
native backend cannot lower parameter `fabric` of type `Fabric`
```

The concrete aggregate layout instance was not retained after generic verb
specialization. Typed local declarations also retained symbolic annotations
such as `Fabric[N]` instead of receiving the caller's concrete substitution.

## Decision

After generic verb specialization, native preparation collects every concrete
generic struct and enum type application present in specialized declarations.
Those instances are added to the layout and ABI registry using their complete
canonical identity, including const arguments such as `Fabric[256]`.

Typed owner declarations in specialized verb bodies apply the same type and
const substitutions as parameters, return types, and expressions. This keeps
the semantic type, aggregate layout, ownership role, and native parameter ABI
consistent.

Aggregate parameters continue to use the existing native representation:
bounded aggregates are lowered through their established indirect or direct
ABI classification, and `ins`/`abs` ownership remains compiler-checked. No
pointer or dynamic allocation is introduced by this change.

## Invariants

- [REQ-TYPE-0082] The argument of a const parameter is a number that is known
  when the program is compiled and that a `Usize` holds, 0 and 18446744073709551615
  included: the number itself or another const parameter. The other parameter stays
  that parameter in every field and payload of the type: in `verb f[M: Usize]`, the
  field `erg k: Kept[N]` of an `Out[M]` is a `Kept[M]`, so it goes where a `Kept[M]`
  goes (REQ-TYPE-0081). A generic type takes the same numbers as a generic verb. What the parameter is used for decides which
  number fits: the capacity of an array has its own limits (REQ-TYPE-0083), and a
  division by 0 is stopped by the check of the run, as for every other 0.
- Specialized aggregate layout names retain their complete type identity.
- Pack-backed arrays preserve element size, alignment, and contiguous stride.
- `ins`, `abs`, `erg`, and `dat` roles retain their existing ownership rules.
- Generic, direct concrete, facade, and nested generic calls use the same ABI.
- Invalid or unbounded aggregate applications remain rejected by semantic
  validation.

## 2026-12-25: a const argument of 0 (GitHub issue #359)

Until now the argument had to be positive, because the first const parameters
were the capacities of arrays. A const parameter is not only a capacity. The
verbs of `std::volatile` take the offset of a register, and the first register
of a block is at offset 0, so no program reached it. The number has no role of
its own (ADR-0126): it is a value that the verb or the type reads, and 0 is a
`Usize` like the others. The rule that an array has an element is a rule of the
array, so it is now stated there.

## 2026-12-25: every number of a `Usize` as the argument of a type

`at[4294967296]()` was accepted and `Box[4294967296]` was `E1023`, an unknown type:
the analysis took the arguments of a type for types unless they looked like the
capacity of an array, which has 32 bits. The declaration says which argument is a
number (its parameter is a const parameter), so the declaration is asked and the
text of the argument is not. An `Arena[4294967296]` was `E1023` for the same reason
and is `E1170` now, as each arena that is larger than a value can be. A number that
a const parameter gives an array and that no array has as its capacity is `E1083`
at the place that gives it.

## Verification

Native regressions cover a pack-backed aggregate passed through `ins` at
`Fabric[64]`, `Fabric[256]`, and `Fabric[1024]`, the same aggregate through an
`abs` parameter, and the same composition through a nested facade. The full
compiler quality suite, source-limit checks, and the downstream application's
strict scale benchmark are required before closing the associated Phase 36 gate.
