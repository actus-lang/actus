# Ownership roles

Roles appear in declarations and at call sites. At a call, a participant
writes its role and a value does not (ADR-0151): a binding of a buffer, a
struct or any other type with an owner writes the role the parameter declares. A
scalar and a `String` are values and need none for `abs`, `erg` or `dat`.

```actus compiles
verb inspect(abs value: u32) -> Bool {
    return value == 0u32;
}

verb update(erg value: u32) -> u32 {
    value += 1u32;
    return value;
}
```

The callee's role describes what it may do. The caller's argument role states
how the value crosses that call boundary.

```actus compiles
verb inspect(abs value: u32) -> Bool {
    return value == 0u32;
}

verb update(erg value: u32) -> u32 {
    value += 1u32;
    return value;
}

verb main() -> Int {
    erg count: u32 = 0u32;
    count = update(value: erg count);
    return if inspect(value: abs count) { 1 } else { 0 };
}
```

A scalar is a value, and so is a `String` (ADR-0156), so `inspect(value: count)` and `update(value: count)`
mean the same as the calls above: each reads the number and leaves `count` as
it was. The roles written above are accepted and only read it too. `ins` is
different: it lends the caller's binding for an update in place, so it is
written for a scalar as well, except that an `ins` binding passed on to an
`ins` parameter of a verb of the same module is inferred. Written or inferred, the
binding comes back changed. A role method always takes the word `ins`. A participant always writes its role, also a view
passed on and a value of a type parameter.

Roles do not mean mutability alone. `erg` owns and may mutate; `ins` lends
exclusive mutation temporarily; `abs` views without ownership; `dat` transfers
ownership and ends the caller's use of that resource.
