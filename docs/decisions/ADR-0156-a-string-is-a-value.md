# ADR-0156: A `String` Is a Value

- Status: Accepted
- Date: 2027-01-01
- Scope: the type `String` in every role: bindings, assignments, fields, elements,
  payloads, arguments, returns and conditionals; `copy` and `meta copy`; views of a
  `String`; which parameters a returned view can come from
- Related: ADR-0021, ADR-0046, ADR-0126, ADR-0137, ADR-0146, ADR-0148, ADR-0151

## Context

The records gave two answers to the question what a `String` is. ADR-0146 and ADR-0151
called it a participant that has an owner. ADR-0046 called it a value that no owner
releases (REQ-OWN-0132, REQ-OWN-0135). The compiler followed the one answer in some
places and the other in the rest (GitHub issue #337). With `abs text: String`:

```text
erg own = text;                  E1019, as for an owner
erg own = "a"; own = text;       accepted, as for a number
return text;                     E1018
note.name = text;                accepted
erg t = s; use of s              E1005
t = s; use of s                  accepted
```

Of 29 forms that take a `String` out of a binding, a field or an element, 16 were judged
as for a struct and 13 as for an `Int`.

## The model

An owner is a participant that answers for something: it changes it, hands it over and ends
it. A view observes what an owner answers for, and keeps it frozen while it does. So the
question is what the owner of a `String` would answer for.

- **Nobody makes the text.** It is written in the source, and the program has it before its
  first action.
- **Nobody changes it.** No action of the language writes into a `String`. `text = "b";` gives
  the binding another text and leaves the first as it is.
- **Nobody ends it.** It is there as long as the program is. No path releases it, and
  REQ-OWN-0132 already said so.

So the state of such an owner says nothing. "Moved" would forbid to read a text that is as
readable as before, "frozen" would protect it from a change that no action can make, and the
end of the owner would end nothing. What is left is what ADR-0126 calls a value: a word that an
action reads. For a number the word is the number. For a `String` it is the address of the
text.

Text that the program makes while it runs is another thing. Somebody makes it, it can grow,
and it has to end. It has a type of its own with an owner, `Utf8Buffer` (ADR-0057). The type
says which of the two a name stands for, so no reader has to ask where a `String` came from.

The other answer, one owner for every `String`, was built and measured too. It closes the same
gaps, but a verb that observes a text could then put it into nothing: not into a field, a
payload or a result, and `copy` would not help, since there is no owner whose text could be
made twice. The rule would protect a text that needs no protection.

## Decision

- [REQ-COPY-0034] A `String` is a value. It has no ownership state, and every read copies the
  address of its text and leaves the place that was read as it was: a binding, an assignment,
  a field, an element, a payload, an argument, a `return`, and an arm of a conditional that
  stands in one of these places. What the records say of a scalar in a role holds for a
  `String` as well: `abs`, `erg` and `dat` read it and may be left out (REQ-COPY-0028), `ins`
  lends the place that holds it and is written (REQ-COPY-0029), and no owner releases it
  (REQ-CLEAN-0053).
- [REQ-COPY-0035] A `String` is a copy type. `copy(value: abs text)` is accepted and means the
  same as `text`, and a field, an element or a payload of the type `String` does not keep a
  declaration from being `meta copy`.
- [REQ-VIEW-0128] A `String` has no view. An `abs` field, an `abs` type argument, an `abs`
  payload and a dynamic object of a `String` are rejected with `E1147`, as they are for a
  scalar (REQ-VIEW-0015, REQ-VIEW-0016, REQ-VIEW-0019, REQ-TYPE-0049). `abs text: String`
  stays the way to declare a parameter that is only read.
- [REQ-VIEW-0129] A value is never the origin of a returned view, whatever its type: an `abs`
  parameter of any scalar type or of the type `String` does not count beside the one that the
  view comes from (REQ-VIEW-0060). Only `Int`, `Bool` and `String` were left out of the count,
  so `verb pick(abs n: u8, abs page: Page) -> abs Page` was `E1066`.
- [REQ-TYPE-0104] A `String` is no number. `size_of`, `align_of` and `Region` do not take it
  (`E1088`, REQ-TYPE-0048), a parameter with the bound `Numeric` does not stand for it, and no
  operator calculates with it.

### A text that a C function gives

A C function can be declared with the result `String`. What it returns is then a value like every
other `String`, so the declaration promises that the text is never changed or released while
the program runs. The compiler cannot check a promise about C code, and it could not check it
before this decision either: a `String` was never released, whoever held it. Text that C makes
and that has to end is not a `String`; how it is declared belongs to the work on C
interoperability (Phase 58).

## What changes for programs

Newly accepted:

- a second use of a `String` after `erg b = a;`, a field, a payload, an argument or a turn of a
  loop that took it (was `E1005`);
- an observed `String` as the value of an `erg` binding, a field, a payload, a `dat` or `erg`
  argument, a `return` and an arm (was `E1019`, `E1010`, `E1016` or `E1018`; for an arm this
  turns the decision on GitHub issue #295 round);
- a `String` argument without a role, where the parameter is not `ins` (was `E1016`);
- `copy` of a `String`, and `meta copy` on a declaration that holds one (was `E1021`, `E1146`);
- a returned view beside an `abs` parameter of a number type other than `Int` (was `E1066`).

Newly rejected, each repaired by removing the word `abs`:

- `struct Title { abs text: String, }`, `Option[abs String]`, `Array[abs String, 2]` and
  `V(abs String)`, and a generic declaration that holds `abs T` with `String` for `T`
  (`E1147`);
- a dynamic object of a `String` (`E1147`). Call the method with the `String`, or through a
  bound `T: Role`.

Runs otherwise: a `String` is read where it is written, before a later part of the statement
acts (REQ-CG-0038). A participant waits for the action (REQ-CG-0039), so this call observed what
`set` left and printed `new`. It prints `old`, as the same call with an `Int` does:

```actus
verb set(ins t: String) -> String { t = "new"; return "set"; }
verb pair(abs a: String, erg b: String) { println(string: abs a); }
verb main() -> Int {
    erg own = "old";
    pair(a: abs own, b: set(t: ins own));
    return 0;
}
```

Another code: an argument of the type `String` for a parameter of another type is `E1025`, which
names both types. It was `E1016`, which spoke of a role that was not the mistake.

## Consequences

- The special cases for `String` beside the scalars are gone. One question, whether a type is
  the type of a value, decides in every place.
- MIRA reads a `String` like a scalar (REQ-CG-0098). It is never handed over, observed or ended
  there.
- Strict mode asks for no `Ownership` section for a parameter of the type `String`, since
  nothing is owned.
- The `scalar` field of a binding that the language server reports is `true` for a `String`: the
  binding has no ownership state to show.
