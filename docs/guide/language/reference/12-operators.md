# Operators: complete rules

This page holds the full detail of its subject. The shorter handbook pages explain the subject first in everyday words.

## 12. Operators

Precedence, from tightest to loosest:

| Level | Operators |
|---:|---|
| 1 | postfix `.field`, `[index]`, `?` |
| 2 | unary `!`, `~`, `-`, `-%` |
| 3 | `as` |
| 4 | `*`, `/`, `%` |
| 5 | `+`, `-` |
| 6 | `<<`, `>>` |
| 7 | `&` |
| 8 | `^` |
| 9 | `|` |
| 10 | `<`, `<=`, `>`, `>=` |
| 11 | `==`, `!=` |
| 12 | `&&` |
| 13 | `||` |

Binary operators and `as` are left-associative. Parentheses override
precedence and change nothing else: `(a)` is the participant `a`. A prefix operator binds tighter than `as`: `-1 as u8` is
`(-1) as u8` (rejected at compile time with `E1091`), `-128 as i8` is the valid
`(-128) as i8`, and `-x as i64` negates `x` before the cast. Write
`-(x as i64)` to cast first. `as` binds tighter than every binary operator, so
`a - 1 as u8` is `a - (1 as u8)`.

### Numeric operators

`+`, `-`, `*`, `/`, and `%` (and the wrapping `+%`, `-%`, `*%`, the
saturating `+|`, `-|`, `*|`, and `&`, `|`, `^`) take two operands of the same
integer type and produce that type. Integer families preserve declared width
and signedness. There is no automatic promotion between `u8`, `u32`, `Int`,
or signed/unsigned families: operands of different types are rejected with
`E1140`, and one side is converted with `as`. Compound assignments such as
`+=` follow the same rule (ADR-0119).

An unsuffixed integer literal operand, on either side, takes the type of the
other operand and must fit it. A suffixed literal, a cast, and a constant
expression such as `2 * 3` keep their own type.

An unsuffixed integer literal also takes the integer type of the place it is
stored in: a struct field in a literal or an assignment, an array element, an
enum payload (including `Option[u8].Some(2)`), an argument for a parameter, and
the arms of an `if` or `case` whose value has a declared type. So
`S { a: 200, }` is a `u8` when `a: u8`, and `erg a: u8 = if c { 1 } else { 2 };`
types both arms as `u8`. The literal must fit that type (`E1068` otherwise),
and a literal with a suffix of another type is still a mismatch. An unsuffixed
floating literal takes the type `f32` of such a place in the same way:
`Option[f32].Some(1.5)` holds an `f32`.

### Comparisons

`<`, `<=`, `>`, and `>=` return `Bool`. Integer operands must have the same
integer type, so `u8` and `u32`, `i32` and `Int`, or `i8` and `u8` are rejected
with `E1140`; convert one side with `as`. Floating-point operands must have
the same width. An unsuffixed integer literal on either side takes the type of
the other operand and must fit it (ADR-0120).

`==` and `!=` follow the same rule for integers and also compare `Bool`
values and enums whose variants carry no payload.

### Logical operators

`&&` and `||` require booleans and short-circuit the right side. `!` requires
and returns `Bool`. Do not use bitwise operators as boolean operators unless
the operands are explicitly integer masks.

### Order of evaluation

Every part of a statement is evaluated once, in the order it is written: the
operands of an operator, the arguments of a call, the fields of a literal, the
payload of a constructor, the index of an element, the indexes of an assigned
place and then its value (ADR-0133). A scalar is read where it is written:

```text
erg c = 1;
erg x = c + bump(x: ins c) * 10;    # bump adds 5: 1 + 6 * 10 = 61
```

A participant that an argument names takes part when the call acts, after all
the arguments were evaluated: `look(p: abs p, n: poke(p: ins p))` observes what
`poke` left. An assignment takes its place then as well, so an index outside the
place stops the program after the value was evaluated. A compound assignment reads
its target before it evaluates its value, and stops before it.

### Bitwise and shift operators

`&`, `|`, `^`, and `~` require integer operands and preserve the validated
width/signedness. Shifts require an integer left operand and an unsigned count.
An invalid count traps at runtime or is rejected statically when known.

### Division and remainder

Division and remainder by zero are deterministic failures. A statically known
zero divisor is rejected during semantic analysis. A dynamic zero divisor is
handled by the native runtime failure path.
