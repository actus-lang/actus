# ADR-0134: The Receiver's Role at the Call Site

## Status

Accepted. Supersedes ADR-0029.

## Context

Actus is built on the ergative model (AGENTS.md, "The ergative model is the
reference for language decisions"): a `verb` is an action, every value that
takes part in it is a participant with a role, the signature declares each
role, and the call site writes the role again, as `f(x: dat b)`. The reader
of a call sees what the action does to each participant.

ADR-0029 added a second spelling, `receiver.verb(arguments)`, for a verb whose
first parameter is `self`. It said that the role is kept and that the form is
desugared before ownership checking. Neither holds:

- The receiver has no place for a role. With `ins self`, `c.bump()` lends `c`
  with nothing written; with `dat self`, `c.eat()` hands `c` over with nothing
  written (REQ-OWN-0078 exempts the form until this decision); with `abs self`,
  `c.peek()` on an owner is rejected (E1016), because the owner cannot write
  the view it gives.
- There is no desugaring: `Expr::MethodCall` reaches code generation, and the
  analyzer and both back ends carry a second call path.
- Role methods (`role` and `perform`, ADR-0014, ADR-0017) can be called only
  in the method form. `bump(self: ins c)` on a type that performs a role with
  `bump`, or on a generic receiver bounded by that role, is E1069 today.

The explicit form `verb(self: ROLE x)` already works for every plain verb and
is the more common spelling: the standard library writes it 35 times and the
method form 7 times; the private project of 176 files uses only the explicit
form. In this repository the method form appears at 26 sites in Actus sources,
45 in Actus programs embedded in Rust tests and 19 in documentation, besides
`arena.place(value: ...)` (4 in sources, 67 in tests, 35 in documentation) and
`buffer.raw_slice(...)` (7).

The method form reads as "the receiver does something", the grammar of
another kind of language. In Actus the verb acts and the receiver is one of its
participants.

## Decision

### One form for a call

[REQ-OWN-0079] A verb, a role method or an intrinsic is called in one form,
`verb(name: ROLE value, ...)`; the receiver is the participant of the `self`
parameter and is written `self: ROLE receiver`. The method spelling
`receiver.verb(...)` does not call a verb.

[REQ-OWN-0080] The receiver follows the role rules of every other argument:
its role is written at the call (ADR-0020), an omitted `dat` or `erg` for a
binding or a field path is rejected (REQ-OWN-0078), and only the inference
that ADR-0060 allows for `abs` and `ins` applies. No rule is special to the
receiver.

[REQ-TYPE-0012] A call `name(self: ROLE x, ...)` resolves to the verb or role
method named `name` whose `self` parameter takes the type of `x`: a verb with
that first parameter, the method of a `perform` for the type of `x`, the
method of the role that bounds a generic `x`, or the method of the role of a
`dynamic` `x`. When more than one candidate takes that type, the call is
rejected as ambiguous; when none does, it is an unknown verb (E1069). How `x`
is held takes no part in the search: inside `show[T: See](abs v: T)`, called as
`show[abs Page](v: abs p)`, `v` is a `Page` that is observed, and it performs
what `Page` performs (GitHub issue #372; the build refused this program).

### What the dot still means

`.` keeps reading a field (`s.f`), an element path through fields, and an
enum constructor (`Mode.Idle`, `Option[Int].Some(1)`); a module path keeps
`::`. None of these is a call of a verb.

### Intrinsics

[REQ-OWN-0081] The arena intrinsic is written `place(arena: ins a, value:
dat v)`: placing a value changes the arena, so the arena is lent for the call,
and the value is handed over (REQ-OWN-0092). The buffer view is written `raw_slice(buffer: abs b, start: s, length: n)`: the
buffer is only read, and the result is a view of it.

[REQ-TYPE-0014] The names of the intrinsics `place`, `raw_slice` and `copy`
are reserved like the other intrinsic names. A top-level verb named `place`,
`raw_slice` or `copy` is rejected with E1022, with or without a `self`
parameter. A method declared inside a `perform` or `role` block may carry the
name, because it is called with `self:` and is chosen by the role. The same holds
for a method with the name of a console action, `print(self: abs c, value: 5)`.
This retires REQ-TYPE-0007 of ADR-0059.

An intrinsic is an action the language itself defines. If a top-level verb of
the same name could be declared, the call `place(arena: ins a, value: dat v)` would
mean another action depending on a declaration elsewhere, and the reader could
no longer learn from the call what the action does to each participant.
Reserving the name keeps one meaning per call.

[REQ-TYPE-0017] The console names `print`, `eprint`, `println`, `eprintln` and
`flush` are reserved like the other intrinsic names (bug #155, ADR-0084). A
top-level verb with one of these names is rejected with E1022, with or without
a `self` parameter. A method declared inside a `perform` or `role` block may
carry the name, called with `self:` and chosen by the role (the `Writer` role
has a method `flush`). This extends REQ-TYPE-0014 to the console names, which
were unreserved while `std::io` declared verbs of those names; the verbs are
removed, so a program verb with one of the names could only change what a
console call does. The intrinsic `flush` is the call `flush()` without an
argument, so `flush(self: ins writer)` stays a call of the method.

[REQ-TYPE-0092] (2026-12-27, GitHub issue #334) `Ok`, `Err`, `Array` and `Arena`
name constructors of the language, and no verb may have one of these names
(E1022). A role method may; its call names the participant that acts.

A constructor makes a participant, and a verb acts on one. `Ok(3)` and
`Array[Int, 2]()` have the form of a call, so a verb of such a name would give one
sentence two meanings: with one verb `Ok`, `Ok(1)` was the call in one place and
the constructor in another. `Some`, `None`, `Buffer`, `Option` and `Result` stay
free, because no call of them alone constructs anything: a variant is written
with its enum, `Option[Int].Some(3)`, and a buffer as `Buffer[4]`. This narrows
REQ-MOD-0031 of ADR-0141 for these two types.

### The old form

[REQ-DIAG-0013] A method spelling `receiver.verb(...)` is rejected with E1152
at the call. Its fix rewrites it to the one form, writing the declared role of
`self` before the receiver and keeping the other arguments; it is `safe` when
the call resolves to one verb or method and the role it writes is the role the
compiler executes today, and `review` otherwise (an ambiguous name, or an
`abs` receiver that is an owner, which did not compile before).

`E1036` (unknown method) and `E1038` (receiver type mismatch) are retired: the method spelling is `E1152`, and an explicit call with no such verb or with a `self` of another type is an unknown verb (`E1069`) or a type mismatch (`E1025`).

ADR-0029 is superseded by this decision. REQ-OWN-0078's exemption of the
method form ends with it: the three tests that exercised a `dat` receiver in
the method form (tests/semantic/roles.rs
`resolves_dat_receivers_and_moves_the_receiver_owner`,
tests/semantic/structs.rs
`resolves_owned_dat_method_receivers_and_moves_the_receiver`,
tests/structs_cli.rs `executes_direct_dat_method_dispatch`) call the verb in
the one form.

### Editors

After `x.`, completion in the language server offers the verbs and role
methods whose `self` parameter takes the type of `x`; accepting one replaces
`x.` with the call in the one form, `verb(self: ROLE x, )`, with the role the
signature declares. The dot is where a person looks for what can be done with
`x`; the call that results is the one form. No completion after `.` exists
yet: it is implemented in release 0.4.0 (docs/roadmap/release-0.4.0.md). Like
the other editor decisions (ADR-0019), this behaviour carries no requirement
identifier.

### 2026-12-10: an intrinsic call checks the written role (bug #265)

REQ-OWN-0079 calls an intrinsic in the one form, and the intrinsic table
declares the role of each of its parameters (bug #259). The call did not
compare the written role with the declared one: `buffer_length(buffer: ins
data)` and `buffer_length(buffer: dat data)` were accepted, while a verb with
the signature `abs buffer: Buffer` rejects both with `E1016`.

`buffer_length` observes the buffer: before the action `data` is active with
its owner, during it the action only reads it, and after it `data` is active
with its owner and unchanged. Written `ins`, the caller lends a participant
for an update the action never makes; written `dat`, the caller hands over a
participant that the action neither receives nor releases, so the call reads
as a move while `data` stays active and is still released by its owner. The
case ending names a role the verb does not take, and a reader of the call
learns a wrong state of the participant after the action.

- [REQ-OWN-0088] A role written for an argument of an intrinsic is the role
  the intrinsic table declares for its parameter, as at the call of a verb
  (REQ-VIEW-0048); any other written role is rejected with `E1016`, which
  names the parameter and the intrinsic. `buffer_length`, `crc32`,
  `crc32_matches`, `validate_fixed_frame` and `copy` observe their buffer or
  value (`abs`), and `append` is lent its buffer (`ins`). A console call
  (`print`, `eprint`, `println`, `eprintln`) observes the `String` or `Buffer`
  it writes (`abs`). A parameter without a role takes a scalar, which is a
  value (ADR-0126): written without a role, or as `abs`, `erg` or `dat`, it is
  a read of the value (REQ-COPY-0018) and stays accepted; `ins` would ask the
  intrinsic to update the caller's binding, which no intrinsic does, and is
  rejected. An argument written without a role keeps the checks of each
  intrinsic, and `flush`, `size_of`, `align_of` and the statement `drop` take
  no argument with a role. `erg` or `dat` written for a parameter that
  observes is judged after the argument, because only its type says whether it
  is a value, which it may be (REQ-COPY-0028), or a participant; a fault of the
  argument itself is reported first. Every other role is judged before it.

## Migration

- Actus sources: `actus fix` (ADR-0135) applies the safe fix of E1152 over a
  whole program; `actus fix --dry-run` shows the diff first.
- The standard library, examples and benchmarks move in the change that makes
  the method form an error, with that fix.
- Actus programs in Rust tests and Markdown are moved by a script, because
  `actus fix` does not read them; the script writes the same form the fix
  writes.
- The private project uses no method form and needs no change.

## Consequences

- Every participant of every call is written with its role, the receiver
  included; a reader learns what a call does to each value from the call.
- Role methods become callable in the one form, so generic and dynamic code
  writes the same call as concrete code.
- `Expr::MethodCall` stops being a call path: the analyzer and both back ends
  lose the second path, and the parser keeps the spelling only to report it.
  ADR-0136 gives constructors their own node and names the remaining
  syntax node `Expr::DottedCall`.
- A chain `a.b().c()` is written `c(self: ROLE b(self: ROLE a))`, with the
  roles that the rules above require; a call result is a fresh value.

## Alternatives Considered

### The role after the dot, `c.ins bump()`

Rejected. The grammar allows it, but it keeps two forms for one action and
still reads the receiver as the subject.

### The role before the receiver, `ins c.bump()`

Rejected. `f(a: ins c.m())` already lends the result of a call, and the
prefix collides with a local declaration at statement start and with
`case abs`.

### A role-less named argument, `c.bump(self: ins)`

Rejected. It gives the receiver two places and needs an argument without a
value.

### Keep the method form for `abs` receivers only

Rejected. A read is a role like any other; the model writes it.

### 2026-12-10: a participant writes its role at an intrinsic too (ADR-0151)

REQ-OWN-0088 compared a written role with the declared one, but let an
argument written without a role through: `buffer_length(buffer: data)`,
`append(handle: data, byte: 1u8)` and `println(string: t)` were accepted, while
a verb with the same parameters asked for the role. ADR-0151 removes the
difference:

- a participant given to an intrinsic writes the declared role, and is
  rejected with `E1016` without it (REQ-OWN-0090);
- a scalar is a value and writes none (REQ-COPY-0028).

The sentence "An argument written without a role keeps the checks of each
intrinsic" of REQ-OWN-0088 now holds for scalars only.

### 2026-12-10: an intrinsic that is declared

An intrinsic is an action that the language performs. Until now each was a
name the compiler knew and reserved, such as `place` or `copy`. The verb `box`
of `std::boxed` (ADR-0147) is an action of the language too, but it belongs to
a module: it has a documented signature, an effect and an error type, and a
program that does not import it may use the name. It is therefore declared:

```actus
meta effect("allocation")
meta intrinsic("box")
open verb box[T](dat value: T) -> Result[Boxed[T], BoxedError];
```

The declaration says what the model asks of every verb: who takes part, in
which role, what each participant's state is after the action (a `dat` value
is handed over) and what the action results in. The one thing it does not say
is how, because no verb can: the language performs it. A verb with a body that
is never run would state a second, false version of the action, and an error
in recognising the verb would run it.

- [REQ-TYPE-0043] `meta intrinsic("<name>")` marks a verb of a module as the
  action of the language that the name says. The name is resolved when the
  declaration is read, and an unknown one is rejected (`E0029`). The
  declaration carries the action through imports, re-exports, aliases and
  generic instances, so whether a call performs it never depends on a path or
  a spelling. A call of an intrinsic that no back end performs is an internal
  error of the compiler, never a call of a function.
- [REQ-TYPE-0044] An intrinsic verb has no body: its declaration ends with `;`,
  and a body is rejected (`E0030`). A verb without a body and without the
  attribute is a syntax error, as before.
- [REQ-TYPE-0045] Only the standard library declares an intrinsic; a
  declaration in any other package is rejected (`E1167`).
- [REQ-TYPE-0046] The declaration of an intrinsic says what the language
  performs: its type parameters, its parameters with their roles and types,
  its result and its effects are compared with the action, and a difference
  is rejected (`E1168`).

A call of a declared intrinsic follows every rule of the call of a verb
(REQ-OWN-0079, REQ-OWN-0080): roles, inference, effects and imports.

### 2026-12-10: the value of `place` is handed over (bug #280)

Two participants take part in `place(arena: ins a, value: dat n)`. The arena
is lent and comes back with the value in it. The value goes into the arena:
before the action `n` is active, after it `n` is moved, and the owner of the
value is the binding that takes the result. The call wrote `dat` and nothing
was handed over: `n` stayed active, and both `n` and the placed value were
released.

- [REQ-OWN-0092] The parameter `value` of `place` is a `dat` parameter. Its
  argument follows the rules of every other: a participant is written with
  `dat` (REQ-OWN-0078), and what moves at a `dat` argument moves here; a
  scalar and a fresh value have no source to move.

Newly rejected, each of which released its value twice or read it after it
was handed over:

- a use of `n` after `place(arena: ins a, value: dat n)` (`E1005`);
- a participant without its role, or with another one: `value: n`,
  `value: abs n`, `value: erg n`, `value: ins n` (`E1016`);
- a participant that its verb does not own: an `abs` or `ins` parameter, a
  frozen binding, an array element (`E1010`, `E1082`, `E1011`).

Newly built: `place(...)` as a statement, whose value ends with the statement;
and a placed scalar, enum or `Buffer`, which passed `actus check` and stopped
the build.

## 2026-12-11: a verb of the module and a role of another one

A module that declares `verb go(abs self: lib::Cell)` could not call it when `lib`
had a role with a method `go` that `lib::Cell` performs: E1153, and a role that a
library adds could take a verb of a program away. The name of a verb is its
module's (REQ-MOD-0026), and what a participant performs elsewhere does not take
part in it.

- [REQ-TYPE-0051] Of a verb that the calling module declares and the method of a
  role that another module declares, a call `name(self: ROLE x, ...)` takes the
  verb.
