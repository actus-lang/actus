# ADR-0027: Deterministic RAII Scope Drop Semantics

- Status: Accepted
- Date: 2026-09-26
- Scope: lexical cleanup and owned resource destruction

## Context

Files, sockets, device handles, and other operating-system resources require
exactly one release. Actus has no garbage collector and must remain suitable
for bounded and freestanding environments. Cleanup must therefore be a
compiler-proven property of lexical ownership rather than a best-effort
runtime convention.

## Decision

[REQ-CLEAN-0005] When an `erg` binding owns a resource with a registered
cleanup contract, the compiler schedules its drop at the end of the binding's
lexical scope.

[REQ-CLEAN-0006] Drops execute in strict last-in, first-out order.

[REQ-CLEAN-0065] The same cleanup plan is used for normal scope exit, explicit
return, loop control, and error propagation.

[REQ-CLEAN-0007] A resource type declares its cleanup contract through an
explicit performance of the standard `Drop` role:

```actus
perform Drop for File {
    verb drop(ins self: File) { /* release the OS handle */ }
}
```

[REQ-CLEAN-0102] A contract belongs to the one type that it names. A generic
declaration has a type for every choice of its arguments, so
`perform Drop for Row[Int]` says how an owner of the type `Row[Int]` ends and
says nothing about a `Row[Bool]`. Every place that asks how an owner ends asks
about that one type: a value that an assignment replaces is released, a
temporary of the type is an owner that needs a scope (`E1160`, `E1061`), and the
end of a `Row[Bool]` does nothing to a view in it. In a generic verb the
type `Row[T]` is judged for the worst case, a `T` that the contract is performed
for.

[REQ-CLEAN-0104] A type has one drop contract. The contract is the one definition of
how an owner of the type ends, so a second `perform Drop` for the same type, in the
same file or in the program beside a module, is `E1156`, as a second performance of
any other role is (REQ-TYPE-0028 in ADR-0014). Which type a contract is for is decided
as for a performance: `Row[Int]` and `Row[Bool]` are two types, and so are `Row[Page]`
and `Row[abs Page]`. (Added 2026-12-27, GitHub issue #391: two contracts in one file
passed the check and did not build, and of a contract of a module and one of the
program the one of the module ran.)

[REQ-CLEAN-0105] The type that a contract is for, and the methods of its block, are
judged as those of a performance of any other role. A name that no declaration has,
such as the `T` of `perform Drop for Row[T]`, is `E1023`: a contract belongs to one
type, and `T` is none. A generic type without its arguments, or with another number
of them, is `E1053`. A second method `drop` is `E1057`. A block may declare further
verbs beside `drop`. (Added 2026-12-27, GitHub issue #395: `Row[T]` passed the check
and its contract never ran, and the others passed it and did not build.)

[REQ-CLEAN-0106] The language declares the role `Drop`. A role that a program or a
module declares with this name is `E1055`, used or unused and whatever its methods
are: with a second role of the name, `perform Drop` would mean the end of an owner in
one place and an action like any other in the next. A struct or an enum may have the
name. (Added 2026-12-27, GitHub issue #396: such a role was accepted, and a type that
performed it in place of the language's one had no cleanup of its own.)

[REQ-CLEAN-0094] The drop contract is part of what a type says about the end of
its owners, so it belongs to a type that a program declares. The language
declares its own types and says how a value of each ends (REQ-CLEAN-0027): a
drop contract for a scalar, a `Buffer`, an `Arena`, an `Array`, an `Option`, a
`Result` or any other type of the language is `E1169`. A struct that owns such a
value has a contract of its own, which runs before the value ends.

[REQ-CLEAN-0008] The only cleanup form is
`perform Drop for T { verb drop(ins self: T) { ... } }`.

[REQ-CLEAN-0009] A free verb named `drop` is rejected with `E1022`, because
`drop` is reserved for the cleanup intrinsic; the diagnostic shows the
`perform Drop` form to write instead.

[REQ-CLEAN-0010] The declaration is a language-level cleanup contract; the
compiler does not infer a destructor from a field name or a host-language
implementation detail.

[REQ-CLEAN-0066] The cleanup action is emitted exactly once for every live owned
resource.

[REQ-CLEAN-0011] `abs` views and `ins` loans are non-owning and never receive
an owned drop.

[REQ-CLEAN-0012] `dat` transfers move the cleanup responsibility to the
destination; the source is removed from the caller's cleanup plan.

[REQ-CLEAN-0013] Partially moved structures drop only the fields that remain
owned. Such a structure has no drop contract, and no part of it with a contract
of its own lacks one of its parts (REQ-CLEAN-0107).

[REQ-CLEAN-0107] An owner whose type has a drop contract is whole where it ends.
The end is an action: the owner takes part in `drop(ins self: ..)`, which borrows
all of it and gives it back, and its fields end after that. When a part was
handed over, the contract would act on a value of which something belongs to
another owner, so there is no participant `self` for it. A part that has left is
therefore given a new value before the owner ends, and the owner that ends
without it is `E1175`. The rule holds

- at every end: the end of a scope, `return`, `?`, `break`, `continue`, an explicit
  `drop`, the assignment of a new value to the owner or to the place that holds it,
  and the end of a value that no participant holds (`make().part` of a value with a
  contract takes the part out of a value that ends there);
- for the owner itself and for every value inside it that has a contract, through
  fields and boxes. A part that leaves a struct without a contract leaves the
  rest to end as REQ-CLEAN-0013 says, and a value with a contract may leave as a
  whole;
- for the payload of an enum with a contract: the arm of a `case dat` holds the
  owner and ends it. A pattern that binds a participant takes it out and nothing can
  put a payload back, so it is `E1175`. An arm that binds only scalars, views or
  `_` leaves the owner whole, and the contract runs at the end of the arm.

The end of a scope that no path reaches is no end. An owner stays active in a `loop`
that nothing leaves, so no contract acts on it and a part may be missing.

A part that only takes part as `abs` or `ins` never leaves. (Added 2026-12-28,
GitHub issue #419: such an owner ended without its contract, although REQ-CLEAN-0005 schedules it at the end
of the scope. The code that hands a part on was accepted and the contract was
silently left out.)

[REQ-CLEAN-0014] Scope cleanup respects access state. An owner cannot be
dropped while it is `Frozen` by a live view or `Suspended` by an active `ins`
loan. The compiler reports the conflict at the operation that would violate
the state machine.

## Exit lists and value cleanup

[ADR-0125](ADR-0125-static-cleanup-at-every-exit.md) specifies this decision
in detail: every exit (scope end, `return`, `break`, `continue`, `?`) releases
exactly the owners live there, as one list the analyzer computes; `erg` and
`dat` parameters are owners of the verb's scope; and the cleanup of a value
runs its own `Drop` first, then its owned fields in reverse declaration order,
an enum by its active variant and an array last element first.

## Lowering contract

[REQ-CLEAN-0015] The semantic analyzer produces an ordered cleanup plan for
every exit.

[REQ-CG-0001] Code generation emits the release calls of an end exactly where the
body has that end (REQ-CG-0112 in ADR-0148) and derives no end itself.

[REQ-CLEAN-0016] Cleanup is not a background task, does not require a
collector thread, and does not allocate a drop record at runtime.

## Constraints and verification

- [ ] Define resource cleanup contracts for `std::fs::File` and sockets.
- [x] Verify LIFO cleanup across nested blocks and early returns.
- [x] Reject double drop, drop of a moved owner, and drop of a live view.
- [x] Verify cleanup on `?`, `break`, and `continue` paths.
- [x] Add native tests proving exactly-once release.

This ADR defines lexical resource cleanup; it does not define finalization for
non-owned values or a general destructor language feature.
