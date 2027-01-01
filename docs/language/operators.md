# Actus Operator Reference

Version: 0.1

Status: Implemented Alpha language surface

This reference describes operators implemented by the compiler. Operator
validation happens before native code generation; Actus does not insert
implicit numeric conversions.

## Precedence and result types

Operators bind from tighter to looser as follows:

| Precedence | Operators | Result |
| --- | --- | --- |
| 1 | postfix `.field`, `[index]`, `?` | operand-dependent |
| 2 | unary `!`, `~`, `-`, `-%` | operand-dependent |
| 3 | `as` (checked cast) | target type |
| 4 | `*`, `*%`, `*\|`, `/`, `%` | numeric/integer |
| 5 | `+`, `-`, `+%`, `-%`, `+\|`, `-\|` | numeric |
| 6 | `<<`, `>>` | left integer type |
| 7 | `&` | left integer type |
| 8 | `^` | left integer type |
| 9 | `\|` | left integer type |
| 10 | `<`, `<=`, `>`, `>=` | `Bool` |
| 11 | `==`, `!=` | `Bool` |
| 12 | `&&` | `Bool` |
| 13 | `\|\|` | `Bool` |

Binary operators and `as` are left-associative. Parentheses explicitly
override this table.

A prefix operator applies to its operand before a following `as`: `-1 as u8` is
`(-1) as u8` and `-x as i64` negates `x` in its own type and then casts the
result. To cast first and negate afterwards, write the parentheses:
`-(x as i64)`. A postfix form binds tighter than a prefix operator, so
`-v.count as u8` is `(-(v.count)) as u8`. `as` binds tighter than every binary
operator: `a - 1 as u8` is `a - (1 as u8)`, and `x as u8 + 1` is
`(x as u8) + 1`.

## Operand contracts

- Relational operators require two integer operands of the same integer type
  or two floating-point operands of equal width (ADR-0120). Integer operands
  of different types, such as `u8` and `u32`, `i8` and `u8`, or `Int` and
  `i32`, are rejected with `E1140`; convert one side with `as`. An unsuffixed
  integer literal, on either side, takes the type of the other operand and
  must fit it, so `100 < x` and `x < 100` are valid for `x: u8`, and
  `-1 < x` is rejected with `E1068`.
- `==` and `!=` follow the same rule for integers and also compare `Bool`
  values and payload-free enums; they return `Bool`.
- `+`, `-`, `*`, `/`, `%`, the wrapping and saturating forms, `&`, `|`, `^`
  and their compound assignments require both operands to have the same
  integer type, and the result has that type (ADR-0119). Operands of
  different integer types, such as `u8` and `u32`, `u32` and `i32`, `i8` and
  `u8`, or `u8` and `Int`, are rejected with `E1140`; convert one side with
  `as`. An unsuffixed integer literal, on either side, takes the type of the
  other operand and must fit it, so `x + 1` and `1 + x` are valid for
  `x: u8` and `x + 300` is rejected with `E1068`. A suffixed literal, a cast
  and a constant expression such as `2 * 3` keep their own type.
- `%` requires integer operands. A zero divisor is a deterministic runtime
  trap unless the semantic analyzer can prove the divisor is zero, in which
  case it reports `E1092` before code generation.
- `&&` and `||` require `Bool` operands and short-circuit the right operand.
  `!` requires and returns `Bool`.
- `&`, `|`, `^`, and `~` require integer operands and preserve the validated
  integer width and signedness.
- The sign `-` is part of an integer literal and every other unary operator is
  an operator over it (ADR-0119): `~5` is an `Int` in every position, so a `u8`
  place rejects it like any `Int` value. Write the type at the literal: `~5u8`
  is `250`, and `~3000000000` is `E1068`, because no `Int` holds the operand.
- Shifts require an integer left operand and an unsigned integer count. A
  count outside the destination width traps at runtime; a statically known
  invalid count reports `E1093`.

## Integer overflow

Integer arithmetic never wraps silently (ADR-0115):

- `+`, `-`, `*`, unary `-` and `+=`, `-=`, `*=` trap when the result does not
  fit the operand type, in every build profile. Unsigned types trap too:
  `0u8 - 1u8` traps. The trap is the same deterministic trap as division by
  zero.
- `+%`, `-%`, `*%`, unary `-%` and `+%=`, `-%=`, `*%=` wrap modulo 2^N, for
  hashes, checksums and sequence counters. `250u8 +% 10u8` is `4`.
- `+|`, `-|`, `*|` and `+|=`, `-|=`, `*|=` clamp to the type's minimum or
  maximum. `250u8 +| 10u8` is `255`; `5u8 -| 10u8` is `0`.

Unary `-` also applies to `f32` and `f64`. A negative float literal such as
`-1.5f64` or `-0.0f64` is one constant, and `-x` on a float binding is IEEE 754
negation: it flips the sign and never traps. `-%` requires an integer operand. A
literal without a suffix under `~` or `-%` is an `Int` before the operator acts, so
`-%4294967297` is `E1068`; `-%2147483648` is the smallest `Int` (REQ-TYPE-0102). The
count of a shift gives the number that it moves no type either: `4294967297 << 2u32` is
`E1068`, and `4294967297i64 << 2u32` is an `i64` (REQ-TYPE-0103).
The operand of `-` is a number: an integer, a float, or a value of a type
parameter with the bound `Numeric`. Any other operand, such as a `Bool`, a
variant of an enum, a buffer or a struct, is `E1025` (ADR-0119).

Wrapping and saturating operators require integer operands. A trapping
operation whose operands are integer literals and whose result does not fit
its type is rejected with `E1138` before code generation; for `/` that is the
minimum signed value divided by `-1`, and a sign before another sign, as in
`-(-128i8)`, is such an operation too. At run time the same division traps
with `integer overflow`, while `MIN % -1` is `0` and never traps, on every
backend and profile.

## Checked casts and indexing

`expr as Type` is an explicit checked primitive integer cast. Constant values
outside the target range are rejected during semantic analysis. A negated
literal is one signed constant, so `-128 as i8` is valid and `-1 as u8` is
rejected with `E1091`. Dynamic casts
perform a native range check and trap on overflow or underflow. A cast never
changes ownership or allocates.

`Array[T, N]` and `Buffer` support dynamic indexing with `Int`, `Usize`, and
unsigned primitive integer types. Array capacity and Buffer length are checked
before the native load or store; an invalid index traps deterministically.
Array slots may be passed as exclusive `ins` loans without copying the array.

A scalar and a `String` are copied by every read and have no ownership state
(ADR-0126, ADR-0156), so
`copy(value: abs value)` is optional for them. The operation requires the `abs`
role and is accepted for scalars and a `String`, for structs, enums and packs declared
`meta copy`, and for arrays of copy types (ADR-0124). It preserves the type and
does not consume the caller, and its result is an owned value that an `erg` or
`dat` argument accepts. Buffers, resources, cleanup-bearing
aggregates, and other user-defined types are rejected.

Pack fields are read and written through native shift/mask lowering. Source
code uses field access rather than manually reproducing the packed layout.

## Accepted examples

```actus compiles
verb classify(erg sample: u8, erg limit: u8) -> Bool {
    return sample < limit && sample != (0 as u8);
}

verb widen(erg small: u8, erg wide: u32) -> u32 {
    return (small as u32) + wide + 1;
}

verb mask(erg input: u8) -> u8 {
    erg count: u8 = 1;
    erg mask: u8 = 0x0F;
    return (input & mask) << count;
}
```

## Rejected examples

```actus fails=E1140
# Signed and unsigned values are not implicitly converted.
verb invalid(erg left: i8, erg right: u8) -> Bool {
    return left < right;
}
```

```actus fails=E1140
# Operands of an arithmetic or bitwise operator have one integer type.
verb invalid_sum(erg small: u8, erg wide: u32) -> u32 {
    return small + wide;
}
```

```actus fails=E1092
# The semantic analyzer rejects a statically known zero divisor.
verb invalid_remainder() -> Int {
    return 7 % 0;
}
```
