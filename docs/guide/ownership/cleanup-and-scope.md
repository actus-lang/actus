# Cleanup and scope

Owned values are cleaned up deterministically at scope boundaries. Cleanup is
planned in reverse creation order for live owners and is also considered on
return, `break`, `continue`, typed failure, and branch exit.

Every exit of a scope releases exactly the owners that are live there: the end
of the block, a `return`, a `break` or `continue`, and the failure exit of
`?`. The scopes being left are released innermost first, and the owners of
one scope in reverse order of declaration. The analyzer computes the list of
each exit; code generation only runs it, so a value moved on one path is never
released on another and there is no hidden run-time drop flag (ADR-0125).

The owners of a verb's scope are its `erg` bindings and its `erg` and `dat`
parameters. A `dat` parameter that the verb neither moves nor drops is released
when the verb returns, so `verb inspect(dat config: Config) { }` still releases
the buffers and runs the `Drop` performances of `config`. Each branch block of
an `if` is a scope of its own.

Releasing a value runs the `Drop` performance of its own type first, then
releases each field it still owns in reverse declaration order, recursively.
A `Buffer` frees its storage. An enum such as `Option[Buffer]` releases the
payload of its active variant only, and an array releases its elements, last
element first. `drop(x)` runs the same release where it is written. The performance
takes the whole value, so a field that was moved out of such an owner is given a
new value before the owner ends (`E1175`), as shown in
[partial moves](moves-and-reuse.md#partial-moves-of-an-owner).

Assigning to an owner, to a field (`config.name = Buffer[8];`, also through an
`ins` loan) or to an array element (`slots[i] = Buffer[8];`) releases the value
the place held before the new one is stored. The assigned expression is
evaluated first, so it can still read the old value; then the old value is
released; then the new one is stored. A field that was moved out holds nothing:
the assignment releases nothing and makes the field owned again, and so does
an assignment to a binding whose whole value was moved or dropped
(`finish(data: dat data); data = Buffer[4];`, ADR-0132); the new value is
released once, later, like any other. A binding that is moved on some paths of
an `if` is released at the end of the other paths (see "An owner handed over on
one path" below), so an assignment after the `if` gives it a value again on
every path. An element is
always owned, so a value that holds a resource cannot be moved out of an
element (`E1010`); observe it with `abs` or assign a new value in its place.

A value that no binding receives is released as soon as it is no longer read:
the result of a call that a statement discards (`make();`) at the end of the
statement, and a call that a field or an element is read from
(`pair().a.id`) after that read. A read that takes an owner out of such a
value (`erg left = pair().a;`) hands that owner over and releases the rest of
the value after it. A `?` nested in an expression
(`Pair { a: track(id: one), b: load()? }`) releases, when it fails, every value
the statement already evaluated: the compiler binds those values and the `?`
to hidden owners in evaluation order, and the exit of the `?` releases the
ones that are live. A `?` that runs on one path only, in the arm of an `if` or
a `case` or on the right of `&&` and `||`, stays on its path: it returns, and
releases what is live, only when that path runs, and a skipped arm or right
operand runs nothing. An arm of a conditional value that leaves with `return`,
`break` or `continue` releases the same values
(`Pair { a: track(id: one), b: if late { return spare; } else { two }, }`).
A `?` that cannot return early from where it stands, such
as one in an argument (`print(int: load()?)`), is rejected (`E1016`); bind the
value first with `erg value = load()?;`.

A `Drop` performance receives its value through `ins self` and releases what
it owns in place. It must not build or pass on another owner of its own type:
that owner would be released by the same performance again.

A moved value is removed from the previous owner's cleanup plan. An owner
cannot be cleaned up while a view or a loan of it is live. A failed operation
must leave cleanup in the state described by its ownership contract.

Do not add manual cleanup to compensate for an ownership error. Fix the role,
move, scope of the view, or return contract that produces the invalid state.

Resources that cross a foreign-function boundary need a documented cleanup and
status contract. Keep raw bridge details behind a typed public facade.

## An owner handed over on one path

After an `if` or a `case` the verb goes on with one state for every owner,
because no flag at run time says which path ran. An owner that one path hands
over is therefore held by no path after the conditional, and every path that
does not hand it over releases it. There are two ways to write that
(ADR-0153).

The explicit form writes the release. Every arm that goes on either hands the
owner over or drops it, and the reader sees each release where it happens.
This is the recommended form, and the only one that strict mode accepts:

```actus compiles
verb send(dat packet: Buffer) {}

verb route(dat packet: Buffer, erg urgent: Bool) {
    if urgent {
        send(packet: dat packet);
    } else {
        println(int: 8);
        drop(packet);
    }
}

verb main() {
    erg packet = Buffer[4];
    route(packet: dat packet, urgent: false);
}
```

The short form leaves the `drop` out. It means exactly the explicit form: the
compiler writes `drop(packet);` as the last statement of each arm that still
holds the owner, before the value of the arm when the arm has one, and in an
`else` when the `if` has none. The release runs where that arm ends, before
the owners that the arm declared are released, and not at the end of the verb:

```actus compiles
verb send(dat packet: Buffer) {}

verb route(dat packet: Buffer, erg urgent: Bool) {
    if urgent {
        send(packet: dat packet);
    }
    println(int: 8);
}

verb main() {
    erg packet = Buffer[4];
    route(packet: dat packet, urgent: false);
}
```

Here `packet` is released when the `if` ends, before `8` is printed, on the
path that does not call `send`.

In both forms nothing after the conditional may use the owner (`E1173`); an
assignment gives it a value again. The release that the short form means obeys
every rule of `drop`: where `drop(packet);` at the end of the arm is not
allowed, for example because a view that the arm declared still freezes the
owner, the conditional is rejected (`E1061`) and the message gives the reason.
`actus check --strict` and `actus build --strict` reject the short form
(`E1820`) and say which `drop` to write.

The rule is about owners that the verb holds: `erg` bindings and `erg` and
`dat` parameters. The arms still have to agree on everything else, such as
which fields of an owner are moved when no arm ends the whole owner, and on
the paths that leave a loop (`E1061`).
