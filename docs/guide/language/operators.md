# Operators

Operators are typed expressions. Their operands must satisfy the operator's
contract; Actus does not silently convert unrelated numeric types.

## Arithmetic

`+`, `-`, `*`, `/`, `%`, the wrapping forms `+%`, `-%`, `*%`, the saturating
forms `+|`, `-|`, `*|`, the bitwise operators `&`, `|`, `^`, and the compound
assignments built from them take two operands of the same integer type. The
result has that type. `Int`, `i32`, `Usize`, and `u64` are different types.
Mixing two types is the compile error `E1140`; convert one side with `as`:

```actus compiles
verb add(erg small: u8, erg wide: u32) -> u32 {
    erg total: u32 = (small as u32) + wide;
    return total;
}
```

An unsuffixed integer literal takes the type of the other operand, on either
side, so `small + 1`, `1 + small`, and `small += 1` are valid when `small` is
a `u8`. The literal must fit that type: `small + 300` is rejected. A suffixed
literal such as `4u32`, a cast, and a constant expression such as `2 * 3`
keep their own type. Shift counts are not part of this rule.

Prefix operators bind tighter than `as`, and `as` binds tighter than every
binary operator. `-x as i64` negates `x` in its own type and then casts;
`-(x as i64)` casts first. `-128 as i8` is valid, `-1 as u8` is rejected with
`E1091`, and `a - 1 as u8` is `a - (1 as u8)`.

## Comparisons

Comparisons produce `Bool`. Two integer operands of `<`, `<=`, `>`, `>=`, `==`
and `!=` have the same integer type, like the arithmetic operators; mixing
`u8` and `u32`, or `Int` and `i32`, is the compile error `E1140`. An
unsuffixed literal on either side takes the other operand's type and must fit
it (ADR-0120):

```actus compiles
verb classify(erg count: u32, erg limit: u32, erg small: u8) -> Int {
    if count >= limit {
        return 1;
    }
    if 100 < small {
        return 2;
    }
    return 0;
}
```

## Logical operators

Logical operators combine `Bool` values. They use short-circuit evaluation, so
the right side of `&&` or `||` may not be evaluated.

## Bitwise and shift operators

Bitwise operators and shifts work on compatible integer widths. Use explicit
fixed-width types for masks, registers, and protocol fields. Shift counts are
checked against the operand width. A shift has the type of the value that is
shifted; the count is an unsigned integer, or a literal without a suffix that is
not below zero (`E1093`). The
count is a number of its own, so `<<=` and `>>=` take a count of any unsigned
type for a binding, a field, an element and a field of a `pack`:

```actus compiles
struct Mask { bits: Int, }

verb main() -> Int {
    erg count: u8 = 2;
    erg mask = Mask { bits: 1, };
    mask.bits <<= count;
    return mask.bits;
}
```

Only the sign `-` is part of a literal. `~5` is the operator `~` over an `Int`,
so it has the type `Int`; write `~5u8` for a `u8`.

## Division and remainder

Division and remainder require a valid non-zero divisor. Runtime-invalid
operations follow the compiler's checked failure or trap contract for the
selected type and target.

Signed division of the minimum value by `-1` has no representable result and
stops the program with `integer overflow`, including when both operands are
constants. The matching remainder `MIN % -1` is `0` and never fails.

## Failed runtime checks

Integer overflow, division by zero, out-of-range shift counts and casts, and
indexes outside an array stop the program. A program built as an executable
reports what failed and where, then exits with status 101:

```text
error: integer overflow at src/main.act:3:17
```

Objects and freestanding builds execute the target's trap instruction
instead, because they may run without the Actus runtime (ADR-0117).

Read [types and literals](types-and-literals.md) for casts and numeric bounds,
and [the repository operator reference](../../language/operators.md) for the
complete precedence and operand table.
