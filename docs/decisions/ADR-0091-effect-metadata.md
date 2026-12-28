# ADR-0091: Explicit effect metadata

- Status: Accepted
- Date: 2026-10-29
- Scope: `meta effect(...)`, effect declarations, call-graph propagation,
  diagnostics, tooling, and target-specific effect policy

## Context

Actus code must make blocking I/O, filesystem access, allocation, entropy, and
other operational boundaries visible. Today those properties are enforced only
by individual APIs and review. A compiler-recognized effect contract can make
the boundary checkable without hiding ownership, adding runtime reflection, or
turning a performance hint into a safety guarantee.

## Decision

Introduce a declaration-level form:

```actus
meta effect("filesystem")
verb load_manifest(abs path: Path) -> Result[Manifest, IoError] { ... }
```

The accepted effect vocabulary is intentionally closed and compiler-registered:
`blocking`, `clock`, `filesystem`, `network`,
`allocation`, and `entropy`. An unknown effect name is a compile-time error;
there is no user-defined escape hatch and no wildcard effect.

Effects are properties of a verb signature. A call to an effectful verb
propagates the declared effects to its caller's checked call graph. A caller
may explicitly declare compatible effects, but a declaration must not erase,
rename, or under-report a callee effect. Native declarations require the same
explicit contract at the ABI boundary.

Role methods are effect-bearing interface contracts. A role method declares an
upper bound for implementations: every `perform` implementation must declare
a subset of the role method's closed effect set. A pure implementation may
therefore satisfy an effect-bearing role, but an implementation may not add an
effect that the role did not declare. The role method's signature remains the
effect boundary used by dynamic dispatch and generic role-bound calls, while a
direct concrete call retains the implementation signature. This prevents
implementation-only effects from being hidden while allowing one role to have
both hosted and in-memory implementations.

Target filtering is effect-neutral: target selection may remove a declaration
because of its target metadata, but it must never remove or rewrite effects on
a declaration that remains. The accepted contract does not define a restricted
context such as `meta realtime`; a future restricted-context ADR may consume
these effect signatures without changing their meaning.

## Safety invariants

- Effects are compile-time contracts with no implicit runtime representation.
- Ownership, cleanup, ABI layout, and return roles remain unchanged.
- An effect cannot authorize an operation; it only describes an already
  declared capability or operational property.
- Callers cannot suppress effects with aliases, generics, facades, or external
  declarations.
- A role method must declare every effect permitted to any implementation;
  implementations may only declare subsets of that contract.
- Dynamic and generic role calls use the role's conservative effect contract;
  direct concrete calls use the concrete implementation's effects.
- The compiler must reject under-declared callers deterministically.
- Effect checking must not infer hidden allocation or filesystem behavior from
  names; only registered signatures and native contracts provide evidence.

The standard logical-region boundary follows the same rule. Opening a region
or remapping its resident window has an explicit `allocation` contract because
the hosted runtime creates replacement resident storage. Checked reads,
writes, publication, cancellation, lifecycle close, metadata inspection, and
pinning remain effect-free because they operate on already-owned bounded
storage and do not perform external I/O or allocate replacement storage.

`meta realtime` consumes these signatures as a stricter context contract. It
does not redefine effects or authorize them; it rejects every effectful call
from a realtime verb, including allocation, and separately rejects unbounded
loops and floating-point operations.

## Required implementation evidence

Before acceptance, the implementation must include positive and negative
fixtures for direct calls, imported calls, nested facades, generic calls,
recursive call graphs, dynamic dispatch, external declarations, target
filtering, formatter output, LSP metadata, and stable diagnostics. The strict
suite must prove that effect metadata does not alter ownership or ABI behavior.

## 2026-12-28: the release of an owner is an action of its verb

GitHub issue #386. A contract of a verb read its calls and not its releases. `verb quiet()` that owned
a `File` closed it at the end of its scope, with the effects `filesystem` and `blocking` of the drop
contract of `File`, and no signature on the way showed them. A verb with `meta realtime`, `meta
deterministic` or `meta bounded` ran the same contract, and nothing proved it.

**The argument.** A drop contract is an action with one participant. `perform Drop` declares it as
`verb drop(ins self: T)`: the owner is lent to its own last action. Who makes that action happen is
the verb in which the owner ends. It holds the value as `erg`, or received it as `dat`, and nobody else
can end it: before the release the owner is active, and after it the owner is gone. An
`abs` or an `ins` participant is held by somebody else, so the verb that observes or borrows it ends
nothing. The release is not written as a call, but it is an action of this verb and of no other, so
the verb answers for it as for a call that it writes.

- [REQ-EFF-0013] A release that runs a drop contract counts as a call of it in the
  `meta effect`, `meta capability`, `meta deterministic`, `meta realtime` and `meta bounded` of the
  verb in which the owner ends. It holds for the end of a scope, wherever it is left, for `drop`, for
  an assignment that replaces a value, and for a value that no binding receives; for the value itself
  and for every value that it owns; and for a contract that another module performs. What the verb
  does not allow is rejected with the code of such a call: `E1121`, `E1131`, `E1124`, `E1125` or
  `E1130`.

What does not end runs nothing. An owner that moved out ends in the verb that received it. An owner
that gave a part away is no whole value any more: its own drop contract does not run (ADR-0046), and
the contracts of the parts that it still holds do.

**What a release costs in each budget.** One call of each drop contract that it runs, with
what the contract declares, as REQ-EFF-0011 counts a call:

| limit | cost of a release |
| --- | --- |
| `max_calls` | one for each drop contract that runs, and the `max_calls` that it declares |
| `max_call_depth` | one more than the largest `max_call_depth` of those contracts |
| `max_iterations` | the `max_iterations` that each contract declares; to end the elements of an array is no loop of the verb |
| `max_allocations`, `max_allocation_bytes`, `max_io_bytes` | what each contract declares, when it declares the effect |
| `max_stack_bytes` | the `max_stack_bytes` that each contract declares |

- The value and the values that it owns end one after the other, so they add up. An array ends each
  element. Of the variants of an enum one holds a value, so the largest one counts.
- An owner ends once, however many ways lead out of its scope. It counts once each time its scope is
  entered: in a loop, once for each turn. An assignment and a `drop` count where they are written.
- What the language ends by itself, the bytes of a `Buffer`, the block of a box, an arena, runs
  no contract and costs no call (REQ-EFF-0010).
- A drop contract without `meta bounded`, or without a limit of calls or depth that the verb
  states, has no known cost: `E1130` names it.

**Generic verbs.** `verb consume[T](dat value: T)` ends a value of a type that only a call tells. The
verb is judged for each instance, and the message stands at the call that gives the type. The
contracts are those of the generic verb, as they are for everything that it does. A generic verb that
does not declare the effect of a drop contract does not take a value of that type, so no signature
hides the effect.

**`dynamic`.** A `dynamic` participant is observed, so nothing ends there. A performed method answers
for the owners that end in it, within the effects that the role method allows (`E1122`).

`meta stack_limit` is not part of this rule. No target proves it yet (`E1863`), and its proof over all
modules of a program is work of its own (ADR-0103).

Programs that declare what their owners do at the end do not change. The standard library, the
examples and the pages of the documentation needed no change.
