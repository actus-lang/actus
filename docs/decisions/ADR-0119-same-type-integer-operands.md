# ADR-0119: Same-Type Integer Operands

## Status

Accepted.

## Context

The language has no implicit numeric conversion. A binding, an argument, a
return value and a comparison between different integer types are rejected,
and the user guide says so. The binary arithmetic and bitwise operators were
the exception: they accepted any two integer types and gave the result the
type of the left operand.

```actus
erg a: u8 = 250u8;
erg b: u32 = 100000u32;
erg c = a + b;      # accepted, and computed as u8
```

This hides two kinds of mistake. The result is narrowed or widened to the left
type without a visible cast, so `u32 + i32`, `i8 + u8` and `u8 + Int` change
meaning or trap depending on which side is written first. And a reader cannot
tell from the expression which width the arithmetic runs in.

## Decision

Both operands of an arithmetic or bitwise binary operator have the same
integer type. The operators are:

- `+`, `-`, `*`, `/`, `%`
- the wrapping forms `+%`, `-%`, `*%`
- the saturating forms `+|`, `-|`, `*|`
- `&`, `|`, `^`
- every compound assignment built from them: `+=`, `-=`, `*=`, `/=`, `%=`,
  `+%=`, `-%=`, `*%=`, `+|=`, `-|=`, `*|=`, `&=`, `|=`, `^=`

Two operands have the same type when their type names are equal. `Int`, `i32`,
`Usize` and `u64` are four different types. The result has the common type.

When the operand types differ, the compiler reports `E1140`, at the right
operand, naming both types and the fix:

```text
operands of `+` must have the same integer type, found `u8` and `u32`; convert one side explicitly with `as`
```

The author converts one side with `as`, which is checked and traps when the
value does not fit: `(a as u32) + b`.

### Literals

An unsuffixed integer literal operand takes the type of the other operand.
That covers a literal on either side, a negated literal and a parenthesized
literal: `x + 1`, `1 + x`, `x - -1`, `x & 0xFF`, `x += 1`.

The literal must fit the type it takes. `x + 300` with `x: u8` is the existing
literal-range error `E1068`, reported at the literal. A literal on the left
gives the whole expression the type on the right, so `erg y: u8 = 1 + x`
is accepted when `x: u8`.

These are not literals for this rule, and keep their own type:

- a suffixed literal such as `4u32`;
- a cast, so `x + (4 as u32)` with `x: u8` is rejected;
- a constant expression such as `2 * 3`, which has type `Int`; write the value
  or convert it with `as`.

### Operators that are not in this rule

- Shifts `<<` and `>>` keep their rule: the left operand is any integer, the
  count is an unsigned integer of any width, and the result has the type of
  the left operand. The count is a separate quantity, not a second value of
  the shifted type, so `a << n` with `a: u8` and `n: u32` stays valid and a
  signed count is still rejected with `E1025`. The same holds for `<<=` and
  `>>=`, whatever place they write (REQ-CG-0084, ADR-0148).
- Relational and equality operators keep their rule from ADR-0043 and
  ADR-0044. This decision does not change them.
- Floating-point operands: this decision does not change how they are
  handled; it concerns integer types only.

### Code generation

The back ends already retyped a literal operand to the type of the other
operand, but they identified a literal by its value, not by the source. A
binding that holds a constant looked like a literal, so `1 + a` with
`a: u8 = 255u8` retyped `a` to `Int` and computed 256 instead of trapping.
Lowering now retypes a literal on the left from the source expression, so the
generated arithmetic has the type that semantic analysis reports.

## Consequences

- A program that mixed integer types in one operator no longer compiles. The
  fix is an explicit `as` on one operand; the value does not change when the
  conversion is exact.
- Code that relied on the result taking the left type now has to say which
  type it wants, which makes the width of the arithmetic visible.
- In this repository `examples/hardware_register.act`,
  `examples/operator_surface.act` and two fixtures in `tests/pack_cli.rs`
  summed fields of different widths into an `Int`; they convert each field
  with `as Int`. The standard library and the other examples did not mix
  types.
- Compound assignment to a field or an array element that mixed types was
  already rejected by the place's own type check (`E1033`, `E1087`). It now
  reports `E1140`, like a compound assignment to a binding. The operator is
  judged after the place and the value (REQ-CG-0083, ADR-0148).
- `E1140` is documented in `docs/language/diagnostics.md`. The operator
  reference and the user guide describe the rule.

## 2026-12-10: a literal in the subject of a `case`

`case 3000000000 { .. }` was accepted: a literal was checked against its type
where a place, a parameter, an operand or a field gave it one, and the subject
of a `case` gives none.

[REQ-TYPE-0035] An integer literal fits its type wherever it stands. One that
has no suffix and takes no type from its place is an `Int`; the subject of a
`case` is such a place. Another value is `E1068`.

Newly rejected: such a subject.

## 2026-12-23: an operator over a literal is no literal

`~5` was taken for an unsuffixed literal in an argument, a field value, a
payload, a `return` and the value of an arm, and for the operator `~` over an
`Int` in a binding, an assignment, a constant, an element and an operand. In
the first group the program passed the check, computed the `Int` `-6` and
stopped at run time where the place held a `u8`.

A literal is a value that the program writes, not one that an action computes.
The sign is part of how the value is written, so the place that receives the
literal says which type the whole of it has. Any other operator is an action
over a value: the value has a type before the action starts, nothing gives the
literal under it one, and the result has the type of the operand. The place
receives that result like any computed value.

[REQ-TYPE-0065] Only the sign `-` and parentheses are part of an integer
literal. A literal under any other unary operator (`~`, `-%`) is an operand of
that operator: without a suffix it is an `Int`, and so is the result, in every
position. `~5` in a place of another integer type is the mismatch that the
place reports for any `Int` value: `E1025` for an argument and for an arm of an
`if` or a `case` beside a value of another type, `E1026` for a `return`,
`E1027` for a binding, an assignment and a constant, `E1033` for a field,
`E1043` for a payload, `E1087` for an element and `E1140` for an operand. A
suffix gives the operand its type, so `~5u8` is the `u8` `250`.

[REQ-TYPE-0072] An integer literal in a pattern of a `case` may name its type with
a suffix, `3u8` as well as `-3i8`, and the sign is part of the literal: `-3i8` is the
literal `-3` of the type `i8`. The suffix names the type of the subject; another one
is the mismatch `E1048`, whose message names the written type. A literal that its own
type does not hold, such as `-3u8`, is named as it is written.

[REQ-TYPE-0073] A branch of a `case` names the value that it takes, and not a
spelling: `-3i8` and `-3`, `3u8` and `3`, or `0x10` and `16`, are one pattern, and a second branch
without a guard for the same value is the repeated pattern `E1047`.

Newly rejected: an unsuffixed literal under `~` or `-%` as an argument, a field
value, a payload, a returned value and the value of an arm, where the place
holds an integer type other than `Int`. Nothing changes where it holds an
`Int`.

## 2026-12-24: a field and an element judge a value by its own type

Two places did not follow the rule that every other place follows. An `Int`
field took a computed value and a suffixed literal of any integer type:
`Holder { n: s + s, }` with `s: u8` passed the check, although
`Holder { n: s, }` was `E1033`. An element took any suffixed literal and any
cast of a literal: `cells[0] = 30u16;` and `cells[0] = 1 as u16;` passed for an
`Array[u8, 2]`, although `cells[0] = wide;` with `wide: u16` was `E1087`. The
value was converted on the way, and a value that did not fit ended the program
at a conversion that nobody had written (`s: i64` with `3000000000`).

The participants are the owner that is filled, a struct or an array, and the
value that a field or an element receives. The value has a type before the
place receives it: an operator gives its result the type of its operands, a
cast the type that it names and a suffix the type that it names. Only a literal
that names no type is settled by the place. A place that received another type
would have to make a value of its own type out of it, an act that the program
did not write.

[REQ-TYPE-0069] A field, in a struct literal and in an assignment, and an
element of an array take a value of their own type, and an integer literal
without a suffix, which they settle. A computed value, a cast, a literal with a
suffix and a constant have the type that they have at every other place, so one
of another integer type is `E1033` for a field and `E1087` for an element. The
program writes the conversion: `Holder { n: (s + s) as Int, }`.

Newly rejected: in an `Int` field, a computed value and a suffixed literal of
another integer type; in an element of an integer type, a cast of a literal and
a suffixed literal that name another integer type.

## 2026-12-24: the operand of `-` is a number

`-` was accepted over a value of any type (GitHub issue #250). `-on` with `on: Bool`
stopped at run time as an integer overflow, `-color` gave a variant back, and
`-data` with a `Buffer` subtracted the address of its bytes from zero or did not
build. The other operators over one value always named what they take.

`-` is an action over a number and gives a number of the same type. A number is
a value and takes part without a role (ADR-0126). A `Bool` and a variant of an
enum are values and no numbers. A buffer, a struct and a value of a type
parameter without a bound are participants: they have an owner and a state, an
action over them names a role, and `-data` names none, so nothing would say what
becomes of `data`.

[REQ-TYPE-0075] The operand of the unary operator `-` is an integer, a float or a
value of a type parameter with the bound `Numeric`, and the result has the type
of the operand. Any other operand is `E1025` at the operand, with the expected type
`numeric`.

Newly rejected: `-` over a `Bool`, a `String`, a `Buffer`, a struct, an enum, a
view of one of them, and a value of a type parameter without the bound
`Numeric`.

## 2026-12-25: a number that an action of the language takes

`Buffer[n]` and the bounds of `raw_slice` refused `n: u16` and took `n + 1`, `8u16`,
`size_of[u64]()` and every other computed number, whatever its type (GitHub issues
#329, #354). `Buffer[n + 1]` with `n: i64 = 5000000000` lost the upper bits and
made a buffer of another length. `println(value: x)` refused `x: u8` and wrote
`x + 0`.

The number is a value and takes part without a role (ADR-0126); what the action
asks of it is its type, and one number has one type however the program computed
it. The length of a buffer and a position in it are what `buffer_length` gives
back, an `Int`. The console has no type of its own for the number: it writes the
one that it is given.

[REQ-TYPE-0086] An action of the language judges a number by its type and never by
the form that computed it.

| Number | Taken | Otherwise |
|---|---|---|
| the length `n` of `Buffer[n]` | `Int` | `E1021` |
| `start` and `length` of `raw_slice` | `Int` | `E1021` |
| `int:` and `value:` of `print`, `println`, `eprint` and `eprintln` | an integer of up to 64 bits | `E1139` for a wider one |
| `byte:` of `append` | every integer; the program stops at one that is no byte | `E1021` |
| `start` and `end` of `crc32` | every integer, an `Int` among them; a range that the buffer does not have gives `-1`, and the program stops at a bound above the limit of `i64` (GitHub issue #365) | `E1021` |
| `start` and `end` of `crc32_matches` | what `crc32` takes; the answer is `0`, no match, for a range that the buffer does not have (GitHub issue #381) | `E1021` |
| `expected` of `crc32_matches` | every integer. A checksum is a number from 0 to 2^32 - 1, so a number outside of it matches nothing. `-1` matches nothing too, also when `crc32` gave it for a range that the buffer does not have: two missing ranges are no equal checksums (GitHub issue #381) | `E1021` |
| the numbers of `validate_fixed_frame` | every integer; the answer is `0`, no valid frame, for a number below zero, a version above 65535 and a range that the buffer does not have (GitHub issue #381) | `E1021` |

An unsuffixed literal is an `Int` there. Another integer is converted by the
program: `Buffer[n as Int]`; the conversion stops the program at a number that is
no `Int`. The value of a constant parameter is a `Usize`, so `N` sizes a buffer as
`Buffer[N as Int]`.

[REQ-TYPE-0105] `crc32` gives an `i64`. Its answer is a checksum, a number from 0 to
2^32 - 1, or `-1` for a range that the buffer does not have, and `i64` is the smallest
signed type that holds all of them. A place of another type gets it by a conversion, which
says what happens to a number that does not fit: `crc32(buffer: abs b, start: 0, end: 2) as
Int` stops the program there. (Changed 2027-01-01. The type was `Int`, which does not hold
one half of all checksums. `show(x: sum)` with such a `sum` stopped the program at the
call, and the source says nowhere that a number is converted there.)

[REQ-TYPE-0091] So a literal without a suffix that no `Int` holds is `E1068` for the
byte of `append`, for every number of `crc32`, `crc32_matches` and
`validate_fixed_frame`, for the start and the length of `raw_slice` and for the value of
`copy`, as it is for a length, an index and a number that the console
writes. A wider number has the suffix of its type: `expected: 3421780262u32` compares
with that checksum. (Added 2026-12-27, GitHub issue #390.
`append(handle: ins b, byte: 4294967297)` appended the byte 1, the lower bits of the
literal, and `crc32(buffer: abs b, start: 0, end: 4294967297)` was the checksum of one
byte. `raw_slice` and `copy`: GitHub issue #394. `copy(value: 4294967297)` was 1, and a
view with that `start` began at the byte 1. `copy(value: 4294967297i64)` copies the
number.)

[REQ-TYPE-0097] A view takes the type of what it observes and gives it none. So a literal
without a suffix after `ref` is an `Int`, and one that no `Int` holds is `E1068`: in
`abs x = ref 4294967297;`, in `look(x: ref 4294967297)` and in an arm after `ref`.
`ref 4294967297i64` observes an `i64`. A place that expects a view of another type compares
the two types: `abs x: i64 = ref 4294967297;` is `E1027`. (Added 2026-12-27, GitHub issue
#400. The view of such a literal showed its lower bits, the number 1.)

[REQ-TYPE-0100] `~` is an action, and its operand is a value before the action starts. So a
literal without a suffix under `~` is the `Int` that REQ-TYPE-0065 says, and one that no `Int`
holds is `E1068`: in `erg x = ~4294967297;`, `f(k: ~4294967297)`, `1 + ~4294967297`,
`~-4294967297`, `~4294967297 as i64` and in an arm. `~4294967297i64` is an `i64`. A place of
another type than `Int` compares the two types first: `erg x: i64 = ~4294967297;` is `E1027`.
(Added 2026-12-27, GitHub issue #408. The literal was cut to 32 bits before the action, so the
first binding held -2.)

[REQ-TYPE-0102] `-%` takes its operand as `~` does (REQ-TYPE-0100): a literal without a suffix that
no `Int` holds is `E1068`, as in `erg x = -%4294967297;`. The one literal beside them is
`-%2147483648`, with or without parentheses. The result of the action is the smallest `Int`, so
the program writes that number with it, as it does with `-2147483648`. (Added 2026-12-27, GitHub
issue #415. The literal was cut to 32 bits before the action, so `-%4294967297` was -1.)

[REQ-TYPE-0103] A shift acts on its left operand, and the count is a number of its own that
gives it no type. So a literal without a suffix on the left is the `Int` that REQ-TYPE-0065
says, and one that no `Int` holds is `E1068`, as in `println(int: 4294967297 << 2u32)` and
`(4294967297 >> 1u32) as i64`. `4294967297i64 << 2u32` shifts an `i64`. A place of another type
than `Int` compares the two types first: `erg x: i64 = 4294967297 << 2u32;` is `E1027`.
(Added 2026-12-28, GitHub issue #417. The literal was cut to 32 bits before the action, so the shift gave 4.)

Newly rejected: a computed number, a literal with a suffix and `size_of` of another
integer type than `Int` as a length or a bound, and `println(value: x)` with a
computed number of 128 bits, which did not build. Newly accepted:
`println(value: x)` with an integer of another type than `Int`, and an `Int` that is
no literal among the numbers of `crc32`, `crc32_matches` and `validate_fixed_frame`.
