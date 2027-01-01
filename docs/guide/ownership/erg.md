# `erg`: active owner

`erg` declares the active owner of a value or resource.

```actus compiles
verb main() -> Int {
    erg counter: u32 = 0u32;
    counter += 1u32;
    return counter as Int;
}
```

An `erg` binding may be changed when its type and current ownership state allow
that operation. It remains responsible for deterministic cleanup at the end of
its scope unless it is moved, returned, or otherwise transferred according to
its contract.

An `erg` parameter is a new owner inside the callee. Passing a buffer, an
arena, or another resource-holding value to it moves the argument, as for
`dat`; the caller cannot use it afterwards. A struct, an enum or a pack moves in
the same way even when it holds only plain data (ADR-0124); to keep the source,
pass `copy(value: abs x)` of a `meta copy` type. A scalar and a
`String` have no ownership state (ADR-0126, ADR-0156): they are read and stay usable, and
`copy(value: abs x)` of one is accepted as the argument too. Inside a generic verb a value of a type
parameter moves like a resource.

An expression that produces a fresh owned value is accepted as the argument
without a binding (ADR-0129): a struct or pack literal, an enum constructor, an
array constructor, a buffer literal such as `Buffer[4]`, a call of a verb or a role method whose declared result is owned
(not `abs`), `copy(value: abs x)`. Nobody else holds the value, so the callee owns it and releases it at its
own exits; the caller releases nothing. Such a value needs no role word, also when a later
argument can leave with `return`, `break`, `continue` or a `?` in an arm; the call then does not
happen, and the value is released on the way out. A view (`ref x`, an `abs` binding, a call
that returns `abs`) is not an owned value and is rejected.

```actus compiles
struct Point {
    x: Int,
}

verb make() -> Point {
    return Point { x: 2, };
}

verb read(erg point: Point) -> Int {
    return point.x;
}

verb main() -> Int {
    return read(point: erg Point { x: 1, }) + read(point: erg make());
}
```

An owner can create a read-only `abs` view for a nested call. It cannot be
mutated while a conflicting view or loan remains active.

Use `erg` for local state, parser state, output storage, and other values whose
end and mutation belong to the current scope.
