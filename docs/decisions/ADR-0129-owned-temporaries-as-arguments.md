# ADR-0129: Owned Temporaries as `erg` and `dat` Arguments

## Status

Accepted.

## Context

ADR-0124 makes a struct, an enum and a pack move on an `erg` or `dat`
argument, and ADR-0126 accepts any scalar expression, such as `a + 1`, as an
`erg` or `dat` argument because the value it produces belongs to nobody else.
An aggregate value that is produced right at the call is in the same position,
but the analyzer rejects it unless it is first bound to a name (bug #133):

| Call | Today |
| --- | --- |
| `take(p: erg P { x: 1, })` | E1016 |
| `take(p: erg make())`, where `make` returns a `P` | E1016 |
| `te(e: erg E.A(1))` | E1016 |
| `give(p: dat P { x: 1, })` | E1010, ``invalid dat argument `expression` `` |
| `erg q = P { x: 1, }; take(p: erg q);` | accepted |

The binding adds nothing: no other name holds the value, so there is nothing to
move out of and nothing to freeze. The message of the `dat` case does not even
name the construct.

## Decision

### A fresh owned value is accepted

[REQ-OWN-0038] An expression that produces a fresh owned value is accepted as
an `erg` or `dat` argument, exactly where a binding of that value would be
accepted. A fresh owned value is produced by:

- a struct or pack literal;
- an enum constructor, with or without a payload, including `Ok(...)` and
  `Err(...)`;
- an array literal;
- a buffer literal, `Buffer[2]`;
- a call whose result is owned, that is, a declared result without `abs`, of a
  verb and of a role method alike: `eat(p: dat again(self: abs s))`;
- `copy(value: abs x)`;
- any of these in parentheses.

[REQ-OWN-0039] The value moves into the callee, as a bound value moves on that
argument (ADR-0124). The caller keeps nothing of it and releases nothing; the
callee owns it and releases it at its own exits (ADR-0125).

[REQ-OWN-0138] What another argument does changes nothing about this one. In
`take(r: P { n: 1, }, m: if k > 5 { return 9; } else { k })` the value belongs to nobody
when the second argument is evaluated, so it needs no role, as without the `return`. If the
argument leaves, with `return`, `break`, `continue` or a `?` in an arm, the action does not
happen, and the way out releases what the statement had made, once. A part that a call observes,
as in `look(r: abs mk().p, m: ..)`, stays in its value: the statement holds the whole value of
`mk()`, whatever `p` is declared as, and the whole value ends, once, with its contract.

2026-12-27, on REQ-OWN-0138 (GitHub issue #399): the analysis binds such a value to a
binding of its own before the part that leaves, and it judged the read of that binding like
an owner that the program names. So the call was E1016 without a role word. A field of a
value that nobody holds, such as `mk().p`, had the same fault.

2026-12-27, on REQ-OWN-0138 (GitHub issue #407): for an `abs` parameter the analysis took the
part out of its value and held it alone. A value field cannot leave, so the call was E1010, and
an `erg` field left a value whose contract then never ran. The role of the argument is `abs`:
the action observes, and what it only observes is not taken from anyone.

2026-12-27, on REQ-OWN-0138 (GitHub issue #412): the binding of the statement also made the value
look like one that somebody holds, so a call that gives a view could observe it (REQ-OWN-0105).
`abs v = ref first(r: abs mk(), m: if k > 5 { return 9; } else { k });` was accepted, and it is
E1016 with `m: k`. The program names no owner of the value in either call, so nobody holds it when
the action has given its view. The same holds for a part, `mk().p`, and for `raw_slice`.

2026-12-27, on REQ-OWN-0138 (GitHub issue #413): an `abs` field and an `abs` payload observe as an
`abs` parameter does, so a later field changes nothing about them either. In
`F { p: mk().p, m: ask(n: k)?, }` the part was taken out of its value and the literal was E1010.
The part stays in its value, the statement holds the whole value of `mk()`, and the whole value ends
once, after the use of the struct or on the way out. Without a `?` behind it the whole value ends
where its part was read, once and with its contract. For a value field and an `erg` field the
part had been taken out there, so the contract of `mk()` never ran. Since 2026-12-28 a value whose
end acts is not observed that way at all: the struct outlives the statement that ends the value, and
the literal is E1160 with and without the `?` (REQ-VIEW-0127 in ADR-0046). What the literal rejects
without the `?` it rejects with it: a new owner of a resource in an `abs` field has no owner and is
E1160 (REQ-VIEW-0098 in ADR-0046).

2026-12-27, on REQ-OWN-0138 (GitHub issue #414): an index observes the array that it reads, so an
index that can leave takes nothing out of the value that the array is a part of. The array was taken
out first, and `ma().a[if k > 5 { return 9; } else { k }].n` was E1010 for a value field `a`. The
statement holds the whole value of `ma()`, and it ends once, after the statement or on the way out.
What the index rejects when it stays it rejects when it can leave, such as an `abs` binding of an
element of an array that owns something to release (REQ-VIEW-0127 in ADR-0046).

2026-12-27, on REQ-OWN-0038 (GitHub issue #406): the list had no buffer literal, and an argument
`Buffer[2]` was E1016 for `erg` and E1010 for `dat`. The literal makes a new buffer. No binding
holds it, so no participant loses it when the verb takes it over, which is what the rule asks.

The role stays written at the call, as every role is.

### An `if` or `case` argument is a follow-up

An `if` or `case` whose every branch value is a fresh owned value is a fresh
owned value too, but neither back end lowers an aggregate `if` or `case` in
argument position yet.

[REQ-OWN-0040] Until code generation supports it, such an argument stays
rejected as before, so no program that passes `check` fails in code
generation.

Binding the value first (`erg h = if ...;`) is accepted. ADR-0133 decides
the scalar conditional values.

### What stays rejected

[REQ-OWN-0041] A value that somebody else holds is still not a fresh owned
value:

- a view, such as `ref x`, an `abs` binding, or a call whose result is `abs`;
- a field, a payload or an array element read out of an owner, which keeps
  E1010 and its `copy(value: abs ...)` rule (ADR-0124);
- a name, which keeps the existing move rules;
- `ref x` given to an `erg` parameter, which was accepted by mistake because
  the check looked at the root binding of the view.

### Messages

[REQ-DIAG-0005] The E1010 message of a `dat` argument names the construct it
rejects, as other messages already do, instead of the word `expression`.

## Consequences

- Programs that bound an aggregate only to pass it on can pass it directly.
  No program that compiles today changes meaning.
- A temporary passed to `erg` or `dat` has no binding, so it has no ownership
  history (ADR-0128) in the caller.
- The catalog entries of E1016 and E1010 describe the accepted forms.

## Alternatives Considered

### Keep the binding and improve the message

Rejected. The binding makes no ownership visible that the role at the call
does not already show, and scalars are already accepted the other way.

### Accept every expression

Rejected. A view or an element read out of an owner is not owned by the
argument, so moving it would break ADR-0021 and ADR-0124.

## 2026-12-11: a fresh value may be observed

Bug: `area(of: abs Row { w: 2, h: 3, })` and `area(of: abs row())` were E1016. A
fresh value is a participant like any other: the call that observes it is the
only place that knows it. It is Active while the verb observes it, nothing moves,
and it ends when the action ends, like the value of a call that a field is read
from (REQ-CLEAN-0040).

- [REQ-OWN-0105] A fresh owned value may take part as `abs`, with its role
  written. The verb that writes the call owns it, and it is released after the
  call, the last of several first. `ref` before the value or before a part of it changes nothing:
  `look(t: abs ref page().tag)` takes no part out, and the whole page ends after the call.
- A call that gives a view, or a value that holds one, observes no fresh value:
  what it gives would outlive the value. It stays E1016, also before an argument that leaves
  (REQ-OWN-0138).

A new buffer, `Buffer[4]`, is observed the same way.

- [REQ-OWN-0140] `buffer_length` and `crc32` observe a buffer as a verb with an `abs`
  parameter does, with the role written. The buffer may be new, as in `buffer_length(buffer: abs Buffer[3])`, or a
  part of a new value, as in `crc32(buffer: abs rows()[1].b, start: 0, end: 2)`. The buffer, or
  the whole value that it is a part of, is active during the action and ends after it. (Added
  2026-12-28, GitHub issue #421: both asked for a place that a participant holds, `E1021`, but took such a buffer
  when a later part of the statement could leave.)
