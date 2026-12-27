# Roles and performance implementations: complete rules

This page holds the full detail of its subject. The shorter handbook pages explain the subject first in everyday words.

## 18. Roles and performance implementations

A role is a compile-time callable contract. Every method has an explicit
receiver parameter and the receiver role is part of the contract:

```actus compiles
import { std::io { IoError } };

role Reader {
    verb read(ins self: Self, ins buffer: Buffer) -> Result[Int, IoError];
}
```

A concrete type implements the contract with `perform`:

```actus compiles
import { std::io { IoError } };

role Reader {
    verb read(ins self: Self, ins buffer: Buffer) -> Result[Int, IoError];
}

struct Cursor {
    position: Int,
}

perform Reader for Cursor {
    verb read(ins self: Cursor, ins buffer: Buffer) -> Result[Int, IoError] {
        return Result[Int, IoError].Ok(0);
    }
}
```

The implementation must provide every role method and preserve names, receiver
roles, parameter roles, parameter types, return types, and failure types.
What a type argument holds is part of the type: a method that gives
`Option[abs Page]` does not perform a role that declares `Option[Page]`, whose
callers release the page that they receive.
Missing methods, unknown roles, duplicate methods, and mismatched receivers are
semantic errors.

A performance belongs to the role and the type. Whichever module writes it, with
`open` or without, every module that knows the role and the type can call the
method, give the type to a generic verb that asks for the role and give a value
of it for a `dynamic` participant.

Static performance dispatch is the normal path. The compiler resolves a
concrete implementation and records the reachable performance for native
lowering. Dynamic dispatch is an explicit runtime contract, written with a
`dynamic` role value, and must not be introduced just to avoid a generic type
error.

A `dat` receiver consumes the caller's owner. An `ins` receiver creates an
exclusive call-scoped loan. An `abs` receiver reads without ownership. A
`Drop` performance uses `ins self` so cleanup cannot run while the value is
frozen or already loaned.
