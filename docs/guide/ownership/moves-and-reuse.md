# Moves and scalar reuse

A move transfers ownership and invalidates the previous owner for the moved
resource. The compiler rejects later use of the moved binding.

A move may happen through a `dat` call, a returned owned value, an assignment,
or a payload operation. Fields and indexed places are tracked as part of their
containing owner.

Every struct, every enum and every pack is moved by these operations, whether it holds a
resource or only plain data (ADR-0124). A binding, an assignment, a struct
field initializer, an enum payload, an `erg` or `dat` argument and a return
take the value away from the source, and the compiler rejects a later use with
`E1005`. A read leaves the source usable: an operand, a comparison, a field
read such as `header.payload_len`, an `abs` argument and a `case` on an `abs`
subject do not move it.

## Scalar reuse

A scalar (`Int`, `Bool`, `Usize`, the fixed-width integers and the floats) has
no ownership state (ADR-0126). Every read of a scalar binding copies it and
leaves it usable: a binding, an assignment, a struct field initializer, an enum
payload, an `erg`, `dat` or `abs` argument and a return never move it, so
`erg b = a` followed by a read of `a` is valid. A resource is never a bare
scalar: a handle or an address that must be released is held in a struct with a
`Drop` contract, and that struct moves.

A `String` is a value in the same way (ADR-0156). Its text is written in the source, and
nobody makes, changes or ends it while the program runs, so a read copies the address of the
text and leaves the place as it was:

```actus compiles
struct Note {
    erg title: String,
    n: Int,
}

verb titled(abs title: String) -> Note {
    return Note { title: title, n: 1, };
}

verb main() -> Int {
    erg title = "draft";
    erg first = titled(title: title);
    title = "final";
    println(string: first.title);
    println(string: title);
    return 0;
}
```

The program prints `draft` and then `final`. Text that the program makes while it runs has an
owner, `Utf8Buffer` of `std::string`, and moves.

An array of copy types moves like every aggregate, so `erg ys = xs` makes a
later use of `xs` an error. The copy is written with `copy(value: abs xs)`.
Inside a generic verb a value of a type parameter moves like a resource.

`copy(value: abs value)` is accepted for a scalar and means the same as reading
it. It is optional there, and it is the explicit form for a reader who wants the
duplication spelled out; its result is an owned value that an `erg` or `dat`
argument, a return, a payload or a field initializer accepts:

```actus compiles
verb read(abs value: u32) -> Int {
    return value as Int;
}

verb main() -> Int {
    erg value: u32 = 41u32;
    return read(value: abs value);
}
```

`copy(value: abs value)` is required for a struct, an enum or a pack declared
[`meta copy`](../meta-attributes/copy.md) and for an array of copy types. It
does not make buffers, resources, or cleanup-bearing aggregates
copyable. Identity arithmetic such as `value + 0u32` is not a substitute for
the copy.

## Struct, enum and pack reuse

A struct of plain data (an enum or a pack in the same way) is moved like any other owner. To keep the source, the
type declares `meta copy` and the duplication is written:

```actus compiles
meta copy
struct Header {
    kind: u8,
    payload_len: u16,
}

struct Parser {
    header: Header,
}

verb main() {
    erg header = Header { kind: 1u8, payload_len: 12u16, };
    erg parser = Parser { header: copy(value: abs header), };
    println(int: header.payload_len);
}
```

Without the `copy`, the struct field initializer moves `header` and the read
that follows is `E1005`. When the later read is only a field value, read it
before the move instead of copying.

## Partial moves of an owner

A move out of a field is tracked by field path (ADR-0016, ADR-0046). Moving
`config.first` makes only `config.first` unusable; the other fields of
`config` stay owned, can be read, written (a field, or an element or a byte in
one), viewed with `abs`, and moved the same way, including through a `dat`
parameter. The owner as a whole is now partially
moved: using it whole (passing it, moving it, viewing it) or moving the same
field again is `E1005`, and so is moving a field that contains a moved path,
or a path inside a moved field. Nested paths behave in the same way:
`config.inner.first` and `config.inner.second` are independent, while
`config.inner` overlaps both.

```actus compiles
struct Config {
    erg first: Buffer,
    erg second: Buffer,
}

verb release(dat held: Buffer) {
    drop(held);
}

verb main() {
    erg config: Config = Config { first: Buffer[4], second: Buffer[4], };
    release(held: dat config.first);
    print(int: buffer_length(buffer: abs config.second));
    release(held: dat config.second);
}
```

A partially moved owner is cleaned up for the fields it still owns, exactly
once: at the end of its scope, or at an explicit `drop(config)`, which releases
only the fields that were not moved. The moved fields belong to their new
owners and are never released a second time.

An owner whose type performs `Drop` is whole when it ends, because its contract
takes the whole value as `ins self`. A field may leave it, but it gets a new
value before the owner ends; otherwise the end is
[`E1175`](../../language/diagnostics/E1175.md) (ADR-0027):

```actus compiles
struct Page {
    erg text: Buffer,
    number: Int,
}

perform Drop for Page {
    verb drop(ins self: Page) {
        println(int: self.number);
    }
}

verb text_of(dat page: Page) -> Buffer {
    erg rest = page;
    erg text = rest.text;
    rest.text = Buffer[1];
    return text;
}

verb main() {
    erg text = text_of(page: dat Page { text: Buffer[4], number: 7, });
    println(int: buffer_length(buffer: abs text));
}
```

An assignment gives a partially moved owner a whole new value: it releases the
fields the owner still owns, once, and stores the new value, so the owner is
whole again (ADR-0132). Two `erg` fields can be swapped in steps or with one
literal of the owner:

```actus compiles
struct Pair {
    erg left: Buffer,
    erg right: Buffer,
}

verb main() {
    erg pair: Pair = Pair { left: Buffer[1], right: Buffer[2], };
    erg left = pair.left;
    erg right = pair.right;
    pair = Pair { left: right, right: left, };
    pair = Pair { left: pair.right, right: pair.left, };
    print(int: buffer_length(buffer: abs pair.left));
}
```

An `erg` field of a value that no binding holds, such as the result of a call,
is handed over in the same way: `release(held: dat load().first)` takes the
field and releases the rest of the value, unless the value performs `Drop`
(`E1175`): bind it first. What a call returns as an `abs` view
gives nothing away (`E1010`).

Only an `erg` field can be moved out. A field without a role is a value field,
part of its struct: it leaves only with the whole struct, and a move out of it
is `E1010`, whose message names the field and says to declare it `erg`.

## Moves inside a loop

A loop body runs again, so a value that is declared before the loop and moved or
dropped inside it is moved a second time by the next iteration. The compiler
rejects the move with `E1005` at the move itself, and the message says that the
value was moved in a previous iteration. This holds for `loop`, for `for` over a
range or an array, for nested loops, and for every kind of move: a `dat` or
`erg` argument, a struct field or enum payload, an `erg` binding, a field of an
owner and `drop`:

```actus fails=E1005
verb finish(dat data: Buffer) {
    drop(data);
}

verb main() {
    erg data: Buffer = Buffer[4];
    for erg index in 0..3 {
        finish(data: dat data);
    }
}
```

Two shapes are valid. A move on a path that leaves the loop, with `break` or
`return` after it, never reaches the next iteration. A value that is declared
inside the body is a new owner in every iteration:

```actus compiles
verb finish(dat data: Buffer) {
    drop(data);
}

verb main() {
    erg data: Buffer = Buffer[4];
    erg count: Int = 0;
    loop {
        count += 1;
        if count > 2 {
            finish(data: dat data);
            break;
        }
    }
    for erg index in 0..3 {
        erg fresh: Buffer = Buffer[4];
        finish(data: dat fresh);
    }
}
```

A move before a `continue` reaches the next iteration, so it is rejected like a
move at the end of the body. Assigning the binding a new value after the move
is a way out (ADR-0132): the binding is live again at the end of the iteration.

```actus compiles
verb finish(dat data: Buffer) {
    drop(data);
}

verb main() {
    erg data: Buffer = Buffer[4];
    for erg index in 0..3 {
        finish(data: dat data);
        data = Buffer[4];
    }
}
```

The order matters. A body that first gives `data` a new value and then moves
it uses nothing while moved, but it still ends every iteration with `data`
moved, while `data` was owned when the loop was entered. Whether `data` is
owned after the loop then depends on how many iterations ran, so the loop is
rejected with `E1061` at the move, and the message says that the loop leaves
the value in two states. Moving first and assigning after, as above, keeps it
owned at the end of every iteration.

The state after a loop is the join of the states of every path that leaves it:
each `break`, and for a `for` loop also its normal exit. So a value moved or
dropped before the only `break` of a `loop` is moved after it and a later use is
`E1005`. A `break` belongs to its innermost loop, and a `return` never reaches
the code after the loop. When the paths leave a value in different states the
loop is rejected with `E1061`; a value moved before a `break` of a `for` loop is
such a case, because the normal exit keeps it. The arms of an `if` or a `case`
differ: an arm that still holds what another arm handed over releases it where
the arm ends (see [Cleanup and scope](cleanup-and-scope.md)); a path that
leaves a loop releases nothing that the program did not write:

```actus fails=E1005
verb finish(dat data: Buffer) {
    drop(data);
}

verb main() {
    erg data: Buffer = Buffer[4];
    erg count: Int = 0;
    loop {
        count += 1;
        if count > 2 {
            finish(data: dat data);
            break;
        }
    }
    append(handle: ins data, byte: 1u8);
}
```

An owner that is lent cannot be used until the call returns, and one that is
observed cannot be changed until the view ends. An owner that was moved cannot
be used until it receives a new value.
