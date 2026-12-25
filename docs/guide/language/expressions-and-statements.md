# Expressions and statements

Actus distinguishes expressions that produce values from statements that only
perform an action or change control flow.

## Statement conditionals

A statement `if` performs a guarded action:

```actus compiles
verb count_up(erg count: Int) -> Int {
    erg index = 0;
    loop {
        if index >= count {
            break;
        }
        index += 1;
    }
    return index;
}
```

Its branches do not produce a value. The condition must be `Bool`.

## Conditional expressions

An expression `if` produces one value:

```actus compiles
verb choose(erg ready: Bool, erg primary: u32, erg fallback: u32) -> u32 {
    erg selected: u32 = if ready {
        primary
    } else {
        fallback
    };
    return selected;
}
```

The value branches must have compatible types, unless one branch diverges with
`return`, `break`, or `continue`.

Only the taken branch takes part, in every place a conditional value stands,
and a scalar declared outside that the taken branch assigns, adds to or lends
with `ins` is in the state that branch left it in afterwards. A conditional
value may stand inside a branch of another one: as the value of the branch, in
a statement of the branch or in the condition of an `else if`. The inner
conditional is a participant of the outer branch, so it acts only when that
branch is taken.

## Loops

Use a bounded `for` when the iteration range is known and a `loop` when early
termination or carried state is the clearer representation:

```actus compiles
import { open std::io };

verb show(abs values: Array[u8, 8], erg count: u32) {
    for erg index in 0..5 {
        println(int: index);
    }

    for erg index: u32 in 0..count {
        println(int: values[index] as Int);
    }
}
```

Without a type the index takes the type of the range's start, which is `Int`
for a plain number such as `0`. With a type, plain numbers in the range take
that type.

`break` leaves the nearest loop and `continue` begins its next iteration.
Ownership cleanup is performed at the relevant scope boundary.

## Assignment

Assignment changes an owned mutable place:

```actus compiles
verb main() -> Int {
    erg count: u32 = 0u32;
    count = 1u32;
    count += 1u32;
    return count as Int;
}
```

The left side must be writable and its type must match the assigned value.
Indexed and field places retain their bounds and ownership checks.

## Operators

Arithmetic, comparisons, logical operators, bitwise operators, shifts,
division, and remainder are typed operations. Read the [operator reference](operators.md)
for precedence and operand contracts.

## Case

A `case` whose value is used hands one value to the place that receives it, so
its arms agree on one type. The value of a block arm is the expression that ends
it, which is written with a `;` like every statement of the block, or, when an
`if` ends the block, the value of the arm of that `if` which ran. Only the
blocks of an `if` expression may write their last expression without a `;`. An unsuffixed literal takes the type of the place:

```actus compiles
verb main() -> Int {
    erg level = 2;
    erg step: u8 = case level {
        0 => 1,
        _ => {
            if level > 5 {
                20;
            } else {
                10;
            }
        },
    };
    return step as Int;
}
```

A `?` in any of these arms leaves the verb from there and releases what the arm
and the scopes around it hold.

`case` selects among enum or typed result variants. Each branch must satisfy
pattern coverage and ownership rules. See [enums](enums.md) and [case and
branch ownership](../ownership/case-and-branch-ownership.md).
