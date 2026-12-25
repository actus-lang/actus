# Types, literals, and numeric safety

Actus types describe the width, layout, ownership-relevant shape, and failure
behavior of values.

## Primitive types

Common primitive types include `Bool`, `Int`, fixed-width unsigned integers
such as `u8`, `u16`, `u32`, and `u64`, and fixed-width signed integer types.
Use fixed-width integers when a width is part of a protocol, file, register, or
ABI contract.

Integer literals may include an explicit suffix:

```actus compiles
verb main() -> Int {
    erg byte: u8 = 0u8;
    erg count: u32 = 12u32;
    erg status: Int = 0;
    return status + (byte as Int) + (count as Int);
}
```

Use a suffix when the intended width matters. Unsuffixed literals may receive a
known integer type in supported checked contexts when the value fits.

## Explicit casts

Conversions use `as`:

```actus compiles
verb main() -> Int {
    erg count: u32 = 12u32;
    return count as Int;
}
```

Actus does not silently promote or convert incompatible numeric types. A cast
is checked for the target type's range. Static overflow is rejected during
semantic analysis; runtime-only overflow follows the native checked path.

## Boolean values

Conditions require `Bool`. Integer values are not implicitly treated as true or
false:

```actus compiles
verb exit_code(erg ready: Bool) -> Int {
    if ready {
        return 0;
    }
    return 1;
}
```

Use comparisons or boolean operators to produce a condition.

## Option and Result

`Option[T]` represents a value that may be present. `Result[T, E]` represents a
successful value or a typed error. Handle both with `case` patterns rather
than assuming a value exists.

```actus compiles
enum ParseError {
    Invalid,
}

verb exit_code(abs result: Result[u32, ParseError]) -> Int {
    return case result {
        Result.Ok(value) => value as Int,
        Result.Err(_) => 1,
    };
}
```

A `Result[Void, E]` that succeeds has nothing to hand over, so it is written and
matched without a payload: `Result[Void, String].Ok()` and `Result.Ok() =>`.

The `?` operator can propagate a compatible `Result` error from a verb whose
return type permits that error. The action takes the payload, so a binding or
a field that `?` is written after is handed over: in `erg page = r?;` the
binding `r` is moved, as it is by `case dat r`.

## User-defined types

Structs group named fields, packs describe explicit storage layouts, enums list
variants, and generic types describe reusable bounded shapes. Follow the links
in the language index for their complete syntax.
