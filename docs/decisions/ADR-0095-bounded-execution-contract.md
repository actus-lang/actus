# ADR-0095: Proof-carrying bounded execution contracts

- Status: Accepted
- Date: 2026-10-29
- Scope: `meta bounded(...)`, static resource budgets, native boundaries, and
  diagnostics

## Decision

Actus will support `meta bounded(...)` as a compile-time resource contract.
Fields are explicit, width-checked, non-negative `u32` or `u64` literals. The
attribute is a proof obligation, not a runtime counter, optimization hint, or
approximate performance estimate.

```actus
meta bounded(max_iterations: 1024u32)
verb process(erg state: State) -> Int {
    for erg index: u32 in 0u32..8u32 {
        step(state: ins state, index: erg index);
    }
    return 0;
}
```

The stable vocabulary is `max_iterations`, `max_call_depth`, `max_calls`,
`max_allocations`, `max_allocation_bytes`, `max_stack_bytes`, and
`max_io_bytes`. A field is never silently ignored: it may be accepted only
when its proof boundary is implemented, otherwise compilation must explain the
missing proof.

## Budget algebra

The semantic checker computes a conservative worst-case budget:

- sequential statements sum their proven budgets;
- branches use the maximum budget of any reachable branch;
- a statically bounded range loop contributes its proven maximum iteration
  count multiplied by the worst-case body budget;
- a fixed-array loop contributes its fixed capacity multiplied by the worst-
  case body budget;
- nested loops compose through the same multiplication rule;
- a call contributes one call and one call-depth level;
- calls repeated by a proven loop multiply those costs;
- all arithmetic is checked for overflow and rejects on overflow;
- an empty or non-executing path contributes zero.

The semantic pass enforces every declared dimension for the source-level facts
it can prove: fixed buffer allocations, statically known local scalar sizes,
and declared filesystem/network calls. Unknown allocation, layout, or I/O size
is rejected rather than guessed. A runtime-dependent range endpoint is not
treated as a proof of a finite bound merely because it is an integer.

## Interprocedural boundary

Bounded signatures propagate through qualified imports, generic
specializations, dynamic role methods, and native declarations. A bounded
caller cannot invoke a callee without an explicit compatible bounded
signature. The callee's declared budgets are added to the caller's call and
iteration budgets and are multiplied when the call occurs inside a proven
loop.

The calls of every verb and of every performed method are followed over all
units of the program (REQ-EFF-0006), so static and dynamic method recursion is
included in the proof, in whichever module it goes on. Dynamic and native boundaries are still proof boundaries:
their declared signature is required, and an unknown resource dimension
remains an error rather than an assumed zero.

## Recursion and call graph

Direct and mutual recursion require an explicit finite recursion contract.
Until the recursion-bound form is implemented and checked, any recursive path
reachable from a bounded verb is rejected. Imported, generic, dynamic, and
external calls cannot hide an unbounded path; imported bodies and perform
implementations are checked before publication.

An external or native declaration must explicitly provide a compatible bound
contract before it can be called from a bounded verb. If the native boundary
cannot provide a proof, the call is rejected; the compiler never guesses a
bound and never inserts an implicit runtime limiter.

## Relationship to other contracts

`bounded` does not imply `realtime`, determinism, absence of allocation, or
absence of blocking. Those properties remain separate effect and context
contracts. A verb may therefore be bounded but blocking, or realtime and
bounded only when both declarations are present and both checks pass.

`meta limitless` cannot disable bounded checking. Ownership, cleanup, ABI,
serialization, and runtime semantics remain unchanged.

## Proof boundary

This contract proves source-level control-flow iteration counts only. It does
not claim a machine-level WCET, instruction count, cache latency, scheduler
latency, interrupt latency, or native implementation cost. Those require a
target-specific measurement contract and are outside this metadata's meaning.

## Required implementation evidence

Implementation must include parser and duplicate checks; constant and overflow
validation; sequential, branch, range, array, and nested-loop fixtures;
unknown-bound and over-budget negatives; direct and mutual recursion tests;
imported, generic, dynamic, and native boundary tests; formatter and LSP
coverage; stable diagnostics; and proof that no runtime counter or ownership
behavior is introduced.

## 2026-12-08: each call has the edge of the callee it resolves to

Bug #162. A call `name(self: ROLE x, ...)` is one action, and the participant
in the `self` role decides which verb performs it: the verb or role method
whose `self` parameter takes the type of `x` (REQ-TYPE-0012). The call graph of
this contract and of `meta stack_limit` (ADR-0103) was built before types are
known, so when a verb with a `self` parameter and a role method share `name`,
the call got an edge to each. A contract was then rejected for a recursion or
an unclaimed native call that only the other candidate reaches, an action the
program never performs. The participants, their roles and their states do not
change; the graph only follows the action the call performs.

- [REQ-EFF-0004] The call graph of `meta bounded` and of `meta stack_limit`
  has, for each call, an edge to the verb or role method the call resolves to
  (REQ-TYPE-0012) and to no other declaration of the same name. The graph of
  every program is checked after its verbs are analysed, with the callee that
  each call names (REQ-CG-0095). A call through a type parameter has, in an
  instance, the edge of the method that the given type performs; only a call
  on a `dynamic` participant has an edge to every method that may answer it.
  The direct-recursion check of `meta bounded` and of `meta realtime`
  (ADR-0094) reads the same resolved target: a call is a recursion of the verb
  being analysed only when it takes that verb itself, or, in a performed
  method, the method that the same `perform` target performs or a role method
  of a generic or `dynamic` receiver, which may dispatch to it. A call that
  takes a verb or a role method of another declaration of the same name is a
  call of another verb, with the rules of every such call. Inside a performed
  method, a call `name(self: ROLE x, ...)` has the edge of the method
  performed for the type of `x`, which is the method of the same `perform`
  only when `x` has its type; a call through a generic or `dynamic` receiver
  has an edge to every method that may answer it. The budget of a call is
  the contract of the declaration it resolves to: the role method that it
  takes, or the verb.

Bug #203. The same name decided the direct-recursion check: a bounded or
realtime verb `seek` that hands `b` to the role method `seek` of `B` was
refused as calling itself, although the participant in the `self` role sends
the action to another declaration and the verb is never re-entered.

Bug #204. The budget of a call was read from the verb of the callee's name:
a call that took a role method cost the contract of a verb of that name, or
one call of depth one when no verb had the name, whatever the method itself
declares. The action the call performs is the method's, so its cost is.

Bug #205. Inside a performed method, every call `name(self: ROLE x, ...)` had
an edge to the method of the same `perform`, even when `x` has another type
and the action is performed by that type's method. A method of `B` that hands
a `C` to `seek` was refused as calling itself.

## 2026-12-28: the participant tells which body a call enters

Until now a program without two declarations of one name was checked before its
types were known, and a call `run(self: abs a)` had an edge to the method `run`
of every type that performs the role. The participant in the `self` role is
known before the program runs, and it performs the action with its own method.
The methods of other types are no part of the action, so a recursion in one of
them says nothing about this call (REQ-EFF-0004). What a call names is known
once its participants are, so a fault of a participant, such as a wrong type or
a wrong role, is reported before a path of calls. The programs that change are
listed in ADR-0148.

## 2026-12-11: every part of a verb is counted

A budget is what the action of a verb may take, and every part that it evaluates
takes a part of it. The indexes of an assigned place, the guards of a `case`, the
bounds and the collection of a `for` and the length of a buffer were left out, so
a verb that called another one there kept a budget that it did not have.

- [REQ-EFF-0007] The budget of `meta bounded` finds a call, an allocation and a
  loop wherever it stands in a statement: in an operand, an argument, an index, a
  length, an arm or the header of a loop.

## 2026-12-11: what is not known is not zero

A loop whose count only a run tells was counted as no turn at all: the calls and
the allocations of its body were dropped from the budget. The count of a loop
over an array of arrays was the one of the inner array, a bound that constants
compute (`0..(2 + 2)`) had no value, and an array that is made was a call.

- [REQ-EFF-0009] A loop costs what its body costs, times its turns. Where only a
  run tells how many turns there are, what one turn costs has no limit, and what
  it does not cost stays zero. Literals and constants tell the bounds of a
  range, and the type of an array tells its elements.
- [REQ-EFF-0010] A value that the language itself makes, of an enum, an array or
  an arena, is not a call.

## 2026-12-11: a limit that a callee does not declare is not known

A called verb that declared `meta bounded` without `max_calls` or
`max_call_depth` was counted as one that makes no call and has no depth. The
budget of the caller then held a number that nothing proved. The callee is a
participant in the caller's action, and what the caller knows of the callee's
action is the contract that the callee declares.

- [REQ-EFF-0011] The calls and the depth of a call are those that the contract
  of its callee declares: of a verb, of the role method that it takes, of a
  generic verb, in any module. A dimension that the contract does not declare is
  not known, so a `meta bounded` limit of that dimension in the caller is
  `E1130`, and the message names the callee and the dimension that it should
  declare. A call of an intrinsic costs one call of depth one, and what the
  language makes itself is no call (REQ-EFF-0010).

## 2026-12-28: a release costs what its drop contract costs

A verb with `meta bounded` that ends an owner runs the drop contract of its type, and the budget did
not hold it. The release counts as a call of that contract (REQ-EFF-0013 in ADR-0091, which says what
it costs in each limit). A contract without `meta bounded` is a callee without one, so the
budget of the verb cannot be proven. The calls and loops of the body are judged with the verb; what
the releases add is judged when every module is known, because a type can perform `Drop` in another
one.
