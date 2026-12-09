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

[REQ-OWN-0049] An assignment to a binding whose value was moved or dropped
stores the new value and makes the binding a live owner again. It is accepted
exactly where an assignment to that binding would be accepted if it were
live: the binding must be assignable today (not `abs`, not `ins`, not a
constant), and the value must have the binding's type.

[REQ-CLEAN-0055] Such an assignment releases nothing, because the old value
was already released by its new owner or by `drop`. The new value is
released once, like any value of an owner: by the next assignment, a move, a
`drop` or the exit of the binding's scope (ADR-0125).

### Branches and loops

[REQ-OWN-0050] A binding that is moved or dropped on some paths into a join
and live on others is still rejected at the join (E1061), before any later
assignment, because the release of the old value would then depend on the
path taken at run time and Actus keeps no drop flag (ADR-0125). An
assignment on each path that moved or dropped the binding makes the paths
agree, and the join accepts it.

A loop body that moves a binding and assigns it again before the end of the
iteration leaves it live on the back edge, so the loop is accepted and every
iteration releases at most the value it received.

### What stays rejected

[REQ-VIEW-0047] An assignment to a binding that a live view freezes is still
rejected (E1011), and one to a binding or field path that a call lends with
`ins` is rejected by REQ-VIEW-0046 (E1065). A binding can be frozen or lent
only while it is live, so the moved or dropped state never makes such an
assignment valid.

A read of a moved or dropped binding, and a second `drop`, keep E1005, E1006
and E1007.

A whole assignment to a binding of which only some fields were moved is not
part of this decision and keeps its current rule.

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
