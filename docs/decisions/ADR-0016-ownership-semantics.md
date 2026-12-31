# ADR-0016: Ownership and Access Semantics

## Status

Accepted. Phase 14 now implements and verifies the ownership/access state
model, case branch isolation, branch joins, nested partial moves, pattern
guards, and native guard branching. Later ownership extensions are specified
by ADR-0020 and ADR-0021.

## Context

Actus uses `erg`, `abs`, `dat`, and `ins` as its ownership vocabulary. Existing
ownership checking also needs to model temporary read-only access, partial
moves, pattern matching, control-flow exits, and deterministic cleanup.

A single state enum is not sufficient: `Frozen` describes an access/aliasing
condition, while `Moved` and `PartiallyMoved` describe ownership. These are
independent dimensions and must remain independent in the semantic model.

## Decision

### Ownership and access dimensions

Every tracked resource has two states:

```text
Ownership: Active | Moved | PartiallyMoved | Dropped
Access:    Mutable | Frozen
```

[REQ-OWN-0003] `Frozen` never replaces an ownership state.

[REQ-VIEW-0001] An active owner may temporarily become frozen while an `abs`
view is live, then return to mutable access when the lexical borrow scope ends.

[REQ-OWN-0004] A moved, partially moved, or dropped value cannot be made
mutable by changing its access state.

### Role behavior

- [REQ-OWN-0005] `erg` establishes or retains the active owner and may
  mutate it.
- [REQ-VIEW-0002] `abs` creates a temporary read-only view without
  transferring ownership.
- [REQ-OWN-0006] `dat` transfers ownership to exactly one destination; the
  source becomes `Moved` and receives no cleanup for the transferred resource.
- [REQ-VIEW-0003] `ins` creates an exclusive call-scope loan. The owner
  becomes `Suspended` during the call and returns to `Active + Mutable`
  afterward.

[REQ-VIEW-0004] An `erg` owner or a received `dat` value may create a
temporary `abs` view:

```text
Active + Mutable -> Active + Frozen -> Active + Mutable
```

This remains the rule for temporary `abs` access. Exclusive mutable borrowing
is specified separately by ADR-0020; advanced reborrowing chains and lifetime
polymorphism remain deferred.

### `case abs` lifecycle

[REQ-VIEW-0005] `case abs subject` performs a lexical inspection without
consuming `subject`. The subject must be readable and is temporarily frozen
for the case scope.

[REQ-VIEW-0006] Variant payload bindings are read-only `abs` bindings.

[REQ-OWN-0007] Every branch starts from the same subject snapshot, so a
branch-local ownership or access change cannot leak into another alternative.

[REQ-VIEW-0007] At the case boundary, temporary access is released and an
active owner returns to mutable access.

### `case dat` lifecycle

[REQ-OWN-0008] `case dat subject` consumes the subject before branch
evaluation. Moving the complete value marks it `Moved`; moving nested payload
fields records precise paths such as `inner.first` and marks the root
`PartiallyMoved`.

[REQ-OWN-0009] Overlapping paths are rejected.

[REQ-OWN-0010] Every branch starts from the same consumed snapshot and a join
is valid only when all reachable paths have compatible ownership and access
states.

[REQ-CLEAN-0001] Unmoved owned payloads are cleaned up in deterministic
reverse declaration order. An enum with a drop contract ends whole in the arm
(REQ-CLEAN-0107 in ADR-0027). Nested struct cleanup preserves the hierarchy and
skips exactly the paths already transferred, preventing leaks and double
drops.

### Pattern guards

[REQ-PARSE-0001] A guard has the form `Pattern if condition => body`.

[REQ-TYPE-0001] The condition of a guard must have type `Bool`.

[REQ-VIEW-0008] The condition may inspect bindings only through temporary
read-only access.

[REQ-OWN-0011] A guard only observes. A guard in which a participant held
outside it is handed over, released, assigned to or lent with `ins` is
rejected (`E1062`), wherever in the guard that is written. An owner that the
guard makes itself may be handed over, wherever in the guard that is written:
nobody outside the guard loses a participant, so it does not matter whether the
arm is taken. A participant is held outside the guard when its
binding was declared before the guard; the names that the pattern of the arm
binds are among them. The rule holds for the whole expression of the guard, at
any depth and in every position: an operand of an operator, the object of a
field read, an index, a cast, a length, an argument of a call or of a
constructor, and every statement of a block of a conditional value. It covers
every way in which the participant stops being held or is changed there:

- a `dat` or an `erg` argument;
- an owner placed into an owning field or into a payload of a value that the
  guard constructs, a part of an owner included;
- an owner that an arm of a conditional value (`if`, `case`) yields, which the
  value built from the conditional takes, also when the short form of the
  conditional (ADR-0153) would release it in the other arms;
- a `drop`, an owner bound to a new name, an owner that is the subject of a
  `case dat`, and a `return` that hands an owner over;
- an assignment to the binding, to a field or to an element of it, a compound
  assignment and a binding of a scalar included, and also when the guard gives
  the participant back before it ends. A scalar is a value and not a
  participant (ADR-0126), yet a binding held outside the guard keeps its
  value: the guard is the question whether the arm applies, and it leaves
  everything held outside it as it was;
- an `ins` loan of the binding, of a field or of an element of it, a binding
  of a scalar and a binding that the verb itself holds as `ins` included,
  whatever takes the loan: a verb, a role method, a method of a `perform`, a
  verb of a type parameter, or an intrinsic that takes its participant with
  `ins` (`append`, `place`). The loan ends with its call, but the verb that
  borrows the participant may change it.

The error says what the guard does to which participant: it hands it over,
releases it, assigns to it or lends it with `ins`.

What the guard makes itself is the guard's own: a fresh value, a value that it
constructs from fresh values and scalars, and a binding declared in a block of
a conditional value of the guard may be handed over, released, assigned to and
lent with `ins` inside the guard. Everything the guard made and still holds is released when
the guard has been evaluated, before an arm is chosen, whether the guard holds
or not.

The forms that REQ-VIEW-0008 rejects where they are written as the guard or
as an operand of its operators stay rejected there whatever they do: a call of
a verb that takes a participant with `ins`, or with `erg` or `dat` one that the
guard does not make, a struct literal, a constructor with a payload, an index, an
`if` and a `case`. The guard makes what a call that hands over an owner gives, a
struct literal, a constructor, and a part of one of these. What such a literal or
constructor takes is judged as everywhere below the forms of REQ-VIEW-0008. A number and a
`Bool` are values and no participants (ADR-0126): a call may hand them over by
value, wherever in the guard it is written. A parameter whose type is a type
parameter is judged by the type of its argument. A number that is lent with
`ins` may be changed by the call, so that stays rejected.

[REQ-OWN-0126] A guard answers with a `Bool`. A guard with a part that leaves
the verb or the loop on every path gives no answer and is `E1062` at that part.
A guard whose conditional leaves in one arm and yields in another answers on
the path that yields.

[REQ-OWN-0012] Guard evaluation is isolated from branch body state; a failed
guard rolls back its temporary access and continues with the next pattern
without consuming a resource.

Pattern guards do not silently create ambiguous ownership. They cannot move or
mutate resources while deciding whether a branch is applicable. REQ-VIEW-0008
covers this, with REQ-OWN-0011 for every hand-over, release, assignment and
`ins` loan.

### Exit and failure behavior

[REQ-OWN-0013] Every return, break, continue, branch join, and
error-propagation path must resolve its ownership state before leaving a
scope.

ADR-0153 says when the arms of an `if` or a `case` agree at their join: an
owner that some arms hand over and the others release is in one state
(REQ-OWN-0109), and an arm that still holds an owner that another arm ended
releases it where the arm ends (REQ-OWN-0111). Every other disagreement of the
arms, and every disagreement of the paths that leave a loop, is `E1061`
(REQ-OWN-0115).

[REQ-OWN-0097] A block leaves the verb or the loop that it stands in when one of
its statements does on every path: a `return`, a `break` or a `continue`, a
conditional whose every arm leaves, a block that leaves, and a `loop` that no
`break` ends. Nothing after it is reached from it, so it takes no part in a
branch join and hands no value to a conditional. An arm that does not leave
hands one to a conditional whose value is used; one that hands none, and an `if`
without an `else`, is `E1025`. The body of a verb that returns a value leaves; a
path that ends without a `return` is `E1028`.

Decided with the owner on 2026-12-22 (ADR-0152): a `return` hands a value to
the caller and names it, and a bare `return;` is not a statement of the
language. When a verb returns a value (REQ-OWN-0106), that a `return` names its
value (REQ-OWN-0108), and that a verb that returns nothing has no `return` and
ends at the end of its body (REQ-OWN-0107) are stated in ADR-0152.

[REQ-CLEAN-0002] Cleanup is emitted exactly once for each remaining owned
resource.

For future structured tasks, `act(process, dat payload)` follows this rule:

- successful spawn transfers ownership to the task handle;
- a spawn failure before acceptance leaves ownership with the caller;
- a runtime that accepts ownership must also accept responsibility for cleanup.

The selected behavior must be represented by the task API result rather than
left as an implicit runtime convention.

## Invariants

After the ownership gate is complete, the compiler must prove:

1. Every owner has exactly one ownership path.
2. Every move invalidates the source binding appropriately.
3. Partial moves produce a deterministic cleanup state.
4. Every control-flow exit resolves ownership.
5. [REQ-VIEW-0009] An `abs` view cannot outlive its owner.
6. Frozen access does not permanently consume an active owner.
7. A `dat` transfer has exactly one destination owner.
8. Cleanup occurs exactly once.
9. Failed operations do not create ambiguous ownership.
10. Unsafe code cannot bypass ownership without crossing an explicit `unsafe`
    boundary.

## Verification gate

The implementation gate is:

```text
Prerequisites -> Implemented Scope -> Verification -> Invariant -> Deferral
```

Verification must include transition-matrix tests, negative semantic tests,
nested pattern tests, partial-move tests, early-exit cleanup tests, temporary
`abs` tests, and task-transfer failure tests when task support is implemented.

The following remain explicitly deferred: mutable borrowing, reborrowing
chains, advanced lifetime polymorphism, and shared mutable ownership.

### Loop exits

[REQ-OWN-0014] The ownership state after a loop is the join of the states of
every path that leaves it: each `break` that targets it, and for a `for` loop
(range or array) also its normal exit, which holds the state at the loop
entry. A `loop` has no normal exit, only `break` and `return`.

[REQ-OWN-0015] A `break` belongs to its innermost loop, a `return` never
reaches the state after the loop, and a `continue` goes to the back edge.

[REQ-OWN-0016] Paths that leave a binding in different states are rejected
like the branches of an `if` (`E1061`), so a value moved before a `break` of a
`for` loop is rejected at the loop, because the normal exit keeps it.

### Branch scopes and conditional operands

[REQ-CLEAN-0003] Each branch block of an `if` is a scope of its own: an owner
declared in a branch is released where the branch ends, so a path that does
not run the branch never releases it.

[REQ-OWN-0017] The value of a branch or a `case` arm leaves it, so an owner
named as that value is moved out before the branch's own release.
When that value is itself an `if` or a `case`, each of its arms yields the
value by the same rule, at any depth and whichever place takes the value: an
arm is judged as the expression it yields is judged when it is written there
alone. A `case` that ended a branch of a bound `if` left the owner named in
its arm with the branch as well, and both released it (BUG-0287).
A conditional that stands as an operand yields its value to the place that
takes it, whatever statement holds that place: the condition of an `if` or of
an `else if`, the subject of a `case`, an index, an operand of an operator, an
argument, and a field or a payload of a value that an expression statement
builds. The discard of a statement (REQ-TYPE-0019) reaches only the arms of the
conditional that the statement itself is. A `case` in the condition of an `if`
statement did not move the owner that its arm named into the value built from
it, and the value and the verb both released it (BUG-0287).

[REQ-OWN-0018] The right operand of `&&` and `||` runs on one path only and is
checked like a branch: if it moves or drops an owner of a resource, the path
that skips it disagrees and the program is rejected (`E1061`). A `Result` that
a `?` in the right operand takes is such an owner when its payload or its
error holds a resource; any other is moved after the operator (ADR-0125).

[REQ-CLEAN-0004] Assigning a new value to an owner releases the value it held,
unless the assigned expression consumed it, and makes the owner live again.

The exits that release owners follow ADR-0125.

## 2026-12-09: a variant without a payload in a guard (bug #166)

A guard that compared a binding with a variant without a payload,
`Shape.Circle(r) if m == Mode.Idle => 1`, was rejected with `E1031`
"unknown field `Idle` on struct `<non-struct>`", and so was `Mode.Idle()`.
The rejection was left over from the time `Mode.Idle` was read as a field
access; the guard rules never forbade it.

The guard decides whether an arm applies, and its participants are the ones it
reads. `m` takes part as `abs`: it is observed for the moment of the test and
stays active. `Mode.Idle` is no participant at all: a constructor is not an
action and has no roles (ADR-0136), and a variant without a payload holds
nothing, so it names a value the way a literal does. Nothing is moved, frozen
or changed, so REQ-VIEW-0008 and REQ-OWN-0011 hold, and the comparison is
`Bool` (REQ-TYPE-0001) because `==` and `!=` compare payload-free enums. A
variant with a payload in a guard takes its payload over and stays `E1062`; a
guard that is only a variant, `_ if Mode.Idle`, is not `Bool` and is `E1063`.

Newly accepted: a guard that writes a variant without a payload, with or
without `()`, such as `Shape.Circle(r) if m == Mode.Idle => 1`,
`Shape.Circle(r) if m == Mode.Idle() => 1` and
`Shape.Circle(r) if m != Mode.Busy => 1`. A guard that compares a variant with
a value of another type, `Shape.Circle(r) if r == Shape.Dot`, stays rejected,
now with `E1025` instead of `E1031`. No program changes from accepted to
rejected.

## 2026-12-09: the pattern before a guard in the guide (bug #242)

The language guide showed `number if number > 0 => number`, a bare name as the
pattern of a guarded arm. That is not a pattern: the `Pattern` of
REQ-PARSE-0001 is a variant (with the names its payload binds), a literal or
`_`, as ADR-0013 lists them, and the parser rejects a bare name with `E0003`.
The guide now writes `_ if value > 0 => value`, where the guard reads the
subject itself, and `Option.Some(number) if number > 0 => number`, where it
reads the name the variant binds. Only the guide changes; the grammar and
every diagnostic are unchanged.

## 2026-12-22: a guard that hands a participant over (BUG-0287, issue #228)

REQ-OWN-0011 said that calls or expressions that could transfer ownership are
rejected in a guard, and the analysis enforced it with a list of the forms
written as the guard and as the operands of its operators. The list did not
look into the object of a field read, so
`1 if (Box2 { h: p, n: 1, }).n == 1 => ...` was accepted: the guard placed the
owner `p` into a value of its own, the value was released when the guard had
been evaluated, and because the states of the bindings are restored after a
guard (REQ-OWN-0012) the verb still held `p` and released it a second time.
The same hole took a `dat` argument (`same(h: dat p).id == 41`), an owner that
an arm of a conditional value yields, and every statement of a block of a
conditional value inside such a value: a `drop`, an assignment, a new binding
of the owner.

The argument from the model. A guard is not an action of the arm; it is the
question whether the arm applies, asked before any arm is chosen. Every
participant that the verb holds takes part in that question as `abs`: it is
observed for the moment of the test, it is active before the guard and active
after it, and it is the same value for the next guard and for the code behind
the `case`, because the guard may fail. A hand-over (`dat`), a new owner
(`erg`), a release or an assignment leaves the participant moved, dropped or
changed, which is no state a failed guard can leave behind. Restoring the
state after the guard, as REQ-OWN-0012 does for what the guard observed,
cannot undo such a step, because the program performs it when it runs. So the
step is rejected instead of being restored, and it is rejected where the
analysis makes it, not by the kind of expression that surrounds it: while a
guard is analysed, every change of the ownership of a binding declared before
the guard, and every assignment to one, is the fault of the guard. A value
that the guard makes itself has no holder outside the guard, so the guard is
its only owner and may end it.

Newly rejected, all with `E1062`: a guard that hands over, releases or
reassigns a participant held outside it inside the object of a field read or
inside any value or block below it. Before, such a guard was accepted and the
owner was released twice, or, when the hand-over stood in the right operand of
`&&` or `||` or in a conditional value that is a `dat` or an `abs` argument,
it was rejected with `E1061`, `E1010` or `E1016`. No program changes from
rejected to accepted, and a guard that only observes is judged as before.

### An `ins` loan in a guard

Decided with the owner on 2026-12-22. A call of a verb with an `ins` parameter
written as the guard or as an operand of its operators was rejected already
(REQ-VIEW-0008); the same call inside a value that the guard constructs, such
as `(Box2 { h: mk(n: touch(h: ins q)), n: 1, }).n == 1`, was accepted, and the
guard changed `q`.

The argument from the model. `ins` makes the participant the instrument of the
action: it is suspended in the caller for the call, the verb that borrows it
may change it in place, and it is given back active. Its ownership is the same
before and after, which is why the restore after the guard had nothing to
undo, but its value is not: the instrument that comes back is the changed one.
In a guard every participant held outside it takes part as `abs`, observed and
unchanged, because the guard may fail and the next guard, the arm and the code
behind the `case` must find what was there before. So a guard that lends such
a participant with `ins` is rejected, at any depth, whatever takes the loan,
for the whole participant, a field or an element of it. The rule is judged
where the analysis records the loan, as the hand-over is judged where the
ownership changes. A binding that a block of the guard declares is the guard's
own and may be lent there.

A number follows the same reason from the other side. A scalar is a value and
carries no role (ADR-0126), so an assignment to a number is no change of a
participant. The binding that holds the number is still held outside the
guard, and the guard leaves everything held outside it as it was: a guard that
assigns to such a binding, or lends it with `ins`, is rejected like one that
assigns to an owner.

The message. The forms that the list of REQ-VIEW-0008 rejects keep the general
text, which names the verb or the construct. A guard that the watch rejects
says what it does to which participant: ``this guard hands over `p`, which is
held outside it; a guard only observes: do it before the `case` or in the
arm``, with `releases`, `assigns to` or ``lends `p` with `ins` `` for the other
three.

Newly rejected, with `E1062`: a guard that lends a participant held outside it
with `ins` below the object of a field read, in an argument, an index, a
payload or a block of a conditional value, the intrinsics `append` and `place`
included. Before, such a guard was accepted and changed the participant, or,
when the loan stood in a conditional value that is a `dat` or an `abs`
argument, it was rejected with `E1010` or `E1016`. No other program changes.

### A guard that never answers

A guard is the question whether the arm applies. `3 if copy(value: abs (if b {
return true; } else { return false; })) => ...` never asks it: the verb has
ended before an arm is chosen, on every path. The bare `if` was rejected as a
guard already (REQ-VIEW-0008); the same `if` below a copy or in the object of a
field read was accepted and could not be built, because there is no value to
test. The participants of the `case` are left as the `return` leaves them, and
no arm behind the guard can be reached. This is now `E1062` at the conditional
that leaves (REQ-OWN-0126). A guard that leaves on some paths only, such as
`(P { value: if b { return false; } else { true }, }).value`, answers on the
others and stays accepted.

## Consequences

The model keeps Actus simpler than a general lifetime calculus while making
ownership and access states independently checkable. It supports deterministic
cleanup and embedded-oriented owner-centric mutation. APIs that require a
mutable view into a subrange must first demonstrate semantic pressure before
Actus adds another borrowing mechanism.
## 2026-12-09: a binding declared in a branch takes no part in the join (bug #78)

Bug #78 reported that a view declared inside a branch of an `if` or a `case`
was rejected by the join with `E1061`, so a view could not be written in a
conditional block. The join compared every binding it knew, and a view taken
in one branch left its owner frozen on that path only. Since ADR-0125 (PR
#156) each branch is a scope of its own (REQ-CLEAN-0003): the bindings it
declares end where it ends, and the join compares only the bindings declared
before the `if`. The bug is closed by that change; the rule was not written
down.

The participants make the argument. A view declared in a branch is a
participant of that branch only: it observes its owner in the role `abs`, the
owner is Active + Frozen while it lives, and its scope ends with the branch.
Before the join the owner is Active + Mutable again on every path, so the
paths agree. Nothing needs to be released for the view (REQ-CLEAN-0063), and a
fresh owner that an `abs` binding of the branch holds is released at the
branch's own exit (REQ-CLEAN-0082), so no exit list depends on the path and no
drop flag is needed (REQ-CLEAN-0024).

[REQ-OWN-0085] A binding declared in a branch of an `if`, an arm of a `case`
or the body of a loop ends with that block and takes no part in the join of
the paths; a view it holds ends there too, and the owner the view observed is
no longer frozen by it after the block. A branch that leaves with `return`,
`break` or `continue` takes no part in the join either (REQ-CLEAN-0025).

States, for `if c { abs v = ref a; ... } append(ins a, 1u8);`:

```text
before the if:              a = Active + Mutable
inside the branch:          a = Active + Frozen     v = abs, origin a
after the branch:           a = Active + Mutable    v ended with the branch
on the path that skips it:  a = Active + Mutable
```

What stays rejected: a change of the owner inside the branch while the view is
live (REQ-VIEW-0069, `E1009`, `E1011`), a holder declared before the `if` that
takes a view in a branch, which keeps the owner frozen after the join as long
as the holder lives (REQ-VIEW-0023), and an `abs` binding whose branches mix a
fresh owner and a view (REQ-VIEW-0094, `E1061`). No program changes its check
result.

### 2026-12-10: `?` hands over the participant it is written after (bug #281)

`erg page = r?;` is `case dat r { Result.Ok(v) => v, Result.Err(e) => return
Result.Err(e), }` written as one action. Both ways out take the payload of
`r`: on the `Ok` path the payload is what the statement goes on with, on the
`Err` path it leaves the verb with the verb's result. Nothing is left in `r`,
so `r` is active before the action and moved after it, as it is for `case dat`
(REQ-OWN-0008). It stayed active, and the payload was released by its new
owner and again by `r`.

- [REQ-OWN-0093] A binding or a field that a `?` is written after is handed
  over by the action: it moves as it does in `erg x = r;` and
  `erg x = s.r;`, for every type that moves there. What cannot be moved there
  is rejected with the same diagnostic: a participant that is only observed
  or lent, an element of an array, a frozen owner.

Newly rejected:

- a use of `r` or `s.r` after `r?` or `s.r?`, also when the payload is a
  scalar, because a `Result` moves (`E1005`);
- `r?` of an `abs` parameter or a field of one (`E1019`, `E1010`), of an `ins`
  parameter or a field of one (`E1082`), and of an array element (`E1010`).

No program of the repository used one of these forms.

## 2026-12-25: a guard that hands over a number (GitHub issue #360)

`K.V(x) if s(b: x) > 0`, with `verb s(erg b: Int) -> Int`, was rejected with
`E1062`, and the same call one level deeper, `(P { a: s(b: x), }).a > 0`, was
accepted. The call that is written as an operand of the guard was judged by the
roles in the signature of the verb and nothing else, so a number counted as a
participant there.

The argument from the model. A guard observes the participants that the verb
holds. A number or a `Bool` takes no part in an action: it is a value, the call
receives it and nobody holds less afterwards (ADR-0126). So the call asks
nothing of the guard that REQ-OWN-0011 forbids, and both places have one
answer. A participant that owns something is handed over by `erg` and `dat`
and stays rejected, and so does `ins`, which lends a place that the call may
change, a place of a number included.

Newly accepted: a call written as the guard or as an operand of it that hands
over numbers and `Bool` values by value, alone or beside participants that it
takes with `abs`. A call that writes its type arguments, `gen[Int](v: x)`, is
judged by the same rule; its roles were not read before, so `actus check`
accepted `gen[Own](v: make())` as a guard and the build rejected it with
`E1062`.
