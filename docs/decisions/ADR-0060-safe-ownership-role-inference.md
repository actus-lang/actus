# ADR-0060: Safe Ownership Role Inference

## Status

Accepted for Phase 33 Gate 33.1.

## Context

Actus currently requires a role at call sites even when the role is already
uniquely determined by the binding and the callee signature. Repeating
`abs` and `ins` in every call makes ownership-safe code harder to read without
adding information in those cases.

This relaxes the mandatory call-site role of ADR-0020 for the cases below.

Role inference must not become implicit ownership transfer. A wrong inference
could change cleanup, borrowing, or caller binding state, so the compiler must
only infer a role when the binding role and the call contract identify exactly
one safe result.

## Decision

[REQ-OWN-0059] The first inference profile applies only to static calls whose
resolved parameter role is `abs` or `ins`:

1. [REQ-VIEW-0083] An omitted role for an `abs` parameter is inferred only when the expression
   is a readable `abs` binding of a scalar type and passes the existing read-only validation
   (changed on 2026-12-10 by ADR-0151; see the note below).
2. [REQ-VIEW-0084] An omitted role for an `ins` parameter is inferred only when the expression
   is an `ins` binding with an active mutable ownership state and passes the
   existing exclusive-loan validation.
3. [REQ-OWN-0060] The compiler never infers `erg` or `dat`.
4. [REQ-OWN-0061] The compiler never infers through dynamic dispatch, unresolved calls,
   external ABI boundaries, generic ambiguity, aggregates, buffers, resources,
   field mutation, or expressions with more than one possible ownership root.
5. [REQ-OWN-0062] An explicit role always wins and is preserved with its source span.
6. [REQ-OWN-0063] If an omitted role cannot be proven by this profile, existing argument-role
   validation rejects the call. The caller must write the explicit role.

[REQ-OWN-0078] An argument to an `erg` or `dat` parameter that is a binding or a field path of a non-scalar value must be written with its role; an omitted role is rejected with `E1016`, and the fix writes the declared role. A scalar value and a fresh owned value need no role.

The rule follows from the role model: a participant that is handed over must be named as handed over. An `erg` or `dat` argument that is a binding or a field path moves its source out of the caller (ADR-0124), so the call site is the only place where the reader sees that the caller gives the value up. A scalar is a value that is copied (ADR-0126) and a fresh owned value belongs to nobody else (ADR-0129), so nothing leaves the caller and the role adds no information. For a parameter of generic type the argument's own type decides. The fix inserts the role the parameter declares, which is the role the compiler already executed, so it is `safe` and the meaning of the program does not change. The explicit receiver form `verb(self: x)` is an ordinary argument and follows the rule.

Until ADR-0134, a receiver written as `x.verb()` was exempt from REQ-OWN-0078, because the form has no place for a role. The exemption ended with ADR-0134: the method spelling is rejected with `E1152`, and the receiver is an ordinary argument, `verb(self: dat x)`, that follows this rule. ADR-0134 moved these three tests to the explicit form: tests/semantic/roles.rs `resolves_dat_receivers_and_moves_the_receiver_owner`, tests/semantic/structs.rs `resolves_owned_dat_method_receivers_and_moves_the_receiver` and tests/structs_cli.rs `executes_direct_dat_method_dispatch`.

The AST keeps the parsed role and role span. Semantic analysis creates a
resolved argument view for validation and records whether each call argument
was explicit or inferred in the semantic model. Native lowering consumes the
resolved call contract and does not perform role inference itself.

### 2026-12-10: a view of a participant is not inferred (ADR-0151)

REQ-VIEW-0083 inferred an omitted `abs` for a readable `abs` binding of any
type, against REQ-OWN-0061, which never infers for buffers and aggregates. A
view of a buffer passed on to a local verb, `relay(b: b)`, compiled without its
role.

REQ-VIEW-0083 is changed: an omitted `abs` is inferred only for a readable
`abs` binding of a scalar type. A view of a participant writes its role
(REQ-OWN-0089).

A scalar needs no role at all now (REQ-COPY-0028), so the inference only records
the resolved role for a scalar view. The rule "Scalar `abs` calls compile with
the role omitted" of the acceptance evidence holds for every scalar argument,
not only for an `abs` binding.

### 2026-12-27: an inferred loan comes back changed (GitHub issue #385)

`ins` is the instrument: it is lent for the action and comes back changed. In
`verb go(ins k: Int) { bump(k: k); }` the analysis found that `k` takes part in
`bump` as `ins`. Code generation read the word at the argument, found none and
gave `bump` a copy, so the change was lost without a message.

[REQ-OWN-0133] A participant whose role `ins` was inferred comes back from the call as one whose role was written: what the callee did to it is what the caller sees.

The analysis writes the inferred `ins` into the program that it judged, marked as
inferred, and every later phase reads that program. The source keeps the call as
it was written, and the formatter and the editor read the source. An omitted
`abs` of a scalar stays omitted in the judged program too: a scalar is a value.

REQ-OWN-0061 speaks of the callee that a call reaches and not of its name. The
call of a role method, on a performed type, on a bound or on a `dynamic`
participant, never takes an inferred role, also where the unit declares a verb
of the same name.

## Source and tooling contract

- The formatter preserves explicit roles and preserves omitted roles as
  omitted; it does not invent source text for compiler-inferred roles.
- Semantic model consumers and LSP hover expose the resolved role and whether
  it was explicit or inferred.
- Diagnostics retain the original argument span. An explicit role is reported
  at its role span when available; an inferred role is reported at the
  argument expression span.
- [REQ-OWN-0064] Resolution is deterministic and depends only on the static signature,
  binding role, ownership state, access state, and expression shape.

## Rejected alternatives

- Inferring from the apparent type alone: types do not determine ownership.
- Inferring `erg` or `dat`: these roles can mutate or consume the caller.
- Inferring from mutable aggregates or buffers: field and cleanup state can
  make the ownership result non-unique.
- Performing inference during native lowering: semantic ownership must be
  complete before code generation.
- Rewriting the source AST: source spans and explicit syntax would be lost. The
  role is written into the judged program, which is no source (REQ-OWN-0133).

## Acceptance evidence

- Scalar `abs` calls compile with the role omitted.
- Exclusive `ins` calls compile with the role omitted and resume the owner.
- Unsafe, ambiguous, aggregate, buffer, resource, `erg`, and `dat` cases are
  rejected or require an explicit role.
- Branch joins, early returns, loops, and cleanup behavior remain unchanged.
- Formatter output is stable, LSP hover reports the resolved role, and repeated
  object and executable builds produce deterministic results.
