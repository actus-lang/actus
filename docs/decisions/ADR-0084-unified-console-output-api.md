# ADR-0084: Labelled Unified Console Output

- Status: Accepted
- Date: 2026-10-21
- Scope: `print` console intrinsic and `std::io` migration

## Decision

Console output uses one `print` entry point with a type-directed label:

```actus
print(string: abs message);
print(int: erg value);
print(buffer: abs bytes);
eprint(string: abs message);
eprint(int: erg value);
eprint(bool: erg flag);
print(format: "score={}", int: erg value);
```

The compiler validates the label and the value type together. `string` accepts
the existing text-compatible output value, `int` accepts integer values, and
`buffer` accepts the existing borrowed byte buffer, `byte` accepts `u8`, and
`bool` accepts `Bool`.
The existing positional form, `print(value)`, remains accepted during the
migration so existing programs do not break unexpectedly.

The legacy `print_int` wrapper remains available as a compatibility alias
until all repository call sites and documentation use the labelled form.
Formatted output is deliberately bounded to one `{}` placeholder and one
`int` or `bool` value. The `int` value takes the same integer types as plain
`print(int:)` (up to 64 bits, `E1139` beyond). It does not introduce variadic
arguments or dynamic allocation into engine code. `eprint` uses the same labels and writes to
stderr. This change does not alter the integer-only guarantee.

## Constraints

- No duplicate verb declarations are introduced.
- Runtime symbol selection remains type-directed and backend-neutral.
- The compiler must reject mismatched labels, such as `print(int: text)`.
- The compiler must reject unlabelled legacy `text:` output labels.
- Formatter calls must contain `format:` followed by exactly one `int:` or
  `bool:` value.
- Cranelift and LLVM must produce the same observable output.

## Verification

Semantic tests cover labelled integer and text calls, legacy positional calls,
and label/type mismatches. Native tests cover stdout output and both supported
backends before migration is accepted.

## 2026-11-30: `println` and `eprintln` (bug #155, step A)

Status stays Accepted. The console has one API of four names, each taking one
labelled value. A console call is an action with one participant, the value it
writes; the label names the value's kind, and the `abs`, `erg` or `dat` role of
the value is written at the call as for any argument. A call changes nothing
about its participant. Rust's `println!` is a comparison and not the reason:
the model needs a call that ends the line and a call that does not, because
a program that writes a prompt or a binary frame must say which one it means.

Today `print` and `eprint` end the line for the labels `string`, `int`, `byte`,
`bool` and `format`, and do not for `buffer`; the `std::io` verbs `println`,
`print_int`, `printlnb`, `eprintln`, `eprint_int`, `printb` and `eprint` repeat
the same output with a `Result`. The bug is that the same name does two things.
The change is made in two steps. Step A adds the names that already say what
the output is, and moves every program to them while the old forms still run.
Step B makes `print` and `eprint` write no newline for every label and removes
the `std::io` duplicates.

### Step A rules

- [REQ-STD-0001] `println(LABEL: value)` writes the value to standard output
  followed by a newline. The labels are the six of `print`: `string`, `int`,
  `buffer`, `byte`, `bool`, and `format` with exactly one `{}` and one `int` or
  `bool` value (`println(format: "score={}", int: erg value)`). The bytes of a
  value are those of `print` with the same label; `println(buffer:)` writes the
  bytes of the buffer and then the newline, and the line has reached the
  stream when the call returns, as `std::io::printlnb` does with its flush.
- [REQ-STD-0002] `eprintln(LABEL: value)` is `println` on standard error.
- [REQ-STD-0003] `println` and `eprintln` are best-effort and have no value:
  they report no failure, and a call whose value is used is rejected with
  `E1141`, like `print` and `eprint`.
- [REQ-STD-0004] `println` and `eprintln` check the label and the type of the
  value exactly as `print` does (`E1025`, `E1139`, `E1141` and the labels'
  other diagnostics); a call of a verb that names all of its labels still goes
  to that verb.
- [REQ-STD-0005] `E1154` is reported on a call of the intrinsic `print` or
  `eprint` with the label `string`, `int`, `byte`, `bool` or `format`, because
  step B changes its output. The fix writes `println` or `eprintln` with the
  same arguments; it is `safe`.
- [REQ-STD-0006] `E1154` is reported on a call of a console verb of the `std::io`
  module, recognized by the verb it resolves to and not by its spelling or by
  how `io` is imported: `println(text:)`, `print_int(value:)`,
  `printlnb(text:)`, `eprint_int(value:)`, `printb(text:)`, and the qualified
  `eprintln(buffer:)` and `eprint(buffer:)`. The fix writes `println(string:)`,
  `println(int:)`, `println(buffer:)`, `eprintln(int:)`, `print(buffer:)`,
  `eprintln(buffer:)` and `eprint(buffer:)` with the same argument and role. It
  is `safe` when the call is a statement that drops its `Result`, and `review`
  when the `Result` is used (`?`, a binding, an argument, a case subject, a
  return), because the intrinsic has no value. A call written without a path
  of `eprintln(buffer:)` or `eprint(buffer:)` already has the text of its new
  form and is not reported.
- [REQ-STD-0007] `E1154` is temporary: it stays in the 0.3.x releases and is
  retired in 0.4.0, and its `actus explain` document says so.
- [REQ-STD-0008] `print(buffer:)`, `eprint(buffer:)`, `std::io::print(text:)` and
  `std::io::flush()` are not reported by step A: their output does not change
  in step B (`print(text:)` gets its byte-identical form there).
- [REQ-STD-0009] `print(byte:)` and `println(byte:)` write the decimal number of
  the `u8` value, as `print(int:)` does for an integer; the byte is not a
  character.

`E1154` is an error, so a program does not build until it is migrated; the
fix is `safe` for every call that does not use a `Result`, and `actus fix`
applies it.

### Step B

Step B makes `print` and `eprint` write exactly the bytes of the value, with no
newline, for every label, removes the `std::io` verbs `println`, `print_int`,
`printlnb`, `eprintln`, `eprint_int`, `printb` and `eprint`, and gives `print`
the byte-identical form of `io::print(text:)`. `E1154` is retired with it in
0.4.0.
