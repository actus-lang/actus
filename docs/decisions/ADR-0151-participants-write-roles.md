# ADR-0151: A Participant Writes Its Role, a Value Does Not

- Status: Accepted
- Date: 2026-12-10
- Scope: the role written for an argument at the call of a verb, a role method
  and an intrinsic; scalar arguments; string literals given to an `abs`
  parameter; ADR-0060 inference for views; the fixes of `E1016` and `E1021`
- Related: ADR-0020, ADR-0060, ADR-0084, ADR-0126, ADR-0134

## Context

A call is an action. Every participant of the action has a role, the verb
declares it, and the call writes it again, the way a case ending marks a noun
(AGENTS.md, "The ergative model is the reference for language decisions"). A
scalar is not a participant. It is a value (ADR-0126): it has no ownership
state, every read copies its machine word, and the caller's binding is the same
after `abs`, `erg` and `dat` (REQ-COPY-0019).

Before this decision, user verbs and intrinsics applied opposite rules:

- **A user verb asked a scalar for its role.** For `verb n(abs value: Int)`:
  - `n(value: v)` and `n(value: 5)` were `E1016`, and `n(value: abs 5)` was
    accepted;
  - `n(value: erg v)` and `n(value: dat 5)` were `E1016`, although each of
    them only reads the value;
  - for `verb s(abs text: String)`, `s(text: "lit")` and `s(text: abs "lit")`
    were both `E1016`.
- **An intrinsic did not ask a participant for its role.** These were all
  accepted: `buffer_length(buffer: data)`, `append(handle: data, byte: 1u8)`
  and `println(string: t)`. REQ-OWN-0088 checked only a role that was written.
- **A view passed on did not write its role either.** For any callee, a view
  (`abs` binding) given to an `abs` parameter needed no role: `inspect(view)`
  for an `extern "C"` verb, a `dynamic` parameter, an imported verb. For a
  static call of a local verb, ADR-0060 inferred it, although REQ-OWN-0061
  says inference never applies to buffers and aggregates.

So a reader of a call could not tell from the call which arguments take part in
the action and which are only values.

## The model

Take `append(handle: ins data, byte: 1u8)`:

- **`data` is a participant.** Before the action it is active with its owner.
  The action is lent it (`ins`), changes it in place, and returns it. After
  the action it is active with its owner again, one byte longer. The role says
  what happens to it, so the call writes it.
- **`1u8` is a value.** The action reads it. Nothing in the caller changes
  before or after. A role would describe a state change that does not exist.

Take `n(value: v)` with `verb n(abs value: Int)`:

- `v` is a scalar binding. The action reads its word; `v` is active and
  unchanged before and after.
- Written `abs`, `erg` or `dat`, the call still only reads the word
  (REQ-COPY-0018): the callee gets a value of its own or a read-only value, and
  the caller's `v` stays usable.
- None of the three changes the state of a participant, so none is wrong and
  none is needed.
- `ins` is different. It asks the action to update the caller's binding in
  place, so for a scalar it stays a role and stays written.

Take `buffer_length(buffer: data)` and `observe(bytes: view)`:

- `data` and the view of it are participants. The action observes them. Before
  and after, `data` is active with its owner, and the view keeps it frozen.
- The case ending `abs` tells the reader that the action neither takes nor
  changes them. An intrinsic is an action like a verb (ADR-0134), so it
  speaks the same grammar.

A string literal is a value nobody owns. Given to a parameter that only
observes a `String`, nothing of the caller takes part, so it needs no role.
Given to `erg`, `dat` or `ins`, the action would own or change a value that
has no owner; those rules are not changed here. (ADR-0156 finished the thought: no
`String` has an owner, so every one of them is a value, in a binding too.)

## Decision

[REQ-OWN-0089] An argument that is a participant writes its role at the call of
a verb or a role method. A participant is a binding, or a field or element
place of one, whose type is neither a scalar nor `String` (ADR-0156) and which is not a fresh
owned value (ADR-0129): an owner, a view, a loan, a `Buffer`, a struct, an enum
or an array. Written without a role, it is rejected with `E1016`. This
includes a view passed on to an `abs` parameter, for every callee (local,
imported, `extern`, `dynamic`, positional), and an element place such as
`packets[0]`. An argument to an `erg` or `dat` parameter keeps the order of
REQ-OWN-0078: the move is checked first.

[REQ-OWN-0090] The same holds at the call of an intrinsic:

- `buffer:` of `buffer_length`, `crc32`, `crc32_matches` and
  `validate_fixed_frame`, and `value:` of `copy` for a non-scalar, write
  `abs`;
- `handle:` of `append` writes `ins`;
- a `Buffer` binding given to `print`, `eprint`, `println` or `eprintln` with the
  label `buffer:` or `value:` writes `abs`. A `String` needs no role there since
  ADR-0156.

The missing role is reported after the argument itself is analysed, so a use
after a move or a drop keeps its own error. An unlabelled console value is
`E1021` first; its fix names the label and the role. The calls the compiler
generates for a `serialize` declaration write the roles too.

[REQ-OWN-0091] The type of the argument decides whether it is a participant,
also for a parameter of generic type. `observe_any[Int](item: n)` gives a
scalar and needs no role. An argument whose type is a type parameter `T` is
not known to be a scalar, so it is a participant and writes its role, as
REQ-OWN-0037 treats a `T` as a resource.

[REQ-COPY-0032] A type parameter with the bound `Numeric` is the type of a value.
Only a number can be given for it (REQ-TYPE-0042), so what has this type takes
no part in the action as a participant, whatever the number: it is read,
returned, bound, copied, stored and given to a verb like a scalar, without a
role, also out of an `abs` or `ins` participant, a field, an element or a
payload. Like a scalar it has no view (`E1147`), and `ins` stays a written role
(REQ-COPY-0029). Other bounds beside `Numeric` change nothing. A type parameter
without it stays a participant (REQ-OWN-0091), because a role can be performed
by a type that owns a resource.

[REQ-COPY-0028] A scalar argument needs no role for a parameter declared `abs`,
`erg` or `dat`, at the call of a verb, a role method and an intrinsic alike.
This covers a scalar binding (owner, view or loan), a field or element of one,
a literal, an operator expression and a call that returns a scalar. If a role
is written, `abs`, `erg` and `dat` are all reads of the value and are
accepted, whatever of the three the parameter declares. `copy` of a scalar
needs no `abs`.

[REQ-COPY-0029] `ins` stays a written role for a scalar:

- a parameter declared `ins` takes `ins` written on a binding (or inferred for
  an `ins` binding, REQ-VIEW-0084);
- written without a role, the argument is `E1016`;
- `ins` written on a scalar argument to a parameter that is not `ins` is
  `E1016`.

[REQ-COPY-0030] A string literal given to a parameter declared `abs String`
needs no role, and `abs` written for it is accepted. Since ADR-0156 the same holds
for every `String`, and for `erg` and `dat` too (REQ-COPY-0034).

[REQ-DIAG-0028] The fixes speak the role. For a participant given without a
role, the fix of `E1016` writes the declared role and is `safe`, because the
action already executed that role: `abs` for an `abs` parameter of a verb and
for an observing intrinsic, `ins` for `append`. For a `String` (which may be written
with `abs`, as the guides do) or a `Buffer`,
the message and the fix of `E1021` write the labelled call with `abs` (for
example ``write `println(string: abs x)` ``).

ADR-0060 changes with this decision. REQ-VIEW-0083 infers an omitted `abs`
only for a view of a scalar, which REQ-COPY-0028 accepts anyway. The code now
agrees with REQ-OWN-0061: a view of a participant is never inferred.

## What changes for programs

Newly accepted, all reads of a value:

- `n(value: v)`, `n(value: 5)`, `n(value: v + 1)`, `n(value: p.size)` for
  `abs value: Int`;
- `n(value: erg v)` and `n(value: dat 5)`;
- `e(value: abs v)` for `erg value: Int`, and `d(value: abs v)` for
  `dat value: Int`;
- a scalar view or loan read for another verb;
- `s(text: "lit")` and `s(text: abs "lit")` for `abs text: String`;
- `observe_any[Int](item: n)`;
- `copy(value: n)`, `copy(value: erg n)` and `copy(value: n + 1)` for a scalar;
- `verb get[T: Numeric](abs b: Cell[T]) -> T { return b.v; }` and every other
  read of a `T: Numeric` as a value (2026-12-11, REQ-COPY-0032).

Newly rejected with `E1016`, each fixed by writing the role:

- an intrinsic's buffer, handle or console text given as a binding without
  `abs` or `ins`;
- a view of a participant passed on without `abs`;
- an element place of a participant without its role.

Newly rejected with `E1147` (2026-12-11, REQ-COPY-0032): a view of a `T: Numeric`, such as
`Option[abs T]`, an `abs` field of type `T`, and a `V[T]` of `struct V[T] { abs x: T, }`.
A `V[Int]` is rejected as well (REQ-VIEW-0016): it was accepted, and read a
place that had ended. A verb declared `-> abs T` is `E1066` for a `T: Numeric`.

The standard library, the examples, the documentation and the tests are
migrated in the same change. Every migrated site only adds the role and is
accepted by the compiler before this decision.

## Alternatives considered

### Keep the role mandatory for every argument

Rejected. It writes a role for a value that is not a participant. Worse, it
accepted `abs 5` but rejected `dat 5`, both pure reads, so the written role
described nothing a reader could check.

### Let a view passed on to `abs` keep needing no role

Rejected. A view is a participant: it keeps its source frozen while it lives.
The call must say that it is observed and not taken. Keeping the exception
would also keep the difference between a verb and an intrinsic that this
decision removes.

### Infer the roles of intrinsics

Rejected. ADR-0060 never infers across a callee the program does not define,
and an intrinsic is such a callee. Writing the role costs one word and makes the
call read like every other call.

## Comparison

Rust marks a borrow with `&` and `&mut` on the expression, also for a scalar
that is copied. Actus writes the role on the participant at the call and
writes nothing for a value. The model decides; the comparison changes nothing
here.
