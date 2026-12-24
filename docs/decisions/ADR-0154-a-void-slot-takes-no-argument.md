# ADR-0154: A Slot of the Type `Void` Takes No Argument

- Status: Accepted
- Date: 2026-12-22
- Scope: the constructors and the patterns of enum variants, of `Option` and
  of `Result`, with and without a written type; the declaration of a place of
  the type `Void`, and such a place that is read as a value; the diagnostics `E1141`, `E1041` and `E1043`; the
  lowering of a constructor and of a pattern
- Related: ADR-0090, ADR-0126, ADR-0136, ADR-0148, ADR-0152

## Context

`Void` is the type that holds nothing. A generic enum may be given `Void` for
a type parameter, and the common case is `Result[Void, E]`: an action that
either succeeds and has nothing to hand over, or fails with an error.

A constructor took one argument for each payload slot, also for a slot of the
type `Void`. No expression has a value of the type `Void`, so the only
argument that passed the check was the call of a verb declared `-> Void`:

```actus
verb complete() -> Void {
}

verb finish() -> Result[Void, String] {
    return Result[Void, String].Ok(complete());
}
```

The program needed a verb that exists only to be written into the slot.
`Result[Void, String].Ok()` was `E1041`, `Ok(quiet())` with a verb without a
declared result was `E1043`, and `Option[Void].Some(complete())` and the same
form of a user enum passed the check and failed in code generation.

It also contradicted ADR-0152. A verb returns a value only when its signature
declares a result other than `Void` (REQ-OWN-0106), and the call of a verb
that returns nothing is no value wherever the program needs one (`E1141`).
The payload of a constructor was the one place where such a call was taken as
an argument, and the records of the analysis (REQ-CG-0054 in ADR-0148) needed
an exemption for it.

## The model

A constructor assembles a value from the participants that are handed to its
slots. Each argument is a participant that the new value receives and then
holds.

- A slot of the type `Void` holds nothing. There is no participant for it: no
  owner hands anything over, and the new value holds nothing there.
- A verb that returns nothing hands nothing to its caller (ADR-0152). Its
  call is an action, not a participant, so it is no argument. The action
  stands as a statement of its own, before the constructor.
- The other slots are unchanged: each receives one participant.

So the number of arguments of a constructor is the number of its slots that
hold something, counted after the type parameters are replaced by the types
the constructor is given. `Result[Void, String].Ok()` has no participant to
receive and writes none; `Result[Void, String].Err("text")` receives one.

A pattern is the same variant read from the other side. A `case` takes a
value apart: each sub-pattern stands for what one slot holds, and the role of
the subject says what the branch does with it. `case abs` observes it,
`case ins` borrows it for the branch, and `case dat` takes it over, so that
the name the sub-pattern binds becomes its owner.

- A slot of the type `Void` holds nothing, so the branch has no participant
  there: nothing to observe, nothing to bind a name to and nothing to take.
  A sub-pattern for it would name a participant that does not exist, and `_`
  would discard one.
- The pattern therefore mirrors the constructor. It writes one sub-pattern
  for each slot that holds something, and `Result.Ok()` is the pattern of the
  value that `Result[Void, E].Ok()` builds.
- The states are untouched. No name is bound for a `Void` slot, so no binding
  is active, moved, frozen or suspended because of it, before or after the
  branch.

The same argument covers every place of the type `Void`. An element of an
array, a field or a parameter of the type `Void` and the payload that `?`
unwraps from a `Result[Void, E]` hold nothing, like a `Void` slot. Reading
such a place gives no participant: there is nothing to bind, to hand over as
an argument or to use as an operand.

It covers the declaration of such a place first. A declaration names a
participant and gives it a role: `dat v: Void` says that something is handed
over, `abs v: Void` that something is observed, `erg v: Void` that an owner
acts. No action can hand over, observe or own nothing, so the name would
stand for a participant that no call and no statement can bring. It would be
neither active nor moved, frozen or suspended, because there is nothing that
could have a state. The declaration is therefore the fault, not only the
first read of the place. A result is no place: `-> Void` says that the action
hands nothing back. A payload slot is a part of the variant and is not named
by a participant: it is how a variant says that it holds nothing there.

Other languages are a comparison only. Rust writes `Ok(())` with a unit value
that is a value like any other, and matches it with `Ok(())` or `Ok(_)`.
Actus has no value of the type `Void`: a scalar is a value (ADR-0126), `Void`
is the absence of one, and the constructor and the pattern say so by writing
nothing.

## Decision

- [REQ-TYPE-0057] A constructor writes one argument for each payload slot
  that holds something and no argument for a slot whose type is `Void` after
  the type parameters of the enum are replaced by the types the constructor
  is given. The rule is the same for `Option`, for `Result`, for a user enum
  and a generic enum, for positional and for named payloads, and for the
  contextual `Ok` and `Err` (REQ-TYPE-0015 in ADR-0136). A variant whose
  slots all have the type `Void` is written with empty parentheses:
  `Result[Void, String].Ok()`, `Option[Void].Some()`. A variant with slots of
  both kinds lists only the arguments of the slots that hold something, in
  the order of those slots; a named payload leaves the name of a `Void` slot
  out. A constructor with another number of arguments is `E1041`, and the
  expected count is the number of slots that hold something.
- [REQ-TYPE-0071] A constructor of a variant with a payload is written with
  parentheses, also when no slot of the payload takes an argument. The
  parentheses say that the variant has a payload, as they do in the pattern
  (REQ-TYPE-0058); a variant without a payload is written without them.
  `Option[Void].Some` is `E1041` at the constructor, and the message gives the
  form to write: ``variant `Option[Void].Some` has a payload that takes no
  argument; write `Option[Void].Some()` ``. A variant with a slot that holds
  something is told the number of its arguments, as before.
- [REQ-DIAG-0031] An argument written for a slot of the type `Void` is
  `E1141`, at the argument. A constructor has an argument for a `Void` slot
  when it writes one argument for every slot of the variant, or names the
  slot. When the argument is the call of a verb that returns nothing, the
  message is the one `E1141` has for such a call everywhere: it names the
  verb and says to call it as a statement of its own. For any other argument
  the message names the slot: ``payload `0` of `Result.Ok` has the type
  `Void` and holds nothing, so no argument is written for it; remove this
  argument``. The argument is analysed first, so a fault inside it is
  reported as it is.
- [REQ-CG-0056] A slot of the type `Void` has no bytes in the value and no
  operation in the generated code. Which slot each written argument stands
  for has one definition, used by the analysis of constructors and of
  patterns, by the normalization and by the lowering: an argument that names
  its slot stands for the slot of that name, and the arguments without a name
  stand for the slots that hold something, in the order of those slots. A
  variant without such a slot is built from its discriminant alone, and an
  enum type none of whose variants stores a payload is its discriminant, one
  word, in every place that holds it: a result, a field, an argument in every
  role, a local, an element, a payload and the contents of a box. This holds
  for `Result[Void, Void]` as for an enum of a program, on every back end.

- [REQ-TYPE-0058] A pattern writes one sub-pattern for each payload slot
  that holds something and no sub-pattern for a slot whose type is `Void`
  after the type parameters of the enum are replaced by the type arguments of
  the subject. The rule is the same for `Option`, for `Result`, for a user
  enum and a generic enum, for positional and for named payloads, with and
  without a guard, and under every role of the subject. A variant whose slots
  all have the type `Void` is matched with empty parentheses: `Result.Ok()`,
  `Option.Some()`. A variant with slots of both kinds lists only the
  sub-patterns of the slots that hold something, in the order of those slots
  (`Pair.Both(n)` for `Both(Void, Int)`); a named pattern leaves the name of
  a `Void` slot out. A pattern with another number of sub-patterns is
  `E1041`, and the expected count is the number of slots that hold something.
  A pattern without parentheses for a variant that has a payload stays
  `E1048`, and its message spells the pattern with the parentheses. Coverage
  is unchanged: a pattern without a sub-pattern covers its variant, a guarded
  one does not (`E1045`), and a second unguarded one is unreachable
  (`E1047`).
- [REQ-DIAG-0032] A sub-pattern written for a slot of the type `Void` is
  `E1141`, at the sub-pattern, whether it is a name or `_`. A pattern has a
  sub-pattern for a `Void` slot when it writes one sub-pattern for every slot
  of the variant, or names the slot. The message names the slot: ``payload
  `0` of `Result.Ok` has the type `Void` and holds nothing, so a pattern has
  nothing to observe, bind or take there; remove this sub-pattern``. The code
  is the one of the constructor (REQ-DIAG-0031) because the fault is the
  same: something is written where nothing takes part. `E1041` states a
  wrong count and `E1048` a pattern of the wrong shape; neither says that the
  slot holds nothing, and the count of `Result.Ok(_)` is the count of the
  declaration.
- [REQ-OWN-0118] A participant never has the type `Void`. An expression whose
  type is `Void` and that is not the call of a verb (ADR-0152 covers the
  call) is no value where a value is bound, handed over or used: the
  initializer of a binding, the right side of an assignment, an argument, an
  operand, a returned value, and the value of an arm of an `if` or a `case`
  whose value is taken, which the conditional hands on to the place that
  receives it: the arm itself, the expression that ends a block arm, and the
  expression that ends an arm of an `if` that ends a block arm. An arm of a
  conditional that is a statement hands nothing on, and a place that ends it
  is read by nothing. A program reaches such a place as the payload that `?`
  unwraps from a `Result[Void, E]` (`erg x = finish()?;`), and as a field of
  a struct or an element of an array that has the type `Void` through a type
  parameter. A statement that reads nothing stays accepted: `finish()?;`
  propagates the error and takes no payload.
- [REQ-OWN-0122] A program declares no place of the type `Void`: no parameter
  of a verb, of an external verb or of a method of a role, no binding, no
  field of a struct, no constant, and no element of an array. The elements of
  an array are declared by every written type `Array[Void, N]`, at any depth
  and in every position a type is written: a declaration, a result, a payload
  slot, a type argument, and the constructor of the array. A result `-> Void`,
  a payload slot of the type `Void` and `Void` as a type argument stay
  accepted. A field of a `pack`, its `storage` and a field of a `repr(C)`
  struct have a rule of their own that names the declared place and rejects
  `Void` (`E1071`, `E1070` and `E1134`). An instance that gives `Void` to a
  type parameter is no written program and keeps the places of its verb
  (REQ-CG-0057).
- [REQ-DIAG-0033] Reading a place of the type `Void` as a value is `E1141`,
  at the expression: ``this place has the type `Void` and holds nothing, so
  there is no value here to bind, hand over or use``.
- [REQ-DIAG-0034] A place declared with the type `Void` is `E1141`, at the
  type `Void` in the declaration, or at the constructor for
  `Array[Void, N]()`, before the initializer of a binding or of a constant is
  judged. The message names the declared place and says what to
  do: ``parameter `v` is declared with the type `Void`, which holds nothing;
  remove this parameter``. A binding, a field and a constant are named the
  same way, and for an array the message speaks of its elements. The code is
  the one of the other faults of this decision, because the fault is the
  same: something stands where nothing takes part.
- [REQ-CG-0057] The lowering of a pattern pairs the written sub-patterns with
  the slots by the definition of REQ-CG-0056, and a `Void` slot is not read.
  An instance of a generic verb is no written program: the verb writes the
  sub-pattern and the argument of a slot of its type parameter, and the
  instance that gives `Void` to that parameter keeps them. An instance is
  paired as its verb is written, never by counting: the analysis of the
  written verb keeps, for each constructor and each pattern, the name of the
  slot that each argument and each sub-pattern stands for (the name of a
  field, or the place of a positional slot), and the specialization writes
  that name at the argument and at the sub-pattern of every instance. No
  program can write the place of a positional slot as a name, so written
  programs are read as before. In an instance that gives `Void` to a type
  parameter, an argument kept for a `Void` slot is evaluated where it stands
  and nothing of it is stored, a name bound to a `Void` slot holds a value
  without bytes and nothing of the subject is read for it, and
  REQ-TYPE-0057, REQ-TYPE-0058, REQ-DIAG-0031, REQ-DIAG-0032 and
  REQ-OWN-0118 do not apply to it. The record of REQ-CG-0054 keeps its rule
  in an instance with one exception that is stated per node: the analysis of
  the written verb keeps the nodes that hand over a value of a type
  parameter, the instance keeps those whose parameter it gives `Void`, and
  only such a node may hand over nothing where an action takes its value.
  The generic verb is checked as it is written, with its type parameter in
  the place of `Void`. The instance keeps every participant that the verb has
  of that parameter: a binding, a parameter in each role, the result of a call
  and the value of an arm. Each is a value without bytes. It is bound, handed
  on, lent, returned and released where the verb does so, and a verb that
  returns a value of the parameter returns nothing in the instance: the call
  makes the value where the caller receives it.

  In roles: the verb as written has a participant of the type `T` at each of
  these nodes, with the role the verb writes. The instance for `Void` has the
  same action and the same participants, and each of them changes its state as
  the verb says: the one that is handed over is moved, the one that is lent
  comes back. The participant holds nothing, so there is nothing to store, to
  read from the subject or to clean up for it.
- [REQ-CG-0064] A value without bytes, which is a participant of
  REQ-CG-0057 or a value of a struct without fields, is copied, assigned and
  carried by a loop like every other value. The copy has an address of its own
  and no byte is moved.

The exemption of REQ-CG-0054 for the payload of a constructor is removed: an
argument of a constructor is a node whose value an action takes, and it does
not hand over nothing.

## What changes for programs

- `Result[Void, E].Ok()`, `Option[Void].Some()`, a user variant with a `Void`
  slot and a generic variant given `Void`, written without an argument for
  that slot, were `E1041` (or `E1015` for the contextual `Ok()`) and are
  accepted, and they build and run on every back end.
- `Result[Void, E].Ok(complete())` with `verb complete() -> Void` was accepted
  and is `E1141`. The same form of `Option` and of a user enum passed the
  check and failed in code generation, and is `E1141`.
- `Result[Void, E].Ok(quiet())` with a verb without a declared result, and
  any other argument in a `Void` slot (`Ok(1)`), was `E1043` and is `E1141`.

- `case abs r { Result.Ok() => ..., Result.Err(e) => ..., }` over a
  `Result[Void, E]`, and the same form of `Option[Void]`, of a user variant
  with a `Void` slot and of a generic variant given `Void`, was `E1041` and
  is accepted, and it builds and runs on every back end.
- `Result.Ok(_)` and `Result.Ok(x)` over a `Result[Void, E]`, and a
  sub-pattern for a `Void` slot beside other slots (`Pair.Both(_, n)`), were
  accepted and are `E1141`.
- `erg x = a[0];` with elements of the type `Void`, `erg x = h.v;` with a
  field `v` of the type `Void`, `erg x = finish()?;` over a
  `Result[Void, E]`, and the same places as an argument or an operand, were
  accepted by the check and are `E1141`.
- `verb f(dat v: Void)`, with any role, `struct H { v: Void }` and a written
  `Array[Void, N]` were accepted and are `E1141`. A binding and a constant of
  the type `Void` were rejected for their value (`E1026`, `E1027`) and are
  `E1141` at the declaration.

## What does not change

- A place that has the type `Void` through a type parameter, like the field
  `v: T` of `Box[Void]` or the elements of the `Array[T, N]` that an instance
  makes. The declaration names a participant of the type `T`, and it is
  accepted as before; what this decision rejects there is reading the place
  as a value.
- `perform R for Void`. Its receiver `self` stands for the type that performs
  the role and is written because the role has it.
- A generic verb. `verb is_ok[T, E](abs r: Result[T, E])` writes
  `Result.Ok(_)` because the slot holds a `T`, and its instance with `Void`
  runs (REQ-CG-0057).
- `E1043` for an argument whose type differs from the type of a slot that
  holds something, and the call of a verb that returns nothing in such a
  slot (`E1141`).

## Rejected alternatives

- **Keep the call as the argument.** It makes the payload the one place where
  an action that hands nothing over stands for a participant, and it needs a
  verb that exists only for that place.
- **A literal of the type `Void`.** A value that holds nothing is a
  participant with nothing to hand over; every rule about roles and states
  would have to say what it means for it. The model has no such participant.
- **Accept both spellings.** Two spellings of one value, one of which hands
  over nothing, keep the exemption in the records for no gain.
