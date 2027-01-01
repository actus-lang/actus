# Types: complete rules

This page holds the full detail of its subject. The shorter handbook pages explain the subject first in everyday words.

## 6. Types

### 6.1 Built-in and primitive types

The compiler knows these central types:

| Type | Meaning | Typical use |
|---|---|---|
| `Int` | implementation-level integer used by the current hosted/runtime ABI | exit codes, runtime status values, simple counters |
| `Bool` | boolean truth value | conditions, flags, comparisons |
| `String` | the value of a text written in the source; it has no owner and every read copies its address (ADR-0156) | text output and text APIs |
| `Buffer` | owned, bounded byte storage with live length and capacity | packets, files, byte-oriented I/O |
| `Array[T, N]` | fixed-capacity contiguous storage of `N` values of `T` | embedded tables, bounded state, fixed frames |
| `Map` | reserved name; it has no operations yet | none |
| `Void` | the type that holds nothing | the result of a verb that hands nothing back, and a payload slot that holds nothing (`Result[Void, E]`); no parameter, binding, field, constant or array element has it (`E1141`) |
| `Usize` | target-sized unsigned index family | array and buffer indexing |
| `u1` through `u128` | unsigned fixed-width integer families | bit fields, protocol fields, registers |
| `i1` through `i128` | signed fixed-width integer families | signed bounded arithmetic |
| `f32` | 32-bit floating-point family | only where backend and contract support it |
| `f64` | 64-bit floating-point family | only where backend and contract support it |

Every width from 1 through 128 is built by both back ends: literals, arithmetic
with its overflow checks, casts with their range checks, loops, elements, fields
and indexes. A width that no machine integer has is stored in the next wider one,
and a number wider than 64 bits costs several instructions for each operation (a
division of 128-bit numbers is the most expensive one). `print` and `println`
take no number of more than 64 bits (`E1139`): cast it to `i64` or `u64` first.

### 6.2 User-defined types

- `struct Name { ... }` models a product/aggregate type.
- `enum Name { ... }` models a tagged union/sum type.
- `pack Name { ... }` models an explicitly laid out storage representation.
- `role Name { ... }` models a callable contract.
- `Array[T, N]` and generic declarations compose existing types.

### 6.3 Generic types

Generic parameters are written in square brackets:

```actus compiles
struct Box[T] {
    erg item: T,
}

verb identity[T](erg item: T) -> T {
    return item;
}
```

Role-bounded generic declarations use a bound:

```actus compiles
role Reader {
    verb read(ins self: Self, ins buffer: Buffer) -> Int;
}

struct BufferedReader[Source: Reader] {
    erg source: Source,
    erg buffer: Buffer,
}
```

Generic dispatch is primarily static. A concrete instantiation must have
deterministic layout and native symbol generation. A role bound says what the
type can do; there are no associated types, no specialization by the program,
and no generic metaprogramming.

#### 6.3.1 Const generic parameters

Actus supports a production const-generic slice. A const parameter is distinct
from a type parameter and represents a compile-time bounded numeric value, not
mutable runtime storage:

```actus compiles
struct Record {
    erg marker: u8,
}

struct Fabric[N: Usize] {
    erg records: Array[Record, N],
}

verb make_fabric() -> Fabric[8] {
    return Fabric[8] {
        records: Array[Record, 8](),
    };
}
```

The supported domain is `Usize`: the argument is an integer literal that it
holds, from 0 to 18446744073709551615, or another const parameter. The
compiler preserves the const argument in generic identity, layout identity,
specialized native symbols, and deterministic cache/build decisions.

The following are required compiler behaviors:

- `N: Usize` is parsed as a const parameter, not as an invalid primitive type
  or an ordinary type bound;
- the argument is resolved before semantic layout and native lowering;
- runtime expressions are rejected in const-generic positions;
- negative, overflowing, or otherwise unrepresentable arguments are rejected
  before code generation, and so is 0 for the capacity of an array;
- the const value is not silently allocated as mutable runtime state;
- missing arguments, wrong domains, duplicate parameters, and unresolved
  const references receive deterministic diagnostics.

Const expressions and additional compile-time positions beyond the bounded
`Array` capacity slice are not silently implied by this feature. However, once
a const parameter is declared on a generic verb, its value may be used as a
compile-time expression value inside that verb:

```actus compiles
verb capacity[N: Usize]() -> u32 {
    if 0u32 < (N as u32) {
        return N as u32;
    }
    return 0u32;
}

verb main() -> Int {
    return capacity[4]() as Int;
}
```

The compiler specializes `N` to the concrete literal before native lowering.
This works through casts, binary expressions, conditions, indexing, and
nested expression arguments. Explicit generic verb calls use the same square
bracket syntax as generic type applications. A const argument must still be
a compile-time `Usize` literal or an already-declared const
parameter; runtime expressions, nested type applications, and
reference-role-qualified arguments are rejected.

Do not assume that arbitrary constant arithmetic is accepted as a generic
argument, or that a const parameter is a mutable runtime binding. Use a
named `const` for reusable compile-time expressions outside a generic
parameter's specialization contract.

### 6.4 `Option` and `Result`

The compiler supplies the canonical generic enum shapes:

```actus compiles
enum Option[T] {
    Some(T),
    None,
}

enum Result[T, E] {
    Ok(T),
    Err(E),
}
```

Use `Option[T]` when a value may be absent without using null. Use
`Result[T, E]` when an operation can succeed or fail with a typed error.

```actus compiles
enum ReadError {
    Failed,
}

verb lookup(abs input: Buffer) -> Option[Int] {
    if buffer_length(buffer: abs input) == 0 {
        return Option[Int].None;
    }
    return Option[Int].Some(input[0] as Int);
}

verb read_value() -> Result[Int, ReadError] {
    return Result[Int, ReadError].Ok(7);
}
```

Variant construction uses `Type[Arguments].Variant(...)`. `Ok(...)` and `Err(...)`
may leave the type out where the place that receives the value names it: a declared
type, a field, a parameter, an assignment or the result of the verb. Where no place
does, as before a `?` or in a statement that drops the value, the type is written
(`E1067`).

```actus compiles
enum ReadError {
    Failed,
}

struct Reading {
    value: Result[Int, ReadError],
    tries: Int,
}

verb read(erg ready: Bool) -> Result[Int, ReadError] {
    if !ready {
        return Err(ReadError.Failed);
    }
    return Ok(7);
}

verb retried(erg ready: Bool) -> Result[Reading, ReadError] {
    return Ok(Reading { value: Ok(3), tries: read(ready: ready)?, });
}
```

Pattern matching extracts payloads. `?` propagates a compatible `Err` from a
fallible expression.

When native lowering extracts a regular enum payload from another enum, it
materializes an owned payload allocation before the binding is used. This keeps
`dat` transfers and cleanup on valid allocation boundaries; inline struct
payloads continue to use their containing storage directly. Compiler changes
must preserve this distinction and cover both accepted execution and cleanup
regressions.
