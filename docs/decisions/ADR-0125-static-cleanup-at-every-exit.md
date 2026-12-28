# ADR-0125: Static Cleanup at Every Exit

## Status

Accepted.

## Context

ADR-0027 promises deterministic cleanup: every owned resource is released
exactly once, at a point the source text determines. The implementation did
not keep the promise for aggregates (bugs #114, #115, #116, #122, #124, #125):

- a `dat` parameter that the callee neither moved nor dropped was never
  cleaned up, so its buffers leaked and its `perform Drop` never ran;
- a struct owner had no cleanup of its own: neither a scope end nor an
  explicit `drop` released its fields or ran their drop contracts;
- an enum that holds a resource in its payload, such as `Option[Buffer]`, was
  never cleaned up;
- code generation built one cleanup per verb and matched it to bindings by
  name, so a value moved on one path could be released again on another, and
  the blocks that continue after an `if`, a `loop` or a `for` released nothing.

Other languages solve the last point with drop flags: a hidden run-time bit
per value records whether it is still owned, and the cleanup tests the bit.
Actus does not need one. The ownership rules already reject every program in
which a binding may or may not be owned: the branches of an `if` or a `case`
and the exits of a loop must leave each binding in the same state (`E1061`,
ADR-0016). At every point of an accepted program the set of live owners is
therefore known at compile time, and a hidden flag would only hide what the
source already states.

## Decision

### Every exit releases what is live there

[REQ-CLEAN-0022] A scope is left through one of its exits: the end of its
block, a `return`, a `break` or a `continue`. Each exit releases exactly the
owners that are live at that exit, in this order:

1. the scopes being left, innermost first;
2. inside one scope, the bindings in reverse order of declaration.

[REQ-CLEAN-0023] The semantic analyzer computes the list for each exit from
the same ownership state that it checks moves with, after the expressions of
the exit statement have been analyzed: a value that the operand of a `return`
moves is not live at that `return`.

[REQ-CG-0007] Code generation executes these lists and derives nothing itself;
a list names its bindings by identity, never by name.

[REQ-CLEAN-0024] There is no drop flag and no other hidden run-time ownership
state.

[REQ-CLEAN-0025] An exit inside a branch has its own list. A branch that
leaves the verb with `return` after moving a value does not affect the list of
the code that follows the branch, because that code is reached only by the
other branches.

### Owners

[REQ-CLEAN-0026] The owners of a scope are its `erg` bindings and the `erg`
and `dat` parameters of its verb.

An `abs` view and an `ins` loan own nothing and are never cleaned up. A
binding that was moved or dropped is not live. A binding that was moved in part
(ADR-0046) is live for the fields it still owns.

### Cleanup of a value

[REQ-CLEAN-0027] Cleaning up a value means, in this order:

1. its own drop contract (`perform Drop`), if its type has one;
2. its fields that it still owns, in reverse order of declaration, each
   cleaned up by this same rule;
3. for a `Buffer`, releasing its storage; for an `Arena`, releasing the arena.

[REQ-CLEAN-0028] An arena is released in one bulk step (ADR-0030): it is
emptied, so every placement in it ends at once.

[REQ-CLEAN-0029] Its storage is a fixed slot of the verb on every back end,
emptied when the arena is built and when it is released, so an arena declared
in a loop reuses the same storage on each iteration.

[REQ-CLEAN-0030] A value placed in an arena is an owner of its own and is
released by its binding like any other owner.

[REQ-CLEAN-0031] A large aggregate (64 KiB or more) is held in a heap block of
its own; when its value moves by being copied into the storage of another owner
(a struct literal field, a field or an element it is stored into), its block is
freed after the copy, and the destination releases the parts.

[REQ-CLEAN-0032] An enum is cleaned up by its active variant: the variant tag,
which the value already carries, selects the payload to clean up, and a
variant without a resource does nothing. The tag is part of the value, not a
hidden flag.

[REQ-CLEAN-0033] An array is cleaned up element by element, last element first.

[REQ-CLEAN-0034] `drop(x)` runs the same cleanup at the point where it is
written and ends the ownership of `x`.

### Assignment releases the value it replaces

[REQ-CLEAN-0035] An assignment to an owner, to a field of an owner or of an
`ins` loan (`c.b = ...`, `c.inner.b = ...`) or to an array element
(`xs[i] = ...`) releases the value the place held, by the rule above, before it
stores the new one.

[REQ-CLEAN-0036] The order is fixed: the assigned expression is evaluated
first, then the old value is released, then the new value is stored. An
expression that reads the old value, such as
`p.a = Tracker { id: next(t: abs p.a) }` or a struct literal assigned to the
whole owner, therefore reads it before it is released.

[REQ-CLEAN-0037] The analyzer records the release of each such assignment from
the ownership state after the assigned expression, like the other lists:

- [REQ-CLEAN-0038] a field that was moved out before
  (`sink(b: dat c.b); c.b = Buffer[4];`, or `c.b = grow(b: dat c.b)`) holds
  nothing, so nothing is released, and the assignment makes the field owned
  again; the owner is whole again once no moved path is left. An owner with a drop
  contract gets back every part that left before it ends (REQ-CLEAN-0107 in
  ADR-0027);
- [REQ-OWN-0123] an assignment to a field or an element, and the read of an
  element, take part with the value that contains the place when they act, after
  the index and the assigned value were evaluated. A container that was handed
  over or released by then holds no place to store into or to read
  (`b[1] = eat(b: dat b)`, `E1005`; `E1006` for one that was dropped), and so
  does one whose arena ended (`E1079`). Another part of the owner may have left,
  and the assigned field itself may have;
- [REQ-CLEAN-0039] a field of which a part was moved out releases the rest,
  as a partially moved owner does, and is whole again. A field whose type has a
  drop contract ends whole, so the assignment is `E1175` until the part is put
  back (REQ-CLEAN-0107 in ADR-0027; until 2026-12-28 the contract did not run);
- [REQ-OWN-0034] an assignment into a value that was moved out
  (`c.inner.b = ...` after `c.inner` moved) is a use after move;
- an array element is always owned, at a constant and at a run-time index
  alike: the language does not track moves of single elements, so moving a
  value that holds a resource out of an element (`erg b = xs[i]`, a `dat` or
  `erg` argument, a field initializer, a payload, a return, a branch value)
  is rejected with `E1010`. The element can be borrowed with `abs` or replaced
  in place by an assignment.

### Temporaries

[REQ-CLEAN-0040] A value that an expression produces and no binding receives
is a temporary. It is released, by the rule above, as soon as the expression
that last reads it has been evaluated:

- the result of a call, a literal or a constructor that a statement discards
  (`make();`, `Page { body: bytes, };`, also in a branch, and as the value of an
  arm of a `case` that is a statement) is released at the end of that statement;
- a call or a literal that a field or an element is read from (`pair().a.id`,
  `filled()[0u32]`, `Page { body: bytes, }.body`, `Buffer[3][0u32]`) is released
  after the outermost read of the path;
- [REQ-CLEAN-0083] the `Ok` payload of a `?` that a statement discards
  (`load()?;`, also in a loop, a nested block, the arm of a conditional value
  or as an arm of a `case` that is a statement) is released at the end of that statement, on the `Ok` path only: the
  `Err` path hands the error on and has no payload to release;
- [REQ-CLEAN-0098] the value that an arm of an `if` hands over is released where
  the arm ends when nothing receives the value of the `if`, as in an arm of a
  `case` that is a statement: `case k { 0 => if c { page } else { make() }, _ =>
  other(), };`. The arm hands its participant over, as every arm of an `if` value
  does (REQ-OWN-0017), so `page` has left its binding, and no place takes it: it
  is released once on every path. The same holds for the arms of a conditional
  that ends such an arm, at every depth.

- [REQ-CLEAN-0101] a value that an action only reads or observes ends after the
  action: the operand of a comparison (`m == made(k: 1)`, `m == C.Red`, also
  behind a `ref` and as the value of a conditional), and the value whose field
  or element an operand or an `abs` argument is (`see(c: abs parts()[1u32])`).
  Such an action takes nothing out, so the part stays in its value and the whole
  value ends, once, the one that was made last first. A loop over an array reads
  only how many elements there are, so an array that nothing holds ends before
  the first turn (`for erg i: u32 in parts()`).

  A comparison is an action whose two participants stay as they are. The value
  that a call hands over into it is Active until the comparison has read it, and
  the verb that writes the comparison is the only one that knows it. (GitHub
  issue #347: the value of an operand and the array of a loop never ended, and
  an array ended before the call that observed one of its elements, which then
  ended a second time.)

[REQ-CLEAN-0041] The analyzer records each temporary with the expression after
which it is released; code generation keeps the temporary's value until then
and runs the release there.

[REQ-CG-0073] A call that is a statement is lowered as the expression that it
is, whatever performs the action: a verb of the program, a constructor or an
action of the language (`size_of[T]();`, `Arena[64]();`, `copy(value: abs x);`).
Only a verb that gives nothing back is lowered without a value. Who performs an
action does not change what becomes of the participant that it hands over: here
nobody receives it, so a number is forgotten and an owner ends with the
statement, an arena at once. (GitHub issue #335: only the verbs of the program
and a list of names were known to give a value, so every other action passed the
check and no back end built it.)

[REQ-VIEW-0040] A `case` on a call (`case dat make()`) is rejected (`E1050`), so
it produces no temporary. (2026-12-11: so was the view of a call,
`f(x: abs make())`, as `E1016`. REQ-OWN-0105 accepts it.)

### A `?` nested in an expression

A `?` inside an expression (`Pair { a: track(id: one), b: load()? }`,
`count()? + count()?`) leaves the verb in the middle of a statement.

[REQ-CLEAN-0042] Before analysis the statement is written as the same steps
one per statement: each operand that is evaluated before the `?` and produces a
value is bound, in evaluation order, to a generated `erg` local, then the `?`
itself is bound to one, and the statement reads those locals. The order of
evaluation does not change (ADR-0133, REQ-CG-0038): the read of a scalar is
such an operand, and a place that names a participant stays (REQ-CG-0039).

[REQ-CLEAN-0043] The generated locals are ordinary owners, so the exit list of
the `?` releases exactly the values already evaluated, and a generated local
the statement moves is not released again.

[REQ-CLEAN-0044] This applies to the operands that are always evaluated: the
payload of an enum constructor, the fields of a struct literal, the operands of
an arithmetic or comparison operator, the left operand of `&&` and `||`, the
condition of an `if` (the first one of an `else if` chain), the subject of a
`case`, the bounds of a `for`, the target and the value of an assignment and
the operand of a field read, an index, a cast, a borrow or a unary operator.

[REQ-CLEAN-0045] A value that a nested `?` yields lives in its generated local
until the end of the scope, like any owner.

[REQ-CLEAN-0046] A `?` that runs on one path only is not moved off its path
(bug #130). `l && r` with a `?` in `r` is written `if l { r } else { false }`,
and `l || r` is written `if l { true } else { r }`, so `r` is still evaluated
only when `l` does not decide the result.

[REQ-CLEAN-0047] A conditional with a `?` in an arm is bound as a whole to a
generated local, after its condition, unless it is already the value of the
statement.

[REQ-CLEAN-0048] Each arm is then a block of its own: an arm written as an
expression becomes a block, an arm whose value is a `?` binds it to a
generated local (`{ erg v = load()?; v }`), and the block is rewritten like any
other, so every `?` is a statement of the arm.

[REQ-CLEAN-0096] The `if` statement that ends a block arm of a `case` is the
value of the arm (REQ-OWN-0111), so with a `?` on one of its paths it is
written as the value `if` that it is: each of its arms ends in the value that
it hands over, with or without its `;`, and REQ-CLEAN-0048 holds for it. The
participant that such an arm makes is handed to the same receiver as the one of
an arm that is no `if`, and a `?` that fails there ends what the arm and every
scope around it holds. An arm that leaves on every path hands over nothing and
stays a statement. Before, the program passed `check` and ended the build in an
internal error, and behind a `ref` a fresh owner made there was taken for a
view (`E1061`).

[REQ-CLEAN-0049] An `else if` whose condition or arms hold a `?` becomes an
`else` block holding the inner `if`, so its condition is evaluated, and its `?`
returns, only when the earlier conditions failed. In a conditional whose value
an owner receives, only a `?` in the condition splits the chain, and the inner
`if` is then the value of the `else` block; a `?` in an arm stays in its arm
(bug #219, below).

[REQ-CLEAN-0050] The lowering splits an arm at each `?` statement: the `Err`
path returns with the exit list of that `?`, which releases the owners of the
arm and of every enclosing scope, and the `Ok` path continues the arm, whose
value reaches the merge from its last block.

[REQ-CLEAN-0051] The arm that is not taken runs nothing, on both back ends.

[REQ-TYPE-0010] What cannot return early from where it stands is rejected with
`E1016` instead of being lowered: a `?` in an argument of a verb, a method or
an intrinsic (an argument must be a place its role binds, with or without a
`?`) and in a `case` guard.
The fix is to bind the value first, `erg value = load()?;`.

[REQ-CG-0008] The expression lowering no longer accepts a `?`: one that reached
it would use the whole `Result` as its value and never return, so it is an
internal error.

[REQ-CLEAN-0052] A drop contract receives its value through `ins self` and
must not take ownership of it again: a contract that builds or passes on an
owner of the same type would run itself without end. The same holds through
every release the contract starts: it is rejected with `E1157` when the
release walk of an owner that ends inside it, or inside a verb it reaches on
the resolved call graph, or inside the drop contract of such an owner's
parts, holds a value of the contract's own type, as the value itself, an
owned field, an enum payload or an array element.

[REQ-CLEAN-0092] The release of a value ends what the value holds: a struct its
owned fields, an enum the payloads of its variants, and a type of the language,
such as an array or an `Option`, its type arguments. It ends nothing that a
view in it observes, and no type argument of a struct or an enum that none of
its fields or payloads has the type of.

A contract releases the resources it is responsible for in place.

### 2026-12-08: a drop contract that starts itself again is rejected (bug #208)

REQ-CLEAN-0052 had no check, so a drop contract that built an owner of its own
type was accepted and never finished. The model says why it must be rejected.
The drop contract of `T` is the last action of an owner of `T`: the owner takes
part only as `ins self`, lent to the action, and is gone when the action ends.
A new owner of `T` whose end lies inside that action has the same last action
waiting at its own end, so the action starts itself again before it ends, and
the ending never ends. Which participant carries the new `T` does not change
this: a local `erg` owner, a temporary or a discarded call result, a value
handed on with `dat` to a verb whose parameter is released at its end, a copy
built from the fields of `self`, a struct, enum or array that holds a `T`, or
an owner of another type whose own drop contract makes a `T`. Each of them ends
inside the action that is ending `T`.

The analyzer therefore follows every release a drop contract starts: the exit
lists, explicit drops, replaced values and temporaries of its body, of every
verb it reaches on the resolved call graph (REQ-TYPE-0012), and of the drop
contracts of the values those releases end. When the release walk of one of
them (the section "Cleanup of a value" above) holds a `T`, the program is rejected with
`E1157` at the place in the contract that creates or receives that owner, and
the message names `T` and that place. Lending is not a release: a verb that the
contract passes `self` or a field of it with `ins` or `abs`, such as the
standard library's `file_close(self: ins self)`, releases nothing of `T` and
stays valid. Handing `self` itself on with `dat` is still `E1082`, because that
is the loan escaping its call. A contract that reads `self` and owns values of
other types is unchanged. A contract that would start itself again only on
some values, for example behind an `if` on a field of `self`, is rejected as
well: whether an ending ends follows from the text, not from the values, for
the same reason that drop flags are rejected below.

### 2026-12-09: a generic verb on the path of a drop contract (bugs #229, #230)

The walk of REQ-CLEAN-0052 entered a generic verb as it is declared, with
its type parameters, and did not enter at all a generic verb whose call
writes its type arguments (`consume[Node](...)`). A drop contract of `Node`
that writes `consume[Node](x: dat Node { id: 2, });`, where
`verb consume[T](dat x: T) { }`, was therefore accepted by `actus check`.
The model decides. The new `Node` takes part in the action `consume` as
`dat`: it is handed over, and `consume` releases its `dat` participant at
its end. So an owner of `Node` ends inside the action that is ending a
`Node`, exactly as when the contract hands it to `verb sink(dat t: Node)`.
That the verb calls its participant's type `T` does not change which
participant it is or what happens to it.

The walk now enters a generic verb with the type arguments of the call that
reaches it, read through the caller's own type arguments when the caller is
generic too, and compares the released types after substitution. These
programs are rejected with `E1157`: the contract hands a new `Node` to a
generic verb that releases it, with the type argument written or inferred,
directly or through a verb it calls (`again` in the message); the generic
verb hands it on to another generic verb or keeps it in a `Box[T]` that it
releases; the contract hands a `Box[Node]` to one; and the contract calls,
with its type arguments written, a generic verb whose body ends a `Node`
(`spawn[Int](x: abs 1)`), which the inferred spelling `spawn(x: abs 1)`
already was. Lending is not a release: `look[Node](x: abs self)` and
`mend[Node](x: ins self)` stay valid, and so does handing a generic verb an
owner of another type. A generic verb that calls itself with its argument
wrapped (`grow[Box[T]]` inside `grow[T]`) is entered once more from inside
itself and no further: each further round releases the values of the round
before it wrapped in the same declarations, so it ends no declaration that
the first two rounds do not, and the search ends.

None of these programs ran. Code generation bound the generic calls of
verbs to their specializations but not those of performed methods, so a
drop contract or another role method that called a generic verb stopped
the build with an internal error (bug #230). It now binds them in performed
methods as in verbs, so a drop contract that hands a generic verb an owner
of another type builds and runs, and its argument is released once.

### Rejected alternative: drop flags

A run-time flag per value would accept programs that move a value on some
paths only. It was rejected because it adds state that no source line shows,
costs memory and a branch at every exit, and makes the point of release depend
on the path taken instead of on the text. A program that needs different
ownership on different paths writes the difference: it drops the value
explicitly on the path that keeps it.

## Consequences

- A `dat` parameter is released at the end of the callee unless the callee
  moves it on. Library code that relied on the leak is corrected.
- Cleanup has one source of truth, the analyzer's exit lists, for the LLVM and
  the Cranelift back end alike.
- Each rule above has native tests on both back ends that run under a memory
  checker and assert no leak, no invalid free and the order of drop output.
- The formal model of ownership (phase 57) proves the claim this decision
  rests on: in an accepted program the live owners at every exit are static.

### 2026-12-05: a qualified type kept its drop contract from running (bug #190)

The release of a payload that a `case dat` arm discards with `_` (REQ-CLEAN-0001,
REQ-CLEAN-0032) looks the drop contract of its type up by the identity of the
type. A type written with a qualifier (`Result[m::Token, Int]`) resolved to the
module that declares it, while the drop contract of the program is keyed by the
copy of the declaration that the program holds, so the lookup found no contract:
the arm discarded the payload without running its `Drop`, and a standard-library
`File` written `fs::File` stayed open. A type has one identity in a program: the
layouts, the drop contracts and the releases are keyed by the declaration of the
program, whichever way the type is spelled. Programs that wrote the type without a
qualifier are unchanged.

### 2026-12-08: a drop flag for `abs` bindings was added and removed (bugs #202, #207)

REQ-CLEAN-0024 was broken by the fix of bug #202 (ADR-0146 [B8]). To release
a fresh buffer that an `abs` binding holds, that fix accepted an `if` or
`case` whose branches make a fresh owner on some paths and yield a view on
others, and kept a one-byte run-time flag that the fresh branches set and the
release at the scope end tested: a drop flag. Bug #207 restores the rule from
the model instead. The two paths leave the binding in different states, a new
owner to release on one and nothing on the other, so the program is rejected
with `E1061`, as every join that disagrees is, and the program writes the
difference (for example an `erg` binding that owns the fresh buffer and an
`abs` binding that views it or the other buffer). Code generation keeps no
flag, and a codegen test lowers moves on every branch, moves on a path that
returns, loop exits, an enum payload and held fresh owners and checks that
every release is unconditional or tests only the variant tag of the value it
releases (REQ-CLEAN-0024).

### 2026-12-08: the value of an `else if` chain with a `?` (bug #219)

`erg x = if f { 1 } else if g { 2 } else { check()? };` was rejected with
`E1025` ("expected `Int`, found `Void`"). REQ-CLEAN-0049 turned the `else if`
into an `else` block that held the inner `if` as a statement, and a block that
ends with a statement yields nothing. Only a `?` in the condition of the
`else if` needs the split: it must run after the earlier conditions failed. A
`?` in an arm already runs only when its arm is taken, and the arms of an
`else if` chain are prepared one by one like the arms of any conditional value
(REQ-CLEAN-0048). So, for a conditional whose value an owner receives, the
chain is split only for a `?` in a condition, and the inner `if` is then the
value of the `else` block. The program above, the same with the `?` in a
middle arm, and `erg x = if f { 1 } else if flag()? { 2 } else { 3 };` are
accepted; each yields the value of the arm that ran, and a `?` returns early
with the exit list planned for it.

### 2026-12-09: the payload of a `?` statement was never released (bug #221)

`load()?;` takes part in the verb as an action whose result no participant
receives: on the `Ok` path the payload is a fresh owner that no binding takes,
exactly as the result of `make();` is. The lowering of a `?` statement jumped
on without releasing it, so an owned payload (a `Buffer`, a struct holding one,
a type with a drop contract) leaked on both back ends, and a drop contract of
the payload never ran. The analyzer now records that payload as a temporary of
the statement (REQ-CLEAN-0083), and code generation releases it at the end of
the statement on the `Ok` path, in a block, a loop and the arm of a conditional
value alike. A payload that holds no resource (a scalar) is not a temporary
and nothing changes for it. Because the payload is now released, a verb that
a drop contract reaches and that discards a `?` payload of the contract's own
type is rejected with `E1157` (REQ-CLEAN-0052), as the same verb is already
rejected when it writes `make();` or `erg n = load()?;`.

### 2026-12-09: a type parameter was taken for the contract's type (bug #223)

The release walk of REQ-CLEAN-0052 read the payloads of `Result[T, E]`, the
fields of a generic struct and the payloads of a generic enum as they are
declared, with their parameters, and compared types by spelling. A drop
contract of a program type named `T` that ends a `Result[Int, Int]` was then
rejected with `E1157`: the walk met the parameter `T` of `Result` and took it
for the program's `T`. The same held for `E`, for the parameters of `Option`,
and for a program type spelled like a parameter of a generic type of the
program. The model decides what ends: the participant that ends inside the
contract is a `Result[Int, Int]`, and the values its end releases are two
`Int`s; no owner of `T` takes part. The walk now reads the parts of a generic
type with its arguments in place of its parameters, a type parameter names no
declaration, and types are compared by their canonical identity (ADR-0108,
ADR-0141), so a `T` of another module is another type. Such contracts are
accepted. A value whose type arguments hold the contract's own type, such as
`Result[T, Int]`, `Option[T]` or `Box[T]`, still ends a `T` and is still
rejected.

### 2026-12-09: the heap block of a large aggregate is released once (bug #236)

```actus
erg x = L { a: 1, pad: Array[u8, 70000](), };
x = make(n: 2);
```

`x` is the active owner (`erg`) of a large aggregate, which code generation
keeps in a heap block of its own (REQ-CLEAN-0031). The assignment gives `x` a
new value; the value `x` held takes part in no later action, so it ends at the
assignment (REQ-CLEAN-0021). Analysis plans that release only for a value that
holds a resource, and a plain large aggregate holds none, so the old block
leaked. The block is a fact of the representation, not of the model, and the
release that the model asks for is the end of the old value: code generation
now runs it. Three more places lost a block the same way. A verb that returns
a large aggregate copied it into its caller's return slot and never released
the block it copied from: the participant was handed over, but its storage
stayed behind. A call result lived in the caller's return slot, which the next
call overwrites, and a block parameter of a loop, an `if` or a `case` that
carried an owner's value did not know that the value owned a block, so the
owner was never released after the loop or the branches.

[REQ-CLEAN-0084] The heap block of a large aggregate is released exactly once:
by the end of the scope of the owner that holds it, by an assignment that gives
a new value to an owner that holds its value, or by the `return` that hands the
value to the caller once the value is in the caller's return slot. An owner
whose value was moved or dropped holds no block, and an assignment to it
releases nothing (REQ-CLEAN-0055).

[REQ-CG-0026] Every owner of a large aggregate holds a heap block of its own.
A value that has none, such as a call result in the caller's return slot, a
parameter, or the merge of arms that do not all hand over a block, is copied
into a new block when an owner takes it. A block parameter of a loop, an `if`
or a `case` that carries an owner's value owns the block when the value before
it owned one, and the merge of an `if` or a `case` value owns the block when
every arm hands over one.

The literal of bug #245 that was copied into the old block of an owner that
holds its value is now given to the owner like any other value, and the old
block is released. No program changes its check result.

Known limits, reported separately: a `dat` parameter of a large aggregate is
never released by the verb that receives it, and the arms of an `if` or a
`case` value that do not all hand over a block (a literal in one arm, a call in
another) leak the blocks of the arms that had one.

### 2026-12-09: a `dat` parameter of a large aggregate owns its block (bug #248)

```actus
verb eat(dat l: L) { println(int: l.a); }
eat(l: dat x);
```

`eat` takes `l` as `dat`: the caller hands the participant over, and from the
call on `eat` is its owner. The caller's `x` is moved and releases nothing, so
the end of `l` at the exits of `eat` is the only place left to release the
value. Code generation passed a large aggregate as a pointer to storage that
the callee did not know it owned, and the block leaked. Code generation now
hands the callee a block of its own and treats the parameter as the owner of
that block.

[REQ-CG-0027] A large aggregate that a callee takes over, as a `dat` or an `erg`
participant, is handed to it in a heap block of its own. The block of an
owner, a literal or a parameter that was taken over goes over as it is; a value
that has none, such as a call result in the caller's return slot, is copied
into a new block first. The parameter
owns that block (REQ-CG-0026): the exits of the callee release it, a move
hands it on, and a `return` of the parameter releases it once the value is in
the caller's return slot (REQ-CLEAN-0084). This also holds for a `dat` argument
of a bridge to C, which receives a block of its own.

No program changes its check result.

### 2026-12-09: every arm of a large `if` or `case` value hands over a block (bug #249)

```actus
erg x = if c > 0 { L { a: 3, pad: Array[u8, 70000](), } } else { make(n: 4) };
```

`x` becomes the owner of the value of whichever arm runs. The literal arm
hands its value over in a block of its own, the call arm in the caller's
return slot, which has none. The merge owned a block only when every arm
handed one over, so here it owned none, `x` copied the value into a new block,
and the literal's block was never released on its path.

[REQ-CG-0028] When one arm of an `if` or a `case` value of a large aggregate
hands over a heap block, every arm does: an arm whose value has none, such as
a call result in the caller's return slot, copies it into a new block at the
end of the arm, and the merge owns the block on every path (REQ-CG-0026). Arms
none of which hands over a block are left as they are, and the owner that
takes the merge copies it once.

No program changes its check result.

### 2026-12-09: an enum constructor releases the block of a large payload (bug #250)

```actus
erg e = E.A(L { a: 1, pad: Array[u8, 70000](), });
```

The literal moves into the payload of `e`, and `e` is its owner from then on. An enum value keeps its
payload in its own storage, so the constructor copies the bytes of the large
struct there; the heap block the literal was in is left behind, and no owner
releases it, because the participant now lives in `e`. Code generation now
releases that block once the payload is copied, as a struct literal does for a
large field (bug #127). The same holds for a binding moved into a variant, for
`Option` and `Result` constructors and for every large field of a variant with
named fields.

The constructor also copied as many bytes as the payload area holds, which is
the size of the largest payload of any variant. A payload of a smaller
variant, such as `A(L)` beside `C { l: L, n: Int }`, was read past its end.

[REQ-CG-0029] An enum constructor whose payload, or a field of whose payload,
is a large aggregate in a heap block of its own releases that block once the
bytes are in the enum's storage. A payload stored as an address (an `abs`
view) and a value that owns no block, such as a call result in the caller's
return slot, release nothing (REQ-CLEAN-0084).

[REQ-CG-0030] An enum constructor copies the payload's own size into the
payload area, never more than the area holds; the rest of the area is left as
it is.

No program changes its check result.

### 2026-12-09: the value a field read starts from took no part in the action (bug #252)

A field read of a value that no binding holds, such as `wrap(b: dat buf).n`
or `W { b: buf, n: 3, }.n`, was checked by its type and its field only. The
call or the literal that the read starts from was never analysed, so the
participants it names took no part in the action: `wrap` received `buf` in
the role `dat`, but `buf` stayed Active for the analyzer and was read and
released again after the temporary that held it had released it (a use after
free and a double free under valgrind); a literal moved nothing, a name it
used did not have to exist, and its temporary was never released.

The read now analyses the value it starts from like any other value, with the
rules that already hold for it: a `dat` or `erg` argument is handed over and
its source is Moved after the call (REQ-OWN-0006, REQ-OWN-0039), and a struct
literal takes its move-only sources into the new aggregate (REQ-COPY-0002).
A struct literal read through a field is a temporary like a call read through
a field, released once after the outermost read (REQ-CLEAN-0040,
REQ-CLEAN-0041).

States, for `erg buf = Buffer[4]; erg n = wrap(b: dat buf).n;`:

```text
before the statement:   buf = Active
after the call:         buf = Moved        temporary W owns the buffer
after the read of .n:   temporary released, n = 3
```

Newly rejected: a program that uses the source of such a call or literal
again (`erg n = wrap(b: dat buf).n; drop(buf);` is `E1005`), and one whose
call or literal names something that does not exist or passes an argument in
a role the callee does not take. No such program is in the standard library,
the downstream application or the examples. A field read that the analysis could not type before
it analysed the call, such as the result of the generic `place`, keeps its
`E1031`.

### 2026-12-10: a drop contract runs wherever an owner of its type ends (bug #266)

A module that declared `open struct Node` and performed `Drop for Node`
without `open` ran the contract for owners that ended inside the module and
not for owners that ended in an importer. The importer's owner was released
without its last action, with no diagnostic and no output.

The action is the end of an owner's scope. Its one participant is the owner
(`erg`); the drop contract performs its last action and receives the value in
role `ins`, lent and never taken again (REQ-CLEAN-0052). `open` decides what an
importer can name. The importer never names the contract: the cleanup walk
calls it. So visibility has nothing to decide here, and the same value must not
end in two ways depending on the module that holds its binding.

[REQ-CLEAN-0087] A drop contract runs at the end of every owner of its type,
in every unit of the compilation plan, whether or not its `perform` is `open`.
An importer that receives an exported type, by importing the module or by
selecting the type, receives its drop contract with it; `open` on a
`perform Drop` decides only whether an importer can name it.

States, for `erg node = types::Node { value: 2 };` in the importer:

```text
before the end of the scope:   node = Active
the contract runs:             node lent as ins self, prints 2
after:                         node = Ended, storage released
```

No program is newly accepted or rejected. A program whose importer held an
owner of such a type now runs the contract where it was skipped. Every drop
contract of the standard library is `open`; no example or test relied on the
skipped contract.

### 2026-12-10: a participant leaves the storage of its old owner (bug #282)

`erg t = s.o;` hands the field over: before it `s.o` is active in `s`, after it
`s.o` is moved and `t` is active. Where `t` is held was not said, and an enum, or
any value that a `return` or an arm of an `if` or a `case` handed over, stayed
in the storage of `s`. The old owner still writes and releases that storage:
an assignment `s.o = ...` changed `t`, and when `s` was held in a block of its
own (a struct of 64 KiB or more, or the contents of a box) the block was
freed while `t` was still read.

- [REQ-CG-0034] A struct, an array or an enum that moves out of a field or an
  element is held in storage of its new owner, the binding, the result or
  the value of the conditional, before anything writes, releases or frees
  the storage of its old owner.

No program changes its check result.

### 2026-12-10: a place takes the payload of a `?` (bugs #272, #273)

`k = load()?;` is one action on `k` and one way out of the verb. On the `Err`
path the verb ends while `k` still holds its old value; on the `Ok` path `k`
gives its old value up and is active with the payload. Two cases did not
follow this. In a loop, what came round to the next iteration was the old
value that the assignment had already released, so it was released again. When
the place was a field (`s.k = load()?;`) the analysis planned no exit list for
the `Err` path and the program did not build.

- [REQ-CLEAN-0088] An assignment whose value is a `?` leaves the verb on the
  `Err` path with the exit list of that `?`, in which the place is in the
  state it had before the assignment. On the `Ok` path the place, a binding, a
  field or an element, takes the payload like any other assigned value, and
  holds it on every path and in every iteration that follows.

REQ-CG-0026 now also says when the payload of an enum is given a block: a
payload that an owner takes with a `?` or a `case dat` is already in storage
that belongs to the verb, the enum's own, and stays there. When a later
statement assigns to the owner, the value that replaces it is in a heap block,
so the payload is copied into one when it is bound and the owner holds a block
on every path.

No program changes its check result.

### 2026-12-10: the whole value of an `ins` participant is replaced (bug #274)

```actus
verb reset(ins page: Page) { page = Page { count: 0, title: Buffer[1], }; }
```

`page` is lent to `reset` and comes back to its owner: after the call the
owner holds what the verb left in the place, and the owner releases that value
once. The value the place held before the assignment is in the hands of
`reset` when it is replaced, and nobody else can reach it afterwards. The
assignment is therefore where it ends. It was never released, with its drop
contract, when the place was a struct, an array, an enum or a `Buffer`.

- [REQ-CLEAN-0089] An assignment to a participant lent with `ins` releases the
  value the place held, by REQ-CLEAN-0035, and stores the new one; the place
  still belongs to the caller. The place of a `Buffer` is its handle: the
  handle stays the caller's, and the bytes it held are released.

A drop contract that assigns to its whole `self` starts the release of a value
of its own type, so REQ-CLEAN-0052 rejects it with `E1157`, also when a
generic verb or a verb of another module that it lends `self` to does so
(REQ-CLEAN-0086). The program was accepted before, when the old value was
leaked. No other program changes its check result.

### 2026-12-10: an owner taken out of a value that nothing holds

```actus
erg node = pair().left;
```

`pair()` makes a `Pair`, and nothing holds it. The action takes one owner out
of it, `left`, and hands it to `node`. The rest of the `Pair` is still a value
that nothing holds, so REQ-CLEAN-0040 says when it ends: with the expression
that last reads it. It was never released.
Only a read that yields a scalar (`pair().count`) released the value it read.

- [REQ-CLEAN-0090] A field read of a value that nothing holds, such as the
  result of a call or a struct literal, that yields an owner takes it out of
  that value. The rest of the value is
  released as a partly moved owner (REQ-CLEAN-0019) when the read is evaluated. A
  value with a drop contract gives no part away, because it ends there and nothing
  can put the part back (`E1175`, REQ-CLEAN-0107 in ADR-0027).
  What the read yields is an owner like the result of a call: a binding, an
  assignment, a field, a payload or an `erg` or `dat` argument receives it, and
  a statement that discards it releases it with the rest. What may be read is decided as for a value that a binding holds: an
  `erg` field leaves (REQ-OWN-0084), an element stays in its array
  (REQ-OWN-0056), and a view gives nothing away (REQ-VIEW-0100). An `abs`
  binding only observes, so it takes nothing out: until 2026-12-28 it held what
  could leave, and the value ended without its contract. It is `E1010` now
  (REQ-VIEW-0127 in ADR-0046).

A branch of an `if` or a `case` that takes an owner out of such a value yields
a fresh owner. No other program changes its check result.

### 2026-12-10: an arm that leaves in the middle of a statement

```actus
erg pair = Pair { left: node(), n: if k == 1 { return 7; } else { 4 }, };
```

`node()` is evaluated first. When `k` is 1 the arm leaves the verb, and the
value that `node` made belongs to nobody: no literal was made that would hold
it. It was never released. The same holds for an argument, for a payload, for
`break` and `continue`, and for a `?` in an arm.

- [REQ-CLEAN-0091] A value that a statement has made belongs to the statement
  until the action it is made for acts, or the literal or the constructor that
  takes it is complete. A part that leaves the verb or the loop before that, an
  arm of a conditional value with a `return`, a `break`, a `continue` or a `?`,
  releases it by its exit list.

Before analysis such a value is bound to a generated `erg` local, like the
operands before a nested `?` (REQ-CLEAN-0042, REQ-CLEAN-0043), and so is the
owner that a field or a payload before the arm takes over. The literal or the
constructor takes the locals over once all of its parts were evaluated. No
program changes its check result.

A `?` in an arm of a conditional value that stands in an argument
(`f(n: if c { s? } else { 0 })`) passed `check` and did not build. It is a
statement of its arm (REQ-CLEAN-0048), as in a field.

A `?` in the right operand of `&&` or `||` hands its `Result` over on one path
only. REQ-CLEAN-0046 writes it as an `if`, and the rule of an `if`
(REQ-OWN-0013) rejected it with `E1061` also when the `Result` owns nothing
that an exit releases. The operator's own rule, REQ-OWN-0018, holds: only an
owner of a resource has to be in one state on both paths. `if c && s? > 2` with
an `s` of type `Result[Int, Int]` is accepted, and `s` is moved after it; with
a `Result` that holds an owner it is `E1061`. A `?` inside an arm of an `if` or
a `case` moves the `Result` in that arm, so the branches have to agree
(REQ-OWN-0013), as for any other hand-over.

## 2026-12-11: a large value that a view observes

- [REQ-CLEAN-0093] A value that owns no resource and that nothing holds may be
  observed by a field or a payload (REQ-VIEW-0098). A literal of 64 KiB or more
  is in a block of its own, like every value of that size, and the body that it
  is made in owns the block: the body of the verb, or of the innermost loop,
  where each turn makes the value again. The body releases it on every way out:
  at its end, at a `break` or a `continue`, and at a `return` or a `?` that
  leaves the verb. No participant released it before.

## 2026-12-11: a large value that a C function takes over

An `erg` or `dat` participant of 64 KiB or more is handed over in its block, and
the verb that takes it over releases the block. A C function reads the value at
the address that it is given and knows nothing of the block, so nothing released
it.

- [REQ-CLEAN-0095] The block of a large value that a C function takes over is
  released after the call, by the verb that calls it.

## 2026-12-24: a field without bytes

A struct without fields may have a drop contract, for example a mark that
reports the end of an action. A local of such a type was released, but a field
of it passed the check and no back end built the release, because a field of
size zero was refused as the place of one (GitHub issue #343).

- [REQ-CLEAN-0100] A field, a payload or an element of a type without bytes is
  released like every other one: its drop contract runs once, in the place that
  the order of the release gives it. The contract belongs to the participant,
  not to the bytes that it takes in its owner.

## 2026-12-26: what a value of a type holds

- [REQ-CLEAN-0103] A type holds a resource when a value of it holds one: in a
  field or a payload of its declaration, read with the arguments of the type, or
  as an element of a type of the language. An argument that no field and no
  payload has is a name in the type and no participant, so a value of
  `struct Row[T] { n: Int, }` holds nothing to release as a `Row[Buffer]` either,
  and the paths of a conditional may end one apart. The question ends for every
  type that the check accepts, because a type whose value holds a value of the
  same declaration is `E1044`. A type may name a larger one of its own
  declaration as an argument, `struct N[T] { v: T, erg w: Row[N[P[T]]], }`; the
  search does not enter it. (GitHub issue #376)
