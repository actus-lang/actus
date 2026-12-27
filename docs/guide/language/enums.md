# Enums and pattern matching

An enum defines a closed set of named variants. Variants may be unit variants or
carry typed payloads.

```actus compiles
enum Status {
    Ready,
    Failed,
    Count(u32),
}
```

Construct a variant with its declared type:

```actus compiles
enum Status {
    Ready,
    Failed,
    Count(u32),
}

verb counted() -> Status {
    erg status: Status = Status.Count(3u32);
    return status;
}
```

## `case`

Use `case` to inspect an enum:

```actus compiles
enum Status {
    Ready,
    Failed,
    Count(u32),
}

verb exit_code(abs status: Status) -> Int {
    return case status {
        Status.Ready => 0,
        Status.Failed => 1,
        Status.Count(value) => value as Int,
    };
}
```

The subject of `case` is a binding or a parameter, not a call: `case f() { ... }`
and `case dat f() { ... }` are `E1050`. Bind the result first, then take it
apart:

```actus compiles
enum Status {
    Ready,
    Count(u32),
}

verb counted() -> Status {
    return Status.Count(3u32);
}

verb main() -> Int {
    erg status = counted();
    return case dat status {
        Status.Ready => 0,
        Status.Count(value) => value as Int,
    };
}
```

Patterns must be exhaustive unless the language form explicitly permits a
validated wildcard. Duplicate and unreachable patterns are rejected, including
a `_` that follows branches naming every variant.

A `case` on a number or a `Bool` matches literals. An integer literal may name its
type with a suffix, with and without a sign (`3u8`, `-3i8`). The suffix has to name
the type of the subject, and two spellings of one value (`3u8` and `3`, `0x10` and
`16`) are the same pattern:

```actus compiles
verb level(erg reading: i8) -> Int {
    return case reading {
        -3i8 => 1,
        3i8 => 2,
        16 => 3,
        _ => 0,
    };
}

verb main() {
}
```

Unit-only enums support `==` and `!=` when both operands have the same enum
type. A comparison only observes, so an operand may be a value that another owner
keeps, such as the field of a `Cell[abs Side]`. The comparison uses the enum discriminant and is lowered consistently by
the Cranelift and LLVM backends. Enums with payloads do not support whole-value
equality; compare their selected payloads explicitly after pattern matching.

A constructor belongs to the enum that its name stands for in that place. A struct
may have the name of an enum, also `Option` or `Result`. It has no variants, so
`Option[Int].Some(4)` is rejected there (`E1152`), and so is `Option[Int].None`
(`E1031`).

## A payload slot that holds nothing

`Void` is the type that holds nothing. An action that either succeeds with
nothing to hand over or fails with an error has the result `Result[Void, E]`.
There is no participant for its `Ok` slot: no owner hands anything over, and
the value holds nothing there. So a constructor writes no argument for the
slot, and a pattern, which takes the same value apart, writes no sub-pattern:

```actus compiles
verb store(erg ready: Bool) -> Result[Void, String] {
    if ready {
        return Ok();
    }
    return Err("not ready");
}

verb main() -> Int {
    erg outcome = store(ready: true);
    return case dat outcome {
        Result.Ok() => 0,
        Result.Err(_) => 1,
    };
}
```

`_` stands for a participant that the branch does not name, so `Result.Ok(_)`
is rejected too (`E1141`). A variant with several slots lists only those that
hold something: with `Both(Void, Int)` a program writes `Pair.Both(3)` and
matches `Pair.Both(n)`. In a generic verb the slot of a type parameter `T` holds
a `T`, so it is written there, also when a caller gives `Void` for `T`. See
ADR-0154.

Only a result and a payload slot say that there is nothing. A parameter, a
binding, a field of a struct, a constant and the elements of an array name a
participant, so none of them is declared with the type `Void` (`E1141`).

## View payloads

A payload may be an `abs` view of a value that lives elsewhere. The enum value
then holds the view, exactly like an `abs` struct field or an
`Option[abs Buffer]`:

```actus compiles
enum Slot {
    Held(abs Buffer),
    Empty,
}

verb length_of(abs slot: Slot) -> Int {
    return case slot {
        Slot.Held(inner) => buffer_length(abs inner),
        Slot.Empty => 0,
    };
}

verb main() -> Int {
    erg source: Buffer = Buffer[42];
    erg slot = Slot.Held(source);
    return length_of(slot: abs slot);
}
```

Building `Slot.Held(source)` does not move `source`. The source stays frozen
for as long as `slot` lives: it cannot be moved, dropped or mutated, and the
view ends with the block of `slot`. A view of a binding from an inner block
cannot be stored in a holder of an outer block, and a verb cannot return a
holder of a view of its own local. A variable bound by a `case` pattern from
the payload is a view that inherits the views of the subject.

Only a viewable type can be an `abs` payload. A scalar (`Int`, `Bool`, a
fixed-width integer or a float) is a value and has no view, so `V(abs Int)` is
rejected with `E1147`; write `V(Int)`. Only the `abs` role is allowed on a
payload: `ins`, `erg` and `dat` payloads are parse errors, because a payload is
either a value or an `abs` view.

An `abs` payload observes a value that another owner keeps, so its value
cannot be a fresh owner: `Slot.Held(make())` or `Slot.Held(Buffer[2])` is
rejected with `E1160`. Bind the value to an `erg` binding first and build
`Slot.Held(buffer)`.

## Enums are moved, not copied

An enum value is never duplicated implicitly (ADR-0124). A binding, an
assignment, a struct field initializer, an enum payload, an `erg` or `dat`
argument and a return move the enum, even when it is a plain unit-only enum.
Reading does not: a comparison, an `abs` argument and a `case` on an `abs`
subject leave the source usable.

```actus fails=E1005
enum Mode {
    Idle,
    Busy,
}

verb main() {
    erg mode = Mode.Idle;
    erg other = mode;
    print(bool: mode == Mode.Idle);
}
```

An enum whose payloads are copy types can declare
[`meta copy`](../meta-attributes/copy.md) and be duplicated by a written
`copy(value: abs mode)`:

```actus compiles
meta copy
enum Mode {
    Idle,
    Busy,
}

verb main() {
    erg mode = Mode.Idle;
    erg other = copy(value: abs mode);
    println(bool: mode == Mode.Idle);
}
```

## Payload ownership

A value placed in a payload moves into the enum value. A buffer or an arena
given to `Option`, `Result`, or a user enum cannot be used again through its
source binding, and the source of an `abs` payload stays frozen while the enum
value lives. A payload binding follows the subject's ownership contract. A `dat` subject may
be consumed by the match; an `abs` subject remains available as a read-only
owner after the branch. Payload moves are branch-local and cleanup is planned
for every path.

`Option[T]` and `Result[T, E]` use the same pattern rules:

```actus compiles
verb value_or_zero(abs maybe_value: Option[u32]) -> Int {
    return case maybe_value {
        Option.Some(value) => value as Int,
        Option.None => 0,
    };
}
```

A result branch can propagate a compatible error with `?` from nested calls.
