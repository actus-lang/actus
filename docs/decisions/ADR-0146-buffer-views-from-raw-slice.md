# ADR-0146: Buffer Views from `raw_slice`

- Date: 2026-12-08
- Scope: the role and state of the result of `raw_slice`, the state of the
  buffer while the result is alive, the bounds of a view, and the native form
  of a view

## Status

Proposed. The rules are labelled [B1] to [B8]; each gets its `REQ-`
identifier in the step that implements it. The owner took the decisions listed
under "Decisions taken (2026-12-08)". Steps 1 to 3 are implemented.

## Context

`raw_slice(buffer: abs b, start: s, length: n)` (REQ-OWN-0081 of ADR-0134)
reads a buffer and gives "a view of it". `actus check` accepts it today, but no
back end can build a program that uses it (bug #161), and three things were
never decided:

- **What the result is.** `check` treats the result as a value of type
  `Buffer` with no role of its own. So it accepts `erg view = raw_slice(...)`
  and then `drop(view)`, `append(ins view, …)`, `view[0] = …`, `eat(b: dat view)`,
  and a verb that returns the result as an owned `-> Buffer`. It also leaves
  the buffer free to change or be dropped while the result is still used. A
  build of any of these would free memory twice, grow storage the view points
  into, or read freed memory.
- **Bounds.** `check` accepts `start: -1` and a `length` beyond the buffer, and
  nothing says what happens then.
- **The native form.** A view returned from a verb needs storage that outlives
  the verb's frame, and no runtime symbol builds a view.

None of these programs can be built today, so no program that runs changes
meaning. The decision is needed before `raw_slice` gets a native lowering.

## The model

The action is `raw_slice`. Its participants:

- **the buffer**, in the role `abs`: it is only observed, never changed, and
  stays where it is;
- **`start` and `length`**, scalars: values, not participants (ADR-0126);
- **the result**, which is not a new owner. It is a window onto part of the
  buffer: whoever holds it observes the buffer, so it can only ever be held
  in the role `abs`.

States:

```text
before:            buffer = Active + Mutable
while the view is
alive:             buffer = Active + Frozen     view = abs, origin = buffer
after the scope
of the view:       buffer = Active + Mutable
```

This is exactly what ADR-0021 already decides for a view returned by a verb
(`-> abs Buffer`, REQ-VIEW-0057 to REQ-VIEW-0072). `raw_slice` is the
intrinsic that makes such a view, so it follows the same rules instead of
having rules of its own. The difference from Rust, where a slice is a
borrowed reference type (`&[u8]`), is that Actus puts no role in the type: the
result is a `Buffer`, and the role `abs` is on the participant that holds it.

## Decision

[REQ-VIEW-0091] [B1] The result of `raw_slice` is an `abs` view whose origin is the buffer
argument. It is bound only by the forms that bind the `abs` return of a verb
(ADR-0021), and it follows every rule of such a view: it does not transfer
ownership (REQ-OWN-0055), receives no drop (REQ-CLEAN-0063), cannot be passed
as `dat` (REQ-VIEW-0067) or `ins` (REQ-VIEW-0068), and cannot be changed. No
diagnostic rejected these forms for a verb's `abs` return either: bug #199
let the result of a verb declared `-> abs` be bound as an owner too. [B1] and
the fix of bug #199 reject them for every `abs` view alike, a `raw_slice`
result and a verb's `abs` result: an `erg` binding of it, an assignment of it
to an owner, an owning field or an owned payload is rejected with `E1019`, a
return of it as an owned value with `E1018`, and `drop` of it with `E1008`.
With no `erg` binding of the view, `append` to it, a write through an index of
it and passing it as `dat` or `ins` reach the `abs` rules (`E1016`, `E1051`,
`E1010`). The view is never released as a temporary either.

[REQ-VIEW-0092] [B2] While a view made by `raw_slice` is alive, its buffer is frozen: it cannot
be changed, moved or dropped (REQ-VIEW-0069), and it thaws when the last view
derived from it ends (REQ-VIEW-0071). A view of a view keeps the root origin
(REQ-VIEW-0072).

[REQ-VIEW-0093] [B3] A verb may return a view made by `raw_slice` of its one `abs` parameter
as `-> abs Buffer` (REQ-VIEW-0062); any other origin is rejected as ADR-0021
rejects it.

[REQ-VIEW-0094] [B7] An `if` or `case` value with a branch that yields a view
(a `raw_slice` result, a verb's `abs` result, an `abs` binding of a type that
is not a scalar, a `String` included (GitHub issue #295), or `ref` of a binding, field
or element of such a type, bug #217) is a view. The action is the choice between the
branches, and the value that leaves it is a window onto whatever the taken
branch observed, so whoever holds it observes every one of those origins.
Its origins are the origins of all the branches that yield a view. It is
rejected in every owner position exactly like a single view (`E1019`,
`E1018`), and an `abs` binding or an `abs` field that holds it freezes every
one of those origins until the holder ends, whichever branch runs. A value
with one branch that yields a view and another that yields a fresh owner
(`Buffer[1]`) is a view as well, because it may refer to the buffer: it too
is rejected in every owner position. An `abs` binding of it is rejected as
well, with the `E1061` of branches that leave a binding in different states:
on the path of the fresh branch the binding holds an owner that only it
reaches and that its scope must release, on the path of the view branch it
holds nothing to release, so the exit list at the end of its scope would
depend on the branch taken. ADR-0125 rejects every such program instead of
keeping a hidden run-time flag (REQ-CLEAN-0024): the program writes the
difference, for example with an `erg` binding that owns the fresh buffer and
an `abs` binding that views either it or the other buffer, or with one `abs`
binding in each branch of an `if` statement. A branch value that is a scalar
is a value (ADR-0126) and makes nothing a view.

States, for `abs view = ref if c { raw_slice(buffer: abs a, ..) } else {
raw_slice(buffer: abs b, ..) }`:

```text
before:                    a, b = Active + Mutable
while view is alive:       a, b = Active + Frozen    view = abs, origins = a, b
after the scope of view:   a, b = Active + Mutable
```

[REQ-VIEW-0095] [B4] Bounds are checked when the view is made: `start` and
`length` must be non-negative and `start + length` at most the length of the
buffer. A view outside the buffer traps with the message of a buffer index
outside the length, the same trap as `buffer[i]`. A view of length 0 is valid.

[REQ-VIEW-0096] [B5] Reading `view[i]` reads byte `start + i` of the buffer, with the bounds
check of the view's own length. `buffer_length(buffer: abs view)` is the
view's length.

[REQ-CG-0021] [B6] The native form of a view is a header that points into the buffer's
data: the data pointer advanced by `start`, the length `length`, and no
ownership of the bytes. The storage of the header belongs to the participant
that holds the view, so no header is ever freed by cleanup: a view made in a
verb lives in a slot of that verb's frame, and for a verb that returns
`-> abs Buffer` the caller passes the slot and the callee fills it. Returning
the `abs` parameter unchanged copies its header into the slot.

[REQ-CLEAN-0082] [B8] A fresh owner that an `abs` binding holds (`abs view =
ref Buffer[1];`, `abs view = ref make();` for a verb that returns an owned
`Buffer`) is a temporary owned by the binding's scope. The action that makes
it hands it to nobody: the binding only observes it, in the role `abs`, and no
other participant can reach it. So the binding stays a view and is never
dropped ([B1], REQ-CLEAN-0063), and the owner it observes is released exactly
once where an owner declared in the binding's place would be: at the end of
the binding's scope and on every `return`, `?`, `break` and `continue` that
leaves it. A placement makes a fresh owner as well: the arena tells where the
value lies, not who owns it (REQ-OWN-0098), so `abs x = ref place(..)` releases
what the value holds at the end of the scope of `x`, before the arena ends. When the value is an `if` or `case` ([B7]), every branch must make
a fresh owner, and then the whole value is the owner on every path (bug
#202), or every branch must yield a view, and then there is nothing to
release. Branches that mix fresh owners and views are rejected with `E1061`
([B7]): the release at the scope end would run on some paths only, and the
live owners at every exit must be known from the text (ADR-0125,
REQ-CLEAN-0024). A value of a type that holds no resource releases nothing on
any path, so its branches leave the same exit list and are not affected.
An `abs` field or payload differs from a binding: it has no scope that could
own a fresh value, so a fresh owner there is rejected (ADR-0046, 2026-12-08,
REQ-VIEW-0098, `E1160`). The binding holds a whole value. A part of a new value,
`abs left = ref make_pair().left;`, is not one: the binding takes nothing out of
the pair, and the pair ends with the statement (REQ-VIEW-0127, `E1010`).

[REQ-CLEAN-0097] A part of an owner that a branch declares, or that the
pattern of its arm binds (`{ erg x = make(); x.page }`), is a fresh owner like
the whole of it: `x` ends with the branch, and the part leaves the branch only
as its value, so no participant but the binding reaches it. An `abs` binding,
field and payload judge the branch by this one definition (REQ-CLEAN-0082,
REQ-VIEW-0094, REQ-VIEW-0098). Before (2026-12-24, 0.8.0 as well), only the
whole owner counted: `abs view = ref if c { erg x = make(); x.page } else {
other.page };` was accepted, and the part that left `x` was never released.

States, for `abs view = ref if c { Buffer[2] } else { Buffer[1] }`:

```text
c true:   view = abs, observes fresh   fresh owner = Active  released at the end
c false:  view = abs, observes fresh   fresh owner = Active  of the scope of view
```

States, for `abs view = ref if c { sub(input: abs a) } else { Buffer[1] }`,
which is rejected:

```text
c true:   view = abs, origin = a       a = Active + Frozen   nothing to release
c false:  view = abs, observes fresh   fresh owner = Active  must be released
                                                             -> E1061
```

## Steps

1. This record.
2. `check`: [B1] to [B3] and [B7], with the programs that become rejected
   shown to the owner first; the guide and the diagnostics.
3. The native lowering on LLVM and Cranelift ([B4] to [B6]), with execution
   tests on both back ends, and bug #161 closed; the release of a fresh owner
   that an `abs` binding holds ([B8], bug #202).

## What changes for a user

- Programs that treat the result of `raw_slice` as an owner, or change the
  buffer while the result is used, are rejected. None of them could be built
  before.
- Programs that treat the `abs` result of a verb, or an `if` or `case` value
  with a branch that yields a view, as an owner are rejected (bugs #199 and
  #201). Those could be built before and freed or leaked memory.
- `raw_slice` can be built and run on both back ends (step 3).
- A fresh buffer held by an `abs` binding, alone or made by every branch of
  an `if` or `case`, is released at the end of the binding's scope; it leaked
  before (bug #202). An `abs` binding of an `if` or `case` that makes a fresh
  buffer in one branch and yields a view in another is rejected with `E1061`
  (bug #207).

## Implementation notes

- The header is the runtime's `ActusBuffer`: three words, the data pointer,
  the length and the capacity, which a view sets to its length. Every read of
  a buffer (`actus_buffer_byte_at`, `actus_buffer_length`, printing) reads a
  view through its header unchanged.
- `raw_slice` lowers to a slot of three words in the frame and a call of
  `actus_buffer_view(view, buffer, start, length)`, which checks the bounds,
  fills the slot and returns the view's length, or `-1` outside the buffer;
  a negative status traps with the message of a buffer index outside the
  length.
- A verb, a role method and a verb imported from another unit that return
  `-> abs Buffer` take the caller's header slot as a hidden first argument
  and copy the header of the returned view into it; the caller's value is the
  address of the slot. A function declared `extern "C"` that returns
  `-> abs Buffer` returns the handle itself.
- [B8]: the analyzer records each `abs` binding that holds a fresh owner in
  the exit lists of its scope (`ReleaseHeldValue`), and code generation runs
  that release unconditionally, like every other step of an exit list.

## Decisions taken (2026-12-08)

1. **A view outside the buffer traps when it is made**, with the message of a
   buffer index outside the length, like `buffer[i]`. Clamping would hide
   mistakes, and a `Result` would make every slice a fallible call although
   the indexing it replaces is not.
2. **The header of a view lives in a slot of the frame that holds it**, and a
   verb that returns `-> abs Buffer` fills a slot that its caller passes. A
   returned view needs no allocation and no cleanup, as ADR-0021 requires of
   a view. This changes the native contract of every verb that returns
   `-> abs Buffer`: it no longer returns the buffer handle itself.

## 2026-12-08: the drop flag of bug #202 is removed (bug #207)

The first implementation of [B8] accepted an `abs` binding of an `if` or
`case` that makes a fresh owner in some branches and yields a view in others,
and released the owner under a one-byte run-time flag that the fresh branches
set. That flag is the drop flag that ADR-0125 rejects (REQ-CLEAN-0024):
state that no source line shows, deciding at run time whether a release runs.
The participants make the argument: in the fresh branch the binding is the
only participant that reaches a new owner, which its scope must release; in
the view branch it observes a buffer that another owner keeps. The two paths
leave the binding in different states, which ADR-0016 rejects for every
binding at a join (`E1061`). Such a binding is now rejected with `E1061`, the
flag and its slot are gone from code generation, and the exit-list action
`ReleaseHeldValue` names only the binding, so a conditional release of a held
value cannot be expressed. REQ-VIEW-0094 and REQ-CLEAN-0082 above are
rewritten accordingly. `abs` bindings whose branches all make fresh owners,
or all yield views, are unchanged.

## 2026-12-08: fresh owners that B8 did not see (bug #216)

[B8] (REQ-CLEAN-0082) gives the fresh owner that an `abs` binding observes to
the binding's scope, and [B7] (REQ-VIEW-0094) rejects with `E1061` an `abs`
binding of an `if` or `case` whose branches mix fresh owners and views. Both
rules depend on seeing which values make a fresh owner. Three such values
were not seen, and each leaked under valgrind (24 bytes definitely lost):

- `abs view = ref produce(self: abs factory);`, where the role method
  `produce` returns an owned `Buffer`. The action `produce` hands a new
  buffer to its caller exactly as the verb `make` does; `view` only observes
  it, and no other participant receives it. B8 knew the owned result of a
  verb but not of a role method, so nobody released the buffer.
- `abs view = ref if c { erg t = make(); t } else { ref a };`. The owner `t`
  is made in the branch and leaves it only as the branch's value, so the
  branch makes a fresh owner, as REQ-VIEW-0098 already says for an `abs`
  field. B8 saw `t` as a name, counted the branch as a view, and the value as
  a whole as views only.
- `abs view = ref if c { make_result()? } else { ref a };`. The rewrite of a
  nested `?` (bugs #128, #130) keeps a conditional that is the whole value of
  an `erg` binding and turns each arm with a `?` into a block that ends with
  the payload's owner (`{ erg v = make_result()?; v }`). An `abs` binding
  writes its value behind `ref`, so its conditional was not seen as the whole
  value: it was moved into a generated `erg` owner, and `view` observed that
  owner. On the path of `ref a` the generated owner held a view; B8 never saw
  the branches.

The decision: a fresh owner for B8 is the value that REQ-VIEW-0098 lists for
an `abs` field (a buffer literal, the owned result of a verb or a role method,
a struct literal or an enum constructor, written with or without `ref`), and
a branch whose value is an `erg` or `dat` owner that the branch declares. The
conditional behind the `ref` of an `abs` binding is the whole value of the
binding: it is the value of the statement that REQ-CLEAN-0047 keeps in place,
so the rewrite of `?` makes each arm a block of its own (REQ-CLEAN-0048) and
the binding judges each arm. With these, the rules apply unchanged:

- The first program is accepted, and the scope of `view` releases the buffer
  at every exit (REQ-CLEAN-0082).
- The second and third are rejected with the `E1061` of branches that leave
  `view` in different states (REQ-VIEW-0094, REQ-CLEAN-0024), and so are the
  same programs with a `case`, or with a role method's owned result as the
  fresh branch.
- An `if` or `case` whose branches all make fresh owners in these ways is
  accepted and released once (`ref if c { produce(self: abs f) } else {
  make() }` and `ref if c { erg t = make(); t } else { make() }` were
  rejected with `E1061` before, as if one branch were a view). Such a value
  with a `?` in an arm was accepted before and stays accepted.
- An `abs` binding of an `if` whose branches all yield views and one of whose
  arms holds a `?` (`ref if c { check()?; sub(input: abs a) } else {
  sub(input: abs b) }`) is accepted like the same value without the `?`: it
  was rejected with `E1019` before, because the generated `erg` owner of the
  whole conditional cannot be initialized from a view. A mixed value with a
  `?` that was rejected that way is now rejected with `E1061`, like the same
  value without the `?`.

States, for `abs view = ref if c { erg t = make(); t } else { ref a }`, which
is rejected:

```text
c true:   t = Active, leaves the branch as its value    view observes it
          -> the scope of view must release it
c false:  a = Active + Frozen                           view observes a
          -> nothing to release                         -> E1061
```

The fix the diagnostic asks for writes the owner before the choice:
`erg made = make_result()?; abs view = ref if c { ref made } else { ref a };`
The scope of `made` releases it, and `view` releases nothing.

## 2026-12-08: a `ref` branch is a view, and a field sees its arms (bug #217)

`erg held = Held { b: if c { make_result()? } else { ref a } };` was accepted
and leaked 26 bytes. Two gaps let it through.

The first is in [B7]. A branch `ref a` observes the owner `a`, which keeps
its buffer: the branch hands nobody a new owner, it is a window onto `a`. That
is a view (REQ-OWN-0005: a `ref` borrow is a view, and `erg copy = ref a;` is
already `E1019`). [B7] listed a `raw_slice` result, a verb's `abs` result and
an `abs` binding as the branch values that are views, and left `ref a` out. So
`erg x = if c { make() } else { ref a };` and `erg x = if c { ref a } else {
ref b };` were accepted: `x` became an owner of `a`'s buffer on one path, and
both `x` and `a` released it (a double free). And an `abs` binding of `if c {
ref a } else { ref b }` froze neither `a` nor `b`, so `drop(a)` while the
binding lived was accepted and the binding read freed memory.

The second is in the rewrite of a nested `?` (REQ-CLEAN-0047). A conditional
with a `?` in an arm that is the value of a field was bound as a whole to a
generated `erg` owner, and the field observed that owner. The field rule
(REQ-VIEW-0098) saw a name, not the arms, and the generated owner was a
participant the program never wrote: on the path of `ref a` it owned `a`'s
buffer.

The decision:

- REQ-VIEW-0094 ([B7] above) is read with `ref x` among the branch values that are views,
  for `x` of a type that is not a scalar (a scalar is a value, ADR-0126). A
  value with such a branch is rejected in every owner position with `E1019`,
  and an `abs` binding or an `abs` field that holds it freezes every `x`, so
  `drop(a)` while it lives is rejected with `E1009`.
- A conditional with a `?` in an arm that is the value of a field of a struct
  literal or of the payload of a constructor stays where the program wrote it,
  when it is the last operand of the literal that holds a `?`. Its arms become
  blocks of their own (REQ-CLEAN-0048), and a `?` that is the value of an arm
  is bound to an owner that the arm declares, which makes the arm fresh
  (REQ-VIEW-0098). The field takes part with its own role: an `abs` field sees
  each arm, an `erg` field receives the value of the arm that ran. A
  conditional followed by a later operand with a `?` is still bound first, so
  that the order of evaluation does not change; it is then an owner position
  like any `erg` binding.

What changes:

- Rejected with `E1019`: `erg x = if c { make() } else { ref a };`,
  `erg x = if c { ref a } else { ref b };`, and an owning field or payload
  whose value is such an `if` or `case`.
- Rejected with `E1009`: `abs view = ref if c { ref a } else { ref b };
  drop(a);` while `view` is used afterwards, and the same with an `abs` field.
- Rejected with `E1160`: `Held { b: if c { make_result()? } else { ref a } }`
  and `Held { b: if c { make_result()? } else { make() } }`, which leaked; the
  message names the `?` payload of the call to `make_result`.
- Accepted and released correctly: `Held { b: if c { check()?; ref a } else {
  ref b } }`, which double freed. The field observes `a` or `b`, both stay
  frozen while `held` lives, and no participant releases anything that another
  owner keeps.

States, for `erg held = Held { b: if c { check()?; ref a } else { ref b } }`:

```text
c true:   held.b observes a      a, b = Active + Frozen   nothing to release
c false:  held.b observes b      a, b = Active + Frozen   nothing to release
check fails: returns early       a, b released at the exit, held never built
```

## 2026-12-10: `ref` of a conditional observes the owner that an arm names

`abs v = ref case k { 1 => p, _ => q, };` was rejected with `E1061`, "moved on
one path": the value of an arm leaves the arm, so `p` was taken as handed over.
Nothing is handed over here. `ref` observes, and it observes the value of the
arm that is taken (ADR-0133, REQ-CG-0036), so on the first path `v` observes
`p` and on the second it observes `q`. Both stay active and frozen while `v`
lives.

- [REQ-VIEW-0109] `ref` of an `if` or a `case` observes what the arm that is
  taken names: `ref case k { 1 => p, _ => q, }` is
  `ref case k { 1 => ref p, _ => ref q, }`. An owner that the arm itself
  declares, or that the pattern of a `case dat` binds, still leaves the arm as
  its value. The pattern of a `case` or a `case abs` binds observers, so an arm
  that names a part of one (`Result.Ok(t) => t.left`) observes the part, and
  the subject keeps it. A conditional that is given to an `abs` field or
  payload is observed in the same way.
- [REQ-VIEW-0118] An arm of an observed conditional that is a block observes
  what the last expression of the block names, as an arm that is one
  expression does, whether that expression is written with a `;` or without;
  a block that ends with an `if` statement observes what the arm of that `if`
  that is taken names (REQ-OWN-0111 in ADR-0153), at every depth. The observer
  takes part in the action with `ref`: it is lent the owner, and the owner
  stays active and frozen while the observer lives, and is released at the end
  of its own scope. How an arm is written does not change who holds the owner.

The other rules of such a value stay: a branch that makes a fresh owner beside
one that names an owner is rejected with the `E1061` of branches that disagree
(REQ-VIEW-0094), now with the message about the binding and not about `p`.
Newly accepted: an `abs` binding and an `abs` field of a conditional whose arms
name owners.

Before REQ-VIEW-0118 (2026-12-23) a block arm handed its owner over:
`abs w = ref case k { 1 => { a; }, _ => { b; }, };` took `a` out of the arm,
although no participant received it, so `a` was never released and `b` was
released in the arm. Newly accepted are the use of `a` after such a `case`
(`E1173` before) and a field in a block arm (`1 => { a.t; }`, `E1061` before).
A `drop` of `a` while `w` lives is still rejected, now with the `E1009` of a
frozen owner instead of `E1173`.

## 2026-12-10: a view of any value is the place it observes

The native form of a view was decided for a `Buffer` only (REQ-CG-0021). A
view of a struct, an enum, a pack or an array was copied: a verb declared
`-> abs T` copied the `T` into a slot of its caller, and an `abs` binding of a
field, an element or such a result copied it again, into the frame or, from
64 KiB on, into a heap block that nothing released. A participant that is
`abs` only observes: no action makes a second value, so there is none to keep
and none to release.

- [REQ-CG-0043] A view of a struct, an enum, a pack or an array is the address
  of the place that it observes, at any size: an `abs` binding keeps the
  address and no copy, and a verb, a role method or an `extern "C"` function
  declared `-> abs T` returns it. An `abs` binding that holds a fresh value
  (REQ-CLEAN-0082) keeps that value in storage of its own.

The participant that a view observes is frozen while the view lives
(ADR-0046, REQ-VIEW-0102), so the place outlives the view.

A view of a `Buffer` is its header, and the header belongs to the participant
that holds the view (REQ-CG-0021). A field, a payload or an element that holds
one kept the address of a header in the frame of a verb instead: a holder that
was returned, or that kept the view of an earlier turn of a loop, read a header
that was gone or written again.

- [REQ-CG-0045] A field or a payload that holds a view of a `Buffer` holds its
  header, three words, and so does an `Option` or a `Result` of such a view. What
  reads the view observes that header, and what stores it copies the header and
  never the bytes.

An enum whose variants carry no payload is one word, its tag, in every binding,
parameter and result. A field or a payload that observed one took that word for
the address of a place: the program read memory that nobody owns, or took the
first variant for a `None`. The participant is frozen while it is observed, so its
tag stays what it is, and an address would tell nothing more.

- [REQ-CG-0069] A view of an enum without payloads is its tag, wherever the view
  is held: in a binding, a parameter, a result, a field or a payload. An `Option`
  or a `Result` of such a view is laid out like one of the enum itself, and
  `None` is told apart from every variant.

An element of an `Array[abs Page, N]` observes a page, as an `abs` field does. The
element was laid out like the page instead: from the second element on, the program
read another place than the one that is observed, unless the page was as large as one
address. What was read was taken for the element, not for the page, so
`abs v = ref if c { page } else { pages[0] };` passed the check and did not build
(2026-12-27, GitHub issue #402).

- [REQ-CG-0088] An element that holds a view is stored like a field or a payload that
  holds one: as the address of the place that it observes, for a `Buffer` as the
  header, and for an enum without payloads as the tag. An array of views is one such
  element after the other. What reads the element, in an arm of a conditional too,
  observes the place that the view observes, and copies nothing out of it.

```text
abs v = ref if c { page } else { pages[0] };
page = abs, observes P1   pages[0] = abs, observes P2   v = abs, observes P1 or P2 itself
```

## 2026-12-24: a box that an arm makes is a fresh owner

`abs page: Page = ref if c { make(count: 1)? } else { make(count: 2)? };` with
arms that make a `Boxed[Page]` observes the contents of a box (ADR-0147,
REQ-STD-0020). The type of the binding is `Page`, so the binding was taken for
a view that has nothing to release, and nobody released the box (GitHub issue #293). The
same program written with `case` was rejected with `E1027`.

Who takes part does not depend on what the binding is declared to see. The arm
makes an owner, the box, and hands it to nobody. The binding observes the
contents in the role `abs`, and the box needs a holder while it does:

- the binding's scope holds the box and releases it once at every exit: its
  contents and its block (REQ-CLEAN-0082);
- an arm that makes a box beside an arm that names one is a mix of a fresh owner
  and a view, `E1061` (REQ-VIEW-0094);
- an `abs` field or payload has no scope that could hold the box, `E1160`
  (REQ-VIEW-0098).

The scope that counts is the one that receives the whole conditional. An owner
that an arm declares outside a nested conditional which names it ends with that
arm, so it is as fresh as an owner that the innermost arm declares
(REQ-CLEAN-0097); before, only the innermost arm was asked.

```text
abs page: Page = ref if c { make(count: 1)? } else { make(count: 2)? };
page = abs, observes the contents   box = Active, of the scope of page
end of the scope, `return`, `?`, `break`, `continue`:   box released once
```

## 2026-12-24: a branch that observes a `String` is a view (GitHub issue #295)

**Turned round on 2027-01-01 by ADR-0156.** A `String` is a value, not a participant, so a
branch that names an observed one gives its text like every other read (REQ-COPY-0034). The rest
of this section describes what held until then.

A `String` is a participant, not a value: a verb that takes it `abs` observes it,
and its owner keeps it. `erg x = p` is `E1019` for an `abs p: String`, and
`return p` is `E1018`. The branches of a conditional were asked another
question, whether the type moves like a struct, and a `String` was missing
there, so `erg x = if a { p } else { q }` made an owner of what the verb only
observed. REQ-VIEW-0094 asks for every branch whether its type is a scalar.
