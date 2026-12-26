# Conditions, loops, and assignment: complete rules

This page holds the full detail of its subject. The shorter handbook pages explain the subject first in everyday words.

## 11. Conditions, loops, and assignment

### 11.1 If statements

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

The condition must be `Bool`. Branches are normal blocks and preserve
ownership/cleanup semantics.

### 11.2 If expressions

```actus compiles
verb choose(erg ready: Bool) -> u32 {
    erg selected: u32 = if ready {
        41u32
    } else {
        7u32
    };
    return selected;
}
```

Both value-producing branches must unify to a compatible type. A diverging
branch may be used where the other branch determines the expression type.
Nested and `else if` forms must be tested through parser, semantic, and native
execution layers.

Only the taken branch takes part, in every place an `if` or `case` value
stands, and a scalar declared outside that the taken branch assigns, adds to or
lends with `ins` is in the state that branch left it in afterwards. A conditional
value may stand inside a branch of another one: as the value of the branch, in
a statement of the branch or in the condition of an `else if`. It acts only
when that branch is taken.

### 11.3 Loops

```actus compiles
verb odd_sum(erg limit: Int) -> Int {
    erg number = 0;
    erg sum = 0;
    loop {
        if number >= limit {
            break;
        }
        number += 1;
        if number % 2 == 0 {
            continue;
        }
        sum += number;
    }
    return sum;
}
```

`break` and `continue` target the nearest enclosing loop. They unwind local
owned values correctly. Loop-carried state must be initialized and updated in
an ownership-safe way.

Actus also supports two bounded `for` forms:

```actus compiles
verb sum(abs values: Array[u32, 8]) -> u32 {
    erg total: u32 = 0u32;
    for erg index: u32 in 0..8 {
        total += index;
    }

    for erg index: u32 in values {
        total += values[index];
    }
    return total;
}
```

The range is half-open: `start` is included and `end` is excluded. Both range
bounds must have the integer type of the `erg` index binding. A plain integer
literal bound takes that type. Without a declared type, the binding takes the
type of `start`, and `Int` when `start` is a plain literal, so
`for erg index in 0..8` counts with `Int`, and so does `for erg index in values`. A written
index type has to hold every index of the array: `u8` counts up to 256 elements. Empty and reversed ranges execute zero times. Values that overflow
the declared bound type are rejected during semantic analysis.

The type that the loop counts with is an integer type of the language: `Int`,
`Usize`, or `u1` to `u128` and `i1` to `i128`. It is the type that the written
name names, not the name: a struct, an enum or a type parameter is rejected
with `E1025` at the binding, also when the program names it `Int` or `Usize`.
The message then names what it found by its identity, such as `demo::Usize`,
so that it is not read as the type of the language.

The collection form is index iteration over a statically known `Array[T, N]`.
It also supports pack fields backed by fixed arrays. The compiler derives the
finite bound from the array layout; the loop does not discover a runtime
length. The binding is an explicit `erg` integer index. `abs`, `ins`, and `dat`
bindings are parsed but rejected by semantic analysis in the current profile.

Dynamic collections, scalar sources, unbounded iterators, runtime length
discovery, and hidden collection allocation are not valid `for` sources. Native
lowering emits integer condition, body, increment, and exit blocks. `continue`
always targets the increment block, so it cannot skip index advancement. The
existing cleanup plan applies to `break`, `continue`, nested loops, and early
return. Formatter, definition lookup, and hover preserve and expose the loop
binding like other local bindings.

`repeat erg index: u32 in start .. end { ... }` is a readability helper for the
same bounded range contract. The compiler expands it to canonical `for` form
before semantic analysis; formatter output uses the canonical `for` spelling.
It does not add callbacks, allocation, dynamic bounds, or a second ownership
model.

### 11.4 Assignment

Simple assignment:

```actus compiles
struct State {
    flags: u8,
}

verb assign(ins packet: Buffer, ins state: State, erg index: Int, erg byte: u8) -> u32 {
    erg counter = 0u32;
    counter = 1u32;
    packet[index] = byte;
    state.flags = state.flags | 0x01u8;
    return counter;
}
```

Compound assignment is supported for scalar, field, index, and pack-field
places where the operator and types are valid:

```actus compiles
struct State {
    flags: u8,
}

verb mark(ins packet: Buffer, ins state: State, erg offset: Int, erg mask: u8) -> u32 {
    erg index = 0u32;
    index += 1u32;
    state.flags |= 0x01u8;
    packet[offset] ^= mask;
    return index;
}
```

The place is judged first, then the value, and then the operator between them:
a place that may not be written is reported before a value of another integer
type. The left-hand place must be evaluated exactly once. Native lowering must
calculate an address, load, operate, and store through that same place. Never
rewrite a compound assignment into a duplicated side-effecting index or field
calculation by hand.
