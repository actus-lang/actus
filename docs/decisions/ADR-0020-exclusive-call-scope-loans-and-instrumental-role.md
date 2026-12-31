# ADR-0020: Exclusive Call-Scope Loans and the Instrumental Role

- Status: Accepted
- Date: 2026-09-26
- Scope: `ins` parameters, explicit call-site loans, and access transitions

## Implementation status

Gates 0 through 6 are implemented and verified in the reference compiler.
The semantic model records deterministic loan identifiers, snapshots access
state across `case` branches, and restores each call-scoped loan before the
caller continues. Native lowering reuses the ordinary parameter ABI; no loan
object, wrapper, or allocation is emitted. Cleanup planning excludes `ins`
parameters because they never become owners.

## Context

Actus distinguishes ownership transfer (`dat`), immutable inspection (`abs`),
and exclusive ownership (`erg`). Some operations need temporary exclusive
mutation without transferring ownership. Encoding that operation as a `dat`
move forces a helper to consume and return a resource even when the resource
must remain in the caller.

Actus also requires ownership effects to be visible at the call site. A reader
must identify a mutation boundary without opening the callee declaration.

## Decision

Actus introduces the `ins` (instrumental) role for an exclusive, temporary,
call-scoped loan. An `ins` loan grants the callee exclusive mutation access to
an existing owner without transferring ownership.

The declaration form is:

```actus
verb append_timestamp(ins buf: Buffer) {
    buf.append(get_time());
}
```

The call-site form is explicit and uses the existing named-argument shape:

```actus
append_timestamp(buf: ins my_buf);
```

The role before the argument expression is mandatory.

Superseded in part by ADR-0060: the compiler infers an omitted `abs` or `ins`
role where ADR-0060 allows it; `erg` and `dat` are always written. ADR-0060 REQ-OWN-0078 states which `erg` and `dat` arguments must carry the role.

[REQ-VIEW-0048] The compiler verifies that the call-site role and the declared
parameter role agree.

The role is not an ordinary expression and cannot be stored as a value.

## Access-state model

Ownership and access remain separate dimensions:

```text
Ownership: Active | PartiallyMoved | Moved | Dropped
Access:    Mutable | Frozen | Suspended { loan_id }
```

An `ins` call performs this transition:

```text
Active + Mutable
        |
        | call(buffer: ins owner)
        v
Active + Suspended { loan_id }
        |
        | call returns
        v
Active + Mutable
```

[REQ-VIEW-0049] `Suspended` means that the original binding cannot be read,
written, moved, dropped, or borrowed while the exclusive loan is active. The
resource remains owned by the caller throughout the transition.

[REQ-VIEW-0050] Each loan receives a deterministic identifier.

Diagnostics use that identifier, the source span, and the callee parameter when
reporting a conflict.

## Loan forwarding and nested helper calls

[REQ-VIEW-0051] An active `ins` loan may be forwarded to a helper call. This is
sequential reborrowing, not a second simultaneous access:

```actus
verb write_header(ins buf: Buffer) {
    buf.append(1);
}

verb parse_and_mutate(ins buf: Buffer) {
    write_header(buf: ins buf);
    buf.append(2);
}
```

[REQ-VIEW-0052] During the nested call, the outer binding is suspended for the
inner call. When the inner call returns, the outer function regains exclusive
access.

[REQ-OWN-0053] The compiler must not treat forwarding as ownership transfer or
create two parallel owners.

[REQ-VIEW-0053] The following forms remain invalid because one call creates
overlapping loans from the same root resource:

```actus
bad_verb(target: ins buffer, second: ins buffer);
bad_verb2(target: ins buffer, view: abs buffer);
```

The rule is about simultaneous aliasing within one call, not sequential helper
composition.

## Valid loan sources and restrictions

[REQ-VIEW-0054] An `ins` argument must resolve to an active `erg` or `dat`
owner, or to a field whose ownership rules explicitly permit an exclusive field
loan. The following sources are rejected:

- an `abs` binding;
- a frozen owner with a live immutable view;
- a suspended owner;
- a moved or dropped binding;
- an expression with more than one possible root owner.

[REQ-VIEW-0090] `ins` is valid for verb parameters and call-site argument
annotations. It is not a local declaration role, struct-field role, `case` mode, or dynamic role.

## Compiler obligations

[REQ-VIEW-0055] The semantic analyzer must:

1. validate the declared and call-site roles;
2. resolve the argument's root binding;
3. reject existing frozen, suspended, moved, or dropped access;
4. reject overlapping loans in the same call;
5. create one loan record;
6. enter `Suspended { loan_id }` for the call duration;
7. restore `Active + Mutable` after the call;
8. close the loan exactly once on every analyzed exit path.

The native backend does not infer these rules. `ins` uses the existing native
representation of the parameter type; the role is a compile-time capability,
not a runtime allocation or hidden wrapper.

## Diagnostics

Implementations must provide stable diagnostics for role mismatch, borrowing
an `abs` value as `ins`, using a suspended owner, duplicate loans from one root
resource, simultaneous `ins` and `abs` access, and use after an invalid or
completed loan. Diagnostics should identify the owner, conflicting loan,
callee, parameter, and source span when available.

## Invariants

- [REQ-OWN-0054] An `ins` loan never transfers ownership.
- [REQ-VIEW-0056] An `ins` loan cannot escape its call boundary. The loan is
  judged the same way written alone and as the value of an arm of an `if` or a
  `case`, at any depth and in a block arm or an expression arm: the value of
  such a conditional is the loan on that path, so a `return`, an `erg`
  binding, an assignment to an owner, an owning field and an owned payload
  reject the conditional with the `E1082` of the loan itself (BUG-0287,
  GitHub issue #228). The participant stays lent: the caller still owns it and
  releases it, so a second owner made from an arm would release it twice. A
  scalar is a value and is copied (REQ-COPY-0031).
- A suspended owner has no readable, writable, movable, droppable, or borrowable access.
- Sequential loan forwarding is valid and restores the outer loan after the helper returns.
- One root resource cannot receive overlapping loans in one call.
- Every loan has exactly one start and one end.
- A completed call restores the owner to its prior live ownership state and mutable access.
- The backend never repairs or weakens a semantic loan decision.

## Deferred scope

This decision does not define returned `abs` views, source provenance, or
caller-scope borrow propagation. Those rules are specified separately in
ADR-0021. It also does not define shared ownership, reentrant mutation, or
escaping mutable views.

## Writes in the arguments of the lending call

[REQ-VIEW-0046] While the arguments of a call that lends a binding or a
field path with `ins` are evaluated, no argument of that call may assign to
it, mutate it, move it, drop it or lend it again with `ins`, whatever the
argument order. An assignment, a mutation, a drop or a second loan is E1065
(`ExclusiveLoanAlias`); a move leaves nothing to lend, so the loan itself is
E1016.

A read that ends before the call, such as a scalar read or a view that ends
inside the argument, stays accepted, and so does a write to a field path
that the loan does not cover. Bug #144 accepted a write in another argument
because the loan started only after every argument had been analysed.

### 2026-12-08: a participant is not observed and handed over in one call (bug #210)

A call is one action. An `abs` argument names a participant the verb only
observes: it stays with its owner, unchanged, for the whole action. An `erg`
or `dat` argument names a participant the verb receives: it leaves its owner
when the action starts, and the verb may release it before the action ends.
When both arguments name the same participant, the verb holds a view of a
value that it also owns, and it can release that value while the view is
still read; the native C view of a `Path` (ADR-0040) is the same case at the
ABI. Before this change the call was accepted and read freed memory. A
participant has one role in one action, as a noun has one case in one
sentence; the caller writes two calls, or a copy, to give it two.

- [REQ-VIEW-0097] In one call, an `abs` argument and an `erg` or `dat`
  argument may not name the same binding or overlapping field paths of it,
  whatever the argument order. The call is rejected with E1065
  (`ObservedAndHandedOver`), which names the participant and the role that
  hands it over. Disjoint field paths and scalars, which are values
  (ADR-0126), do not conflict, and the existing E1065, E1005 and E1016 cases
  of this ADR are unchanged.

### 2026-12-27: a place that an argument hands over is not observed (GitHub issue #387)

The participant can leave inside an argument: `see(b: abs page.text, n: eat(b: dat
page.text))` hands `page.text` over to `eat` before `see` acts. For a whole
binding this was `E1016`. For a field it was accepted, because the owner of the
field was still there, and `see` read a buffer that `eat` had released.

- [REQ-OWN-0131] An action takes its participants when it acts, after its last
  argument. A place that an argument observes with `abs` or lends with `ins` is
  held then: neither it, nor a value that it is a part of, nor a part of it was
  handed over while the arguments were evaluated. The call is rejected with
  `E1016` otherwise, at any depth of the fields and of the argument that hands
  the place over, for a verb, a role method, a call through a bound or `dynamic`
  and an action of the language alike. A comparison is judged so too: `a ==
  turn(side: dat a)` is `E1016` at `a`. A part of what a call lent is held as long
  as what the call was given: `line(page: abs p).text[eat(page: dat p)]` is
  `E1005`, as `p.text[eat(page: dat p)]` is. Another part of the owner may leave,
  and a scalar was read where it was written.

Where the argument that hands the place over is written first, the later argument
names a place that is gone, which is `E1005`. A field of a literal and a payload
that observe freeze the owner until the literal is whole, so what follows them
cannot hand it over (`E1011`, `E1035`).

### 2026-12-08: the whole of a binding overlaps each of its fields (bug #213)

A participant lent whole with `ins` is the owner and every field inside it.
REQ-VIEW-0053 and REQ-VIEW-0046 reject a second loan, a view or a write of the
same participant during the call, and a field of it is part of that
participant. The analyzer compared the empty path of the whole binding with a
field path as two disjoint fields, so `f(whole: ins p, seen: abs p.a)`, the
reverse order, `f(part: ins p.a, whole: abs p)`, and a write to `p.a` (or to the
whole `p` while `p.a` is lent) in another argument of the lending call were
accepted. The whole binding now overlaps every field path of it in both
checks; the rules themselves are unchanged. Two different fields still do not
overlap.

### 2026-12-11: an element is a part of its array

A place that is reached through an element was compared with other such places
alone, so `f(rows: ins p.rows, one: abs p.rows[0])` lent the array and observed
an element of it in one action, and the element could end while it was observed.
Of three arguments that name one participant only two were compared, so
`f(x: ins p.a, y: abs p.b, z: abs p.a)` was accepted. An element is a part of the
field that holds its array, and every two arguments of a call are compared: the
rules themselves (REQ-VIEW-0053, REQ-VIEW-0046, REQ-VIEW-0097) are unchanged. Which
element an index names is not known, so two elements of one array overlap, and
elements of two arrays do not.

A scalar that an `abs` argument names is read as a value before the action starts
(ADR-0126). It is no participant, so it overlaps no loan: `f(p: ins p, n: p.n)`.

## Consequences

Actus can express composable mutating helpers without ownership transfer or
lifetime annotations. Mutation remains visible in source, and the compiler can
model it with a bounded call transition rather than an escaping borrow graph.
The additional call-site annotation requires parser and AST support, but makes
the mutation contract locally inspectable.
