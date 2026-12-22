# ADR-0132: Assignment Revives a Moved or Dropped Binding

## Status

Accepted.

## Context

An assignment gives an owner a new value. ADR-0016 says that it releases the
value the owner held, unless the assigned expression consumed it, and makes
the owner live again; ADR-0125 says that a field whose value was moved out
releases nothing when it is assigned and is owned again. The analyzer does
both for a field and for `b = grow(b: dat b)`, where the assigned expression
itself takes the old value.

A whole binding whose value was moved or dropped by an earlier statement is
treated differently:

| Program | Today |
| --- | --- |
| `sink(x: dat c.b); c.b = Buffer[4];` | accepted, `c.b` is owned again |
| `b = grow(b: dat b);` | accepted, `b` is live again |
| `erg r = take(b: dat b); b = Buffer[2];` | E1005, use of moved binding |
| `drop(b); b = Buffer[2];` | E1006, use of dropped binding |

The assignment does not use the old value. There is nothing to release and
nothing to read, so the rejection protects nothing, and a binding cannot be
reused after its value was handed on, although its field can.

ADR-0046 also said that an assignment must not turn a frozen, suspended,
moved or dropped value into an active owner. For a moved or dropped value
that contradicts ADR-0016 and ADR-0125.

## Decision

An assignment to a binding whose value was moved or dropped is accepted and
makes the binding a live owner again, as an assignment to a moved-out field
already does.

### Which assignments

[REQ-OWN-0049] An assignment to a binding whose value was moved, moved in part
(2026-12-09, below) or dropped stores the new value and makes the binding a
whole, live owner again. It is accepted exactly where an assignment to that
binding would be accepted if it were live: the binding must be assignable today (not `abs`, not `ins`, not a
constant), and the value must have the binding's type.

[REQ-CLEAN-0055] Such an assignment to a moved or dropped binding releases
nothing, because the old value was already released by its new owner or by
`drop` (a binding moved in part: REQ-CLEAN-0085). The new value is
released once, like any value of an owner: by the next assignment, a move, a
`drop` or the exit of the binding's scope (ADR-0125).

### Branches and loops

[REQ-OWN-0050] A binding that is moved or dropped on some paths into a join
and live on others never reaches a later assignment in two states, because
the release of the old value would then depend on the path taken at run time
and Actus keeps no drop flag (ADR-0125). At the join of the paths that leave
a loop it is rejected (E1061), before any later assignment. At the join of
the arms of an `if` or a `case` the arms that still hold it release it where
they end (ADR-0153, REQ-OWN-0111), so the binding holds no value on any path
and a later assignment gives it one. An assignment on each path that moved or
dropped the binding makes the paths agree, and the join accepts it.

A loop body that moves a binding and assigns it again before the end of the
iteration leaves it live on the back edge, so the loop is accepted and every
iteration releases at most the value it received.

[REQ-OWN-0104] Where a turn of a loop begins, a binding declared before the loop
is in one state: the one that it had where the loop was entered. A binding that
is moved or dropped there, or moved in part, and that a turn gives a value
which it still has where the turn ends, would hold nothing in the first turn and
a value in every other, and only a flag could tell whether the assignment has a
value to release. It is the same `E1061`. The turn hands the value on or ends it,
or the binding gets its value before the loop. A turn that leaves the loop with
`break` or `return` may keep the value, and a statement after a `break`, a
`continue` or a `return`, which no path reaches, ends no turn.

A `for` loop may run no turn, so after one without a `break` every binding is as
it was where the loop was entered (REQ-OWN-0014), also when its body always
leaves.

### What stays rejected

[REQ-VIEW-0047] An assignment to a binding that a live view freezes is still
rejected (E1011), and one to a binding or field path that a call lends with
`ins` is rejected by REQ-VIEW-0046 (E1065). A binding can be frozen or lent
only while it is live, so the moved or dropped state never makes such an
assignment valid.

A read of a moved or dropped binding, and a second `drop`, keep E1005, E1006
and E1007.

A whole assignment to a binding of which only some fields were moved was not
part of this decision at first; it is accepted since 2026-12-09 (below).

## 2026-12-09: the diagnostic of a loop that assigns before it moves (bug #246)

```actus
for erg i in 0 .. 3 {
    x = P { a: i + 10, };
    y = x;
}
```

`x` takes part in each iteration twice: it receives a new value, then it is
handed over to `y`. No iteration reads `x` while it is moved, because each one
gives it a value first. The loop is still rejected under REQ-OWN-0050: `x` is
still owned when the loop is entered and moved at the end of every iteration,
so the loop head and the code after the loop are a join of two paths that
disagree. The first assignment has an old value to release and the later ones
do not, and after the loop `x` is owned only if the body never ran. Telling the
two apart needs a run-time flag, which ADR-0125 rules out.

The rejection was reported as `E1005` "use of binding `x` moved in a previous
loop iteration", which names a use that never happens. A binding that the body
assigns whole, with a value that does not name it, in a top-level statement
before any other statement names it, is now reported as that join: `E1061`
"this loop leaves `x` in different states: still owned when the loop is
entered, moved at the end of an iteration, so its state after the loop depends
on how many iterations run and is not known from the text; give `x` a new value
later in the body, after it is moved, or declare it inside the loop", at the
move. A body that reads `x` first, assigns it only inside a branch or assigns
it from itself keeps `E1005` with its message, since the next iteration does
use the moved value. No program changes from accepted to rejected or back;
only the code and the message of these rejected loops change.

## Consequences

- `take(b: dat b); b = Buffer[2];` and `drop(b); b = Buffer[2];` compile,
  and the binding is used again.
- ADR-0046 points here for assignments to a moved, dropped, frozen or
  suspended value. REQ-OWN-0026 no longer requires a live destination.
- Native tests on both back ends, with valgrind where it is installed, show
  that each value is released once after a move, after a `drop` and in a
  loop.

## Alternatives Considered

### Keep rejecting the assignment

Rejected. It treats a write as a read, protects nothing, and differs from
the rule for fields and for `b = grow(b: dat b)`.

### Accept the assignment after a disagreeing join

Rejected. The old value would be released on some paths only, which needs a
run-time flag that ADR-0125 rules out.

## 2026-12-09: an assignment makes a partly moved owner whole (bug #251)

This ADR left "a whole assignment to a binding of which only some fields were
moved" out. It stayed rejected with `E1005`, so a swap of `erg` fields that a
literal of the owner accepts (`x = P { p: x.q, q: x.p, };`, ADR-0046) was
rejected when it was written in steps:

```actus
erg a = x.q;
erg b = x.p;
x = P { p: a, q: b, };
```

The participants are the same as in the literal. `x` is the `erg` owner and
the destination of the assignment, `a` and `b` received the fields that were
handed on. The assignment reads nothing of `x`: it releases what `x` still
owns and stores the new value. Which fields `x` still owns is known from the
text, because every move of a field is written, so no run-time flag is
needed (ADR-0125, REQ-CLEAN-0024). This is what an assignment to a field of
which a part was moved out already does (REQ-CLEAN-0039).

REQ-OWN-0049 above now covers a binding whose value was moved in part: the
assignment stores the new value and makes the binding a whole, live owner
again, exactly where an assignment to that binding would be accepted if it
were live.

[REQ-CLEAN-0085] An assignment to a binding of which some fields were moved
out releases the fields it still owns, each once, without running the drop
contract of the binding's type, then stores the new value.

States, for `erg a = x.q; x = P { p: Buffer[3], q: a, };`:

```text
after erg a = x.q:        x = PartiallyMoved { q }   a = Active
after the assignment:     x = Active (the old x.p was released)   a = Moved
```

What stays rejected: a read of the whole owner while it is partly moved
(`E1005`), a view of it (`ref x.p` of a partly moved `x` is `E1005`), an
assignment while a view freezes it (REQ-VIEW-0047), and branches that leave
it partly moved on one path only (REQ-OWN-0050, `E1061`).

Newly accepted: `erg a = x.q; erg b = x.p; x = P { p: a, q: b, };`,
`erg a = x.q; x = P { p: Buffer[3], q: a, };`, the same with a nested field
moved (`erg a = y.h.q; y = H { .. };`), with a `dat` owner, and in a loop that
moves a field and assigns the owner in each iteration.
