# Case and branch ownership

Ownership is checked independently on every `if`, `case`, and loop path. Paths
join only when their resulting ownership states are compatible.

A diverging branch such as `return`, `break`, or `continue` does not contribute
a value to an expression branch join, but its cleanup still runs for values
that remain live on that path.

A loop body is one path that runs again. A value that is declared before the loop
and moved inside it must therefore leave the loop on that path, with `break` or
`return`; otherwise the next iteration repeats the move and the compiler reports
`E1005` at the move. A `continue` after the move counts as the next iteration.

A `case` on a subject without `dat` takes a read-only view of its owner, and
the view lasts for the case and nothing longer. Inside the case the owner is
frozen, so an arm cannot move or drop it, but an arm may view another field of
it with `abs`. When the case ends, the views of the subject and of its arms end
with it, the owner is mutable again, and it can be moved or dropped: an arm that
read another field leaves the owner as free as an arm that read nothing.

```actus compiles
struct Config {
    erg first: Buffer,
    erg second: Option[Buffer],
}

verb inspect_first(abs held: Buffer) {
}

verb main() {
    erg config: Config = Config { first: Buffer[4], second: Option[Buffer].None, };
    case config.second {
        Option.None => {},
        Option.Some(inner) => {
            inspect_first(held: abs config.first);
        },
    };
    drop(config);
}
```

Enum payload moves are branch-local. An `abs` case subject remains a read-only
owner after the case; a `dat` subject may be consumed by the match. A branch
cannot use a payload after moving it, and another branch cannot rely on a move
that happened only in a different branch.

An enum that performs `Drop` ends whole in the arm of a `case dat`. A pattern that
binds an owned payload would take it out, which is
[`E1175`](../../language/diagnostics/E1175.md): observe it with `case subject`, or
write `_`. An arm that binds only scalars or nothing runs the performance at its end.

## A participant handed over on one path

After an `if` or a `case` the verb goes on with one state for every
participant: no flag at run time says which arm ran. The question the join asks
of an owner is whether the verb still holds it. An arm that hands the owner
over with `dat` answers no, and so does an arm that releases it with `drop`, so
these two arms agree (ADR-0153). Every arm that goes on must give that answer
once one of them does.

The explicit form writes it. Each arm either hands the participant over or
releases it, and the reader sees every release where it happens. This is the
recommended form and the only one that strict mode accepts:

```actus compiles
enum Lane {
    Fast,
    Slow,
    Closed,
}

verb send(dat packet: Buffer) {}

verb route(dat packet: Buffer, abs lane: Lane) {
    case lane {
        Lane.Fast => {
            send(packet: dat packet);
        },
        Lane.Slow => {
            println(int: 2);
            drop(packet);
        },
        Lane.Closed => {
            drop(packet);
        },
    };
}

verb main() {
    erg packet = Buffer[4];
    erg lane = Lane.Slow;
    route(packet: dat packet, lane: abs lane);
}
```

The short form leaves the `drop` out and means exactly the explicit form. The
compiler writes `drop(packet);` as the last statement of every arm that still
holds the owner and of the `else` that an `if` lacks, and judges and builds
that program. The release runs where the arm ends, not where the verb ends:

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

An arm whose last expression is its value is released before that value,
because no statement can follow the value of an arm. A conditional has a value
when something takes it: a binding, a `return`, an argument, or an operand such
as the condition of another `if`. The arms of a conditional that is a statement
have no value, so there the release is the last thing the arm does, also after
an arm that is written as one expression.

```actus compiles
verb send(dat packet: Buffer) {}

verb length_of(abs packet: Buffer) -> Int {
    return 4;
}

verb route(dat packet: Buffer, erg urgent: Bool) -> Int {
    erg sent = if urgent {
        send(packet: dat packet);
        1
    } else {
        erg size = length_of(packet: abs packet);
        drop(packet);
        size
    };
    return sent;
}

verb main() -> Int {
    erg packet = Buffer[4];
    return route(packet: dat packet, urgent: false);
}
```

Here the `else` arm reads `packet` for its value, so it binds what it reads and
writes the release itself. Left to the short form, the release would stand
before the value `length_of(packet: abs packet)`, which would then read a
participant that the verb no longer holds, and the conditional is rejected
with `E1061`. The message gives the reason of the rejected `drop` and says
whether the statement stands at the end of the path or before its value.

After the conditional no path holds the participant, in both forms. A later use
is `E1173`; an assignment gives the owner a value again.

```actus fails=E1173
verb send(dat packet: Buffer) {}

verb route(dat packet: Buffer, erg urgent: Bool) {
    if urgent {
        send(packet: dat packet);
    }
    send(packet: dat packet);
}

verb main() {
    erg packet = Buffer[4];
    route(packet: dat packet, urgent: false);
}
```

`actus check --strict` and `actus build --strict` reject the short form with
`E1820`. There is one finding for every release that is not written, at the
block, the `if` without an `else`, or the arm that still holds the owner, and
each says what to write there. An `else if` chain is reported once for each of
its blocks and once for the `else` that it lacks; a program in which every
finding was followed is in the explicit form.

The rule reaches the owners that the verb holds and names: `erg` bindings and
`erg` and `dat` parameters. A participant with the `abs` or the `ins` role is
never handed over or released by the verb, and a scalar is a value, not a
participant. Everything else still has to agree at the join (`E1061`): which
parts of an owner are moved when no arm ends the whole owner, whether a view
freezes it, the right operand of `&&` and `||`, and the paths that leave a
loop.

When a branch error appears, compare what each arm leaves of the participant:
still held, handed over, released, partly moved, or frozen by a view. The fix
belongs at the first operation that creates the incompatible state.
