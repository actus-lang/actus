# `std::io` API reference

This page explains the public operations exported by `import std::io;`. The
plain import binds the `io` namespace; callers use `io::...` or explicitly
write `import { open std::io };` for unqualified access. The signatures below
are grouped by the job they perform. Raw `unsafe extern "C"`
bridges are intentionally omitted because application code uses the typed
Actus wrappers.

## `IoError`

`IoError` has nine variants:

| Variant | Meaning |
| --- | --- |
| `Failed` | The host or target rejected the operation. |
| `EndOfStream` | No more input is available. |
| `InvalidInput` | A buffer, stream, or argument is invalid. |
| `InvalidData` | The data or requested range is not accepted. |
| `Unsupported` | The selected target cannot provide the requested operation. |
| `PermissionDenied` | The caller lacks permission. |
| `Busy` | Another owner holds the lock of the resource. |
| `CrossDevice` | The source and the destination are on different filesystems. |
| `AlreadyExists` | The destination exists and overwriting was not selected. |

A `case` on an `IoError` names all nine or ends with the arm `_`.

## Console input

| Verb | Contract |
| --- | --- |
| `read_line(ins buffer: Buffer) -> Result[Int, IoError]` | Fills the existing buffer through the next newline or EOF. |
| `read_byte() -> Result[Int, IoError]` | Returns one byte as `Int`, or a typed failure. |
| `read(ins buffer: Buffer) -> Result[Int, IoError]` | Reader-shaped alias for `read_line`. |

`read_line` does not create a replacement buffer. The caller must provide
storage with sufficient capacity and retain ownership after the call.

## Console output

The console has four calls and one flush, and `std::io` declares none of them:
`print`, `println`, `eprint`, `eprintln` and `flush` are calls the compiler
defines (ADR-0084). Each console call takes one labelled value; the label names
the kind of the value, and the role of the value is written at the call.

| Call | Contract |
| --- | --- |
| `print(string: abs value)` | Writes the bytes of a `String`, with no newline. |
| `print(int: erg value)` | Writes one integer of any type up to 64 bits (`i8` to `i64`, `u8` to `u64`, `Usize`, `Int`) as its exact decimal value, with no newline. No `as Int` cast is needed. |
| `print(byte: erg value)` | Writes one `u8` value as a decimal number (the byte is not a character), with no newline. |
| `print(bool: erg value)` | Writes `true` or `false`, with no newline. |
| `print(buffer: abs bytes)` | Writes the live bytes of a buffer as they are, with no newline. |
| `print(format: abs template, int: erg value)` and `print(format: abs template, bool: erg value)` | Replaces the one `{}` of the template with the integer (same types as `print(int:)`) or with `true` or `false`, and writes the result with no newline. |
| `print(value: x)` | Names no kind: the type of `x` chooses. A `String`, a `Buffer`, an integer and a `Bool` are written as `string:`, `buffer:`, `int:` and `bool:` write them. |
| `println(...)` | The same forms, followed by a newline. `println(buffer:)` has delivered the line to the stream when the call returns. |
| `eprint(...)` and `eprintln(...)` | The same forms of `print` and `println` on standard error. |
| `flush()` | Writes the pending standard output. It takes no argument. |

`print` and `eprint` write exactly the bytes of the value for every label, and
nothing else. The calls are best-effort and have no value: a call is a
statement, a failed write is not reported, and a call whose value is used is
rejected with `E1141`. `print(int:)`, `eprint(int:)` and the `format:` forms
with `int:` reject integers wider than 64 bits (`u128`, `i128`, `u65` to
`i127`) with `E1139`; cast them to a 64-bit type first.

```actus compiles
verb main() -> Int {
    erg count = 3u8;
    println(value: count);
    println(value: count > 2);
    return 0;
}
```

This writes `3` and `true`. A value of any other type, such as an enum or a
struct, has no written form and is rejected with `E1021`.

Use `string` for the language's `String` value and `buffer` for raw bytes. A
`Buffer` is not silently interpreted as text.

Stdout output that does not end in a newline is written out when the program
exits; `flush()` writes it out earlier. To write a prompt before reading a
line, write `print(string: "name: ")`, then `flush()`, then call `read_line`.

The `std::io` verbs that wrote to the console before are removed: `print(text:)`,
`println(text:)`, `print_int`, `printb`, `printlnb`, `eprint`, `eprintln`,
`eprint_int` and the console `flush()`. A call that names one of them is an
unknown verb (`E1069`; `E1012` for `print(text:)` and `println(text:)`). Write
the console call instead: `println(string: abs s)`, `println(int: v)`,
`println(buffer: abs b)`, `print(buffer: abs b)` and `flush()`.

A console call names the kind of its value: the unlabelled `print(x)`,
`eprint(x)`, `println(x)` and `eprintln(x)` are rejected with `E1021`. The
message names the labelled call, with the label of the type of `x`, and
`actus fix` applies it: `println(x)` becomes `println(string: abs x)`, and a
buffer written with `print(x)` becomes `print(buffer: abs x)`.

## Stream output

| Verb | Contract |
| --- | --- |
| `write(abs buffer: Buffer) -> Result[Int, IoError]` | Writes the bytes to standard output and returns the exact byte count. |

## Static stream contracts

`Reader` and `Writer` are Actus roles used for static generic dispatch.

```actus compiles
import { std::io { IoError } };

open role Reader {
    verb read(ins self: Self, ins buffer: Buffer) -> Result[Int, IoError];
}

open role Writer {
    verb write(ins self: Self, abs buffer: Buffer) -> Result[Int, IoError];
    verb flush(ins self: Self) -> Result[Int, IoError];
}
```

A reader fills a destination buffer. A writer observes source bytes and may
mutate its own stream state. A writer must report how many bytes it accepted;
the caller can reject a short write as an I/O failure.

## `Cursor`

`Cursor` is an in-memory stream:

```actus fragment
open struct Cursor {
    erg buffer: Buffer,
    erg position: Int,
}

open verb cursor(dat buffer: Buffer) -> Cursor;
open verb cursor_read(ins self: Cursor, ins buffer: Buffer) -> Result[Int, IoError];
open verb cursor_write(ins self: Cursor, abs buffer: Buffer) -> Result[Int, IoError];
open verb seek(ins self: Cursor, erg offset: Int) -> Result[Int, IoError];
open verb cursor_flush(ins self: Cursor) -> Result[Int, IoError];
```

`Result[Int, IoError]` in source. `cursor` consumes the backing buffer. Reads
and writes advance `position`; `seek` changes it only when the requested
position is valid. Reading at the end returns `EndOfStream`.

## Buffered adapters

```actus compiles
import { std::io { Reader, Writer } };

open struct BufferedReader[Source: Reader] {
    erg source: Source,
    erg buffer: Buffer,
}

open struct BufferedWriter[Target: Writer] {
    erg target: Target,
    erg buffer: Buffer,
}
```

Public operations:

| Verb | Behavior |
| --- | --- |
| `buffered_reader(dat source, dat buffer)` | Transfers both values into a reader adapter. |
| `buffered_writer(dat target, dat buffer)` | Transfers both values into a writer adapter. |
| `refill(ins reader)` | Reads into the reader's existing buffer. |
| `buffer_size(abs buffer)` | Returns logical length. |
| `reserve(ins buffer, erg capacity)` | Increases reusable capacity without changing logical length. |
| `buffer_append_range(ins target, abs source, erg offset, erg length)` | Appends a bounded range. |
| `buffer_clear(ins buffer)` | Clears logical length and retains capacity. |
| `buffered_write(ins writer, abs input)` | Appends input and flushes when the buffer is full. |
| `flush_buffer(ins writer)` | Writes pending bytes and clears logical length. |

The constructors use `dat` because the adapter owns the source/target and
storage. The adapter is cleaned up as one aggregate.

## `copy_stream`

```actus fragment
open verb copy_stream[R: Reader, W: Writer](
    ins reader: R,
    ins writer: W
) -> Result[Int, IoError];
```

The concrete reader and writer are selected statically. The implementation
uses one reusable 4096-byte scratch buffer, repeatedly reads a chunk, writes
the complete chunk, and accumulates the byte count. `EndOfStream` is the
successful termination condition. A short write, invalid zero-byte read, or
other error is returned as `IoError`.
