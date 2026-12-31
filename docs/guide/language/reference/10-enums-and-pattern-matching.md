# Enums and pattern matching: complete rules

This page holds the full detail of its subject. The shorter handbook pages explain the subject first in everyday words.

## 10. Enums and pattern matching

### 10.1 Enum declaration

```actus compiles
enum DecodeError {
    Empty,
    InvalidLength,
    Checksum(Int),
}
```

Variants may be unit, tuple, or named-field payloads:

```actus compiles
enum Message {
    Ping,
    Data { length: u16, flags: u8 },
}
```

### 10.2 `case`

`case` is the pattern-matching construct:

```actus compiles
enum ReadError {
    Empty,
}

verb read_value() -> Result[Buffer, ReadError] {
    erg frame = Buffer[8];
    append(handle: ins frame, byte: 7u8);
    return Ok(frame);
}

verb process(dat input: Buffer) -> Int {
    return buffer_length(buffer: abs input);
}

verb main() -> Int {
    erg result = read_value();
    return case dat result {
        Result.Ok(value) => process(input: dat value),
        Result.Err(_) => 1,
    };
}
```

The `abs` or `dat` mode after `case` controls how the subject is inspected or
transferred where the contract permits. Use `_` for a wildcard:

```actus compiles
verb is_running(erg status: Int) -> Int {
    return case status {
        0 => 0,
        _ => 1,
    };
}
```

A `case` must cover every value of its subject. An enum is covered when each
variant has an unguarded branch, and `Bool` when unguarded `true` and `false`
branches are both present; neither needs a `_`. An integer or `String` subject
needs one. A `_` that follows branches covering every value can never match
and is rejected (`E1046`), and a missing `Bool` value is named in `E1045`
(`missing: false`). A branch with a guard never counts toward coverage.

A pattern is a variant, a literal or `_`; a bare name is not a pattern. A
boolean guard may follow any pattern, and reads the subject itself or the
names that a variant pattern binds:

```actus compiles
verb positive(abs value: Int) -> Int {
    return case value {
        _ if value > 0 => value,
        _ => 0,
    };
}

verb present(abs reading: Option[Int]) -> Int {
    return case reading {
        Option.Some(number) if number > 0 => number,
        _ => 0,
    };
}

verb main() -> Int {
    erg reading: Option[Int] = Option[Int].Some(5);
    println(int: positive(value: abs 3));
    println(int: present(reading: abs reading));
    return 0;
}
```

A guard only observes. It is the question whether the branch applies, and it
may fail, so every participant that the verb holds is the same after the guard
as before it. A guard that hands a participant over, releases it, assigns to
it or lends it with `ins` is rejected with `E1062`, wherever in the guard that
is written: a `dat` or an `ins` argument, a field of a value the guard
constructs, a `drop` or an assignment in a block of a conditional value. A
number and a `Bool` are values and not participants, so a guard may hand them to
a verb, as in `Option.Some(number) if even(n: number) => number`. The message
says what the guard does to which participant. What the guard makes itself is
its own: it may hand it over, as in `1 if accepted(packet: fresh(id: 7)) => ..`,
and what it still holds is released when the guard has been evaluated:

```actus compiles
struct Holder {
    erg storage: Buffer,
    id: Int,
}

struct Wrapped {
    erg held: Holder,
    count: Int,
}

verb fresh(erg id: Int) -> Holder {
    return Holder { storage: Buffer[8], id: id, };
}

verb choose(dat packet: Holder, erg kind: Int) -> Int {
    case kind {
        1 if (Wrapped { held: fresh(id: packet.id), count: kind, }).count == 1 => {
            println(int: 1);
        },
        _ => {},
    };
    return packet.id;
}

verb main() {
}
```

Placing `packet` itself into the value, `Wrapped { held: packet, count: kind, }`,
would hand it over in the guard and is rejected. Hand it over in the body of
the branch instead.

The branch body may be an expression or a block. Branches must satisfy the
expected type when used as an expression, and a block branch whose block ends
in a statement has no value (`E1025`, as for an `if`) unless it leaves with
`return`, `break` or `continue`. A `case` used as a statement discards the
values of its branches. Diverging branches such as `return`
do not produce a value and do not incorrectly force an unrelated type join.

### 10.3 `Option` and `Result` patterns

Use qualified variants when the type context is ambiguous:

```actus compiles
verb process(dat frame: Buffer) -> Int {
    return buffer_length(buffer: abs frame);
}

verb recover(dat error: Buffer) -> Int {
    return -buffer_length(buffer: abs error);
}

verb finish(dat decoded: Result[Buffer, Buffer]) -> Int {
    return case dat decoded {
        Result.Ok(frame) => process(frame: dat frame),
        Result.Err(error) => recover(error: dat error),
    };
}
```

The `_` pattern deliberately ignores a value. If the ignored value owns a
resource, verify that the compiler's cleanup plan is correct; do not hide an
ownership transfer in a wildcard without testing it.
