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
- [REQ-STD-0005, retired by ADR-0084] (step B replaced it by REQ-STD-0010 and REQ-STD-0013) `E1154` is reported on a call of the intrinsic `print` or
  `eprint` with the label `string`, `int`, `byte`, `bool` or `format`, because
  step B changes its output. The fix writes `println` or `eprintln` with the
  same arguments; it is `safe`.
- [REQ-STD-0006, retired by ADR-0084] (step B replaced it by REQ-STD-0011 and REQ-STD-0012) `E1154` is reported on a call of a console verb of the `std::io`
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
- [REQ-STD-0007] `E1154` is temporary: it stays in the 0.3.x and 0.4.x
  releases and is retired in 0.5.0 (bug #197; the 0.4.0 release still emitted
  it), and `actus explain E1154` says it is retired.
- [REQ-STD-0008, retired by ADR-0084] (step B replaced it by REQ-STD-0011 and REQ-STD-0013) `print(buffer:)`, `eprint(buffer:)`, `std::io::print(text:)` and
  `std::io::flush()` are not reported by step A: their output does not change
  in step B (`print(text:)` gets its byte-identical form there).
- [REQ-STD-0009] `print(byte:)` and `println(byte:)` write the decimal number of
  the `u8` value, as `print(int:)` does for an integer; the byte is not a
  character. The position names the type `u8`, so it settles an unsuffixed literal
  that it receives, alone or as the value of an arm (REQ-TYPE-0063 in ADR-0148;
  before 2026-12-24 a conditional of literals was `E1021`, GitHub issue #298).

`E1154` is an error, so a program does not build until it is migrated; the
fix is `safe` for every call that does not use a `Result`, and `actus fix`
applies it.

### Step B (2026-11-30)

Status stays Accepted. Step B makes `print` and `eprint` write exactly the bytes
of the value, with no newline, for every label, removes the console verbs of
`std::io`, and adds the call `flush()`. The argument is the one of step A. A
console call is an action with one participant, the value it writes. The label
names the kind of that value, and the role of the value (`abs`, `erg`) is
written at the call. The call does not change its participant: the value is in
the same state, active, before and after. What differs between `print` and
`println` is only what the action writes, so the two names say which action the
program means. A program that writes a prompt, a binary frame or the digits of
a number into a line it builds must not get a newline it did not write, and a
program that writes a line must say so; the `std::io` verbs repeated the same
actions under other names, with a `Result` that the console calls leave out.
`flush()` is the action "write what is pending on standard output"; it has no
participant, so it has no label and no role. Rust's `print!` and `println!` and
C's `fputs` and `puts` are a comparison and not the reason.

`print` and `eprint` for `string`, `int`, `byte`, `bool` and `format` ended the
line in step A. Step B changes their meaning, so a program written for step A
that was not migrated would still compile and write other bytes. This is why
step A made `E1154` report every such call and moved the programs to `println`
before the meaning changed; `print(buffer:)` and `eprint(buffer:)` did not end
the line and do not change.

#### Step B rules

- [REQ-STD-0010] `print(LABEL: value)` writes exactly the bytes of the value to
  standard output, and `eprint(LABEL: value)` writes them to standard error,
  with no newline, for every label: `string`, `int`, `byte`, `bool`, `buffer`
  and `format` (the one `{}` is replaced and nothing is added). The bytes are
  those of `println` with the same label without its newline. `print(byte:)`
  writes the decimal number of the `u8` (REQ-STD-0009). Both back ends write
  the same bytes.
- [REQ-STD-0011, retired by ADR-0084] (BUG-0197 / release 0.5.0) `E1154` was reported on a call that names a console verb that
  `std::io` declared and no longer declares: `print(text:)`, `println(text:)`,
  `print_int(value:)`, `printb(text:)`, `printlnb(text:)`, `eprint(buffer:)`,
  `eprintln(buffer:)`, `eprint_int(value:)` and `flush()`. The call is
  recognized by the name it is written with and the module it is written
  through (`io::println`, an alias of the module, or the bare name while a
  module named `io` is imported), and not by a declaration, because the verb is
  gone. The fix writes the console call with the same argument and role:
  `print(string:)`, `println(string:)`, `println(int:)`, `print(buffer:)`,
  `println(buffer:)`, `eprint(buffer:)`, `eprintln(buffer:)`, `eprintln(int:)`
  and `flush()`. A verb of the program, in a module of its own, with the name of
  a removed verb keeps its call and is not reported.
- [REQ-STD-0012, retired by ADR-0084] (BUG-0197 / release 0.5.0) The fix of REQ-STD-0011 was `safe` when the call is a statement
  that drops its `Result`, and `review` when the `Result` is used (`?`, a
  binding, an argument, a case subject, a return), because the console call has
  no value and a person decides what replaces the value.
- [REQ-STD-0013, retired by ADR-0084] (BUG-0197 / release 0.5.0) `E1154` did not report a call of the intrinsic `print`,
  `eprint`, `println` or `eprintln` with a label (REQ-STD-0016 reports the
  unlabelled `print(x)` and `eprint(x)`), nor `flush()`: their
  meaning in step B is the meaning of their text. A bare `eprint(buffer:)`,
  `eprintln(buffer:)` or `flush()` is the console call and is not reported;
  written with a module path (`io::eprint(buffer:)`) it names the removed verb
  and is reported (REQ-STD-0011).
- [REQ-STD-0014] `flush()` writes the pending standard output. It takes no
  argument, is best-effort like the other console calls, and has no value: a
  call whose value is used is rejected with `E1141`. `print` does not
  flush: output that does not end in a newline is written when `flush()` runs
  or when the program exits. The name `flush`
  is an intrinsic only for the call `flush()` without an argument: a method
  named `flush` in a `perform` or `role` block, called with `self:`, keeps
  its meaning.
- [REQ-STD-0015] The `std::io` module declares no console output verb: `print`,
  `println`, `print_int`, `printb`, `printlnb`, `eprint`, `eprintln`,
  `eprint_int` and the console `flush()` are removed, with the C ABI bridges
  that only they used. Its `write` verb and the `Writer` role method `flush`
  stay. The runtime symbols that the console calls use do not change.

- [REQ-STD-0016, retired by ADR-0084] (BUG-0197 / release 0.5.0) `E1154` was reported on the unlabelled calls `print(x)` and
  `eprint(x)` (the earlier positional form), because in step A they ended the
  line and in step B `print` and `eprint` do not. The fix writes `println(LABEL:
  x)` or `eprintln(LABEL: x)` with the argument and role as written, and the
  label named by the analysed type of `x`: `string`, `int`, `buffer` or `bool`;
  for a buffer, which never ended the line, it writes `print(buffer: x)` or
  `eprint(buffer: x)`. It is `safe` when the type names a label, and `review` when it does not. The
  fixed program writes the bytes the unlabelled call wrote. `println(x)` and
  `eprintln(x)` unlabelled are not reported: they did not change. The roadmap
  of 0.4.0 records that the unlabelled form stays an error for good
  (REQ-STD-0017).

- [REQ-STD-0017] The unlabelled calls `print(x)`, `eprint(x)`, `println(x)` and
  `eprintln(x)` are rejected with `E1021`, an invalid argument of an intrinsic
  (no new code). The message names the labelled form: "`println` names the kind
  of its value: write `println(string: x)`", with the label of the analysed type
  of `x` (`string`, `int`, `bool` or `buffer`). The error spans the call. It
  carries a structured fix with the argument and role as written: `println(LABEL:
  x)` for `print(x)` and `println(x)`, `eprintln(LABEL: x)` for `eprint(x)` and
  `eprintln(x)`, and, for a buffer, which an unlabelled `print` or `eprint`
  never ended with a newline, `print(buffer: x)` or `eprint(buffer: x)`. The fix
  is `safe` when the type names a label and `review` when it does not. The
  unlabelled form accepts only a `String`, an `Int`, a `Bool` or a `Buffer`, so
  the label `byte` cannot occur: a `u8` value without a label is an ordinary
  type error. In 0.5.0 (bug #197) `print` and `eprint` moved to this rule when
  `E1154` was retired, so console output has one form. A call of a verb that
  `std::io` declared and no longer declares (`io::println(text: s)`,
  `print_int`, `printb`, `printlnb`, `eprint`, `eprintln`, `eprint_int`,
  `io::flush()`) has no special handling: it is an unknown verb (`E1069`), and
  `print(text: s)` and `println(text: s)` an unknown parameter (`E1012`).

The console names `print`, `eprint`, `println`, `eprintln` and `flush` are
reserved for top-level verbs (REQ-TYPE-0017, ADR-0134), so no verb of a program
can receive a console call.

- [REQ-STD-0026] The label `value` names no kind, so the type of the value
  chooses what is written: a `String` as `string:` does, a `Buffer` as
  `buffer:` does, an integer as `int:` does and a `Bool` as `bool:` does,
  `true` or `false`. It holds for `print`, `eprint`, `println` and `eprintln`.
  A value of any other type is refused with `E1021`, and a participant writes
  its role as with every other label. (GitHub issue #366: a `Bool` was
  accepted and no back end could build the program.)

`E1154` was retired in 0.5.0 (bug #197, REQ-STD-0007) with the forms it reported;
its number stays in the registry's retired list (ADR-0123).

## 2026-12-10: the fix of an unlabelled call writes the role (ADR-0151)

A `String` or `Buffer` binding written by a console call is a participant the
call observes, and it writes `abs` (REQ-OWN-0090). For such a value, the
message and the fix of `E1021` now write the labelled call with the role:
`println(string: abs x)`, `print(buffer: abs x)` (REQ-DIAG-0028). A role that
is already written is kept.
