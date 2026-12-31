# Verbs, roles, and performance contracts

A `verb` is an Actus operation. Its declaration defines the name, parameter
roles, parameter types, return type, failure type, and body behavior. A `role`
is a named callable contract, and a `perform` block implements that contract
for a concrete type.

## Ordinary verbs and call roles

The role is part of every parameter contract:

```actus compiles
verb inspect(abs value: u32) -> Bool {
    return value == 0u32;
}

verb increment(ins value: u32) -> u32 {
    value += 1u32;
    return value;
}

verb consume(dat value: Buffer) {
    drop(value);
}
```

`abs` receives a read-only view, `ins` receives an exclusive temporary loan,
and `dat` transfers ownership to the callee. The caller must provide an
argument whose type and ownership state satisfy that contract. The call writes
the role again:

```actus compiles
struct Meter {
    count: u32,
}

verb inspect(abs value: Meter) -> u32 {
    return value.count;
}

verb increment(ins value: Meter) {
    value.count += 1u32;
}

verb main() -> Int {
    erg meter = Meter { count: 0u32, };
    increment(value: ins meter);
    return inspect(value: abs meter) as Int;
}
```

A participant writes its role at every call; a missing role is `E1016`. A
number or a `Bool` is a value and needs no role, except `ins`, when the verb
changes it (ADR-0151).

A verb returns a value only with `return`. A final expression without `;` gives
a value only inside an expression block, such as the branches of
`erg x = if c { 3 } else { 1 };`. A verb body that ends in a bare expression is
rejected, and the message shows the fix. To return a conditional value, write
`return if v > 10 { 3 } else { 1 };`. See ADR-0118.

A `return` hands a value to the caller, so it always names the value:
`return count;`. A `return;` without a value is not a statement of the
language (`E1028` in a verb that returns a value). A verb that declares no
result, or `Void`, hands nothing over: it has no `return` (`E1172`) and ends at
the end of its body. To run only part of such a body, choose it with `if` and
`else`:

```actus compiles
verb show(erg count: Int) {
    if count >= 0 {
        println(int: count);
    }
}
```

A participant that only one of the paths hands over is released on the other
paths, where their arm ends; write `drop(name);` there to show it, as strict
mode requires (see [Cleanup and scope](../ownership/cleanup-and-scope.md)).

The caller receives what the signature names. A verb that declares `-> Int`
hands an `Int` over, and a value of another integer type is `E1026`: write the
conversion, `return wide as Int;`, which checks the value when the program
runs. The same holds for every numeric result and for the payload that
`return f()?;` hands on. A literal without a suffix takes the type of the
result, and a literal with a suffix has the type that the suffix names.

A verb that can fail and has nothing to hand over declares `Result[Void, E]` and
ends with `return Ok();`, without an argument (see [enums](enums.md)).

See ADR-0152, ADR-0153 and ADR-0154.

## Declaring a role

A role lists the methods a conforming type must provide. Each method has an
explicit receiver parameter; `self` is an ordinary parameter name, not a
special keyword:

```actus compiles
struct File {
    value: Int,
}

role Writer {
    verb write(abs self: Self) -> Int;
}
```

The receiver's role is part of the contract. A role method with `abs self` may
inspect the receiver. An `ins self` receiver may temporarily mutate it. A
`dat self` receiver consumes the receiver and ends the caller's ownership after
the call. The method's other parameter roles and its return type are checked in
the same way as an ordinary verb.

A role may be empty when it is intentionally used as a marker contract. Role
names and method names must be unique within their declaration.

## Implementing a role with `perform`

A `perform` block associates a role with one concrete type:

```actus compiles
struct File {
    value: Int,
}

role Writer {
    verb write(abs self: Self) -> Int;
}

perform Writer for File {
    verb write(abs self: File) -> Int {
        return self.value;
    }
}

verb main() -> Int {
    erg source = File { value: 41, };
    abs view = ref source;
    return write(self: abs view);
}
```

The implementation must match the role method name, receiver type, receiver
role, parameter names/types/roles, return type, and failure contract. Every
required method must be implemented. A missing method, unknown role, duplicate
performance, or receiver mismatch is a semantic error. A block may hold further verbs that
the role does not declare. Their parameters and results name types like those of any other
verb, so an unknown type is `E1023` there too, and their `self`, when they have one, is the
performer (`E1059`). A verb of a role or of a performance has no type parameters: a `[` after
its name is `E0003`. Write a generic action as a verb outside the block.

The call `write(self: abs view)` is resolved from the concrete type and its `Writer`
performance. Static role dispatch is the normal path: the compiler records the
reachable implementation and lowers a direct, deterministic native call.

## Receiver ownership and cleanup

The receiver role determines what happens to the caller's value:

```actus compiles
struct File {
    value: Int,
}

role Consumer {
    verb consume(dat self: Self);
}

perform Consumer for File {
    verb consume(dat self: File) {
        drop(self);
    }
}

verb use_file() {
    erg file = File { value: 1, };
    consume(self: dat file);
    # `file` is moved and cannot be used here.
}
```

An `ins self` performance cannot be called while the same owner is frozen or
already loaned. A `dat self` performance removes the owner from the caller's
remaining cleanup/use state. These are the same ownership rules used by free
verbs; `perform` does not create an exception to them.

For deterministic resource cleanup, the built-in `Drop` performance requires
an exclusive receiver. The language declares the role `Drop`, so a program
performs it without declaring it; a `role Drop` of its own is `E1055`:

```actus compiles
import { open std::io };

struct File {
    value: Int,
}

perform Drop for File {
    verb drop(ins self: File) {
        print(int: self.value);
    }
}
```

The compiler schedules this cleanup at scope exit, return, error propagation,
or another ownership boundary. It rejects cleanup while a view or loan remains
live.

## Generic role bounds

A generic declaration can require a role:

```actus compiles
role Writer {
    verb write(ins self: Self) -> Int;
}

struct Adapter[Source: Writer] {
    erg source: Source,
}

verb forward[Source: Writer](ins adapter: Adapter[Source]) -> Int {
    return write(self: ins adapter.source);
}
```

A concrete `Source` is accepted only when it has a matching `perform Writer`
implementation. Multiple role bounds use `+`. Bounds are checked during
specialization and preserve the receiver and argument roles of each method.
See [generics](generics.md) for type and const-generic rules.

## Dynamic role dispatch

Static dispatch is the default. Dynamic dispatch is an explicit boundary when
the program needs to carry a role value whose concrete type is selected at
runtime:

```actus compiles
role Writer {
    verb write(abs self: Self) -> Int;
}

verb send(abs writer: dynamic Writer) -> Int {
    return write(self: abs writer);
}
```

A dynamic role value requires a matching performance implementation and uses
the compiler's documented dynamic-call ABI. It is not a workaround for a
failed generic bound, a missing `perform`, or a role mismatch. Keep dynamic
boundaries narrow and document their runtime and allocation behavior when they
are part of a public API.

## Visibility and facades

Roles, performances, and their methods are private unless exposed through the
canonical module facade. `open` controls whether a declaration can cross that
facade; it does not change ownership or dispatch:

```actus compiles
import { std::io { IoError } };

open role Reader {
    verb read(ins self: Self, ins buffer: Buffer) -> Result[Int, IoError];
}
```

A public performance must be reachable through the same facade and must satisfy
the public-documentation contract. Do not expose a private child declaration
through a direct path that bypasses its parent facade.

## Common contract errors

| Error | Meaning | Correction |
| --- | --- | --- |
| Missing role method | The performance omits a required method. | Implement every declared method. |
| Role method mismatch | Receiver role, parameter, return, or failure type differs. | Match the role declaration exactly. |
| Unknown role | `perform` names a role that is not declared. | Declare/import the role through the proper facade. |
| Invalid receiver | A role method has no explicit receiver. | Add `self` with the required role and type. |
| Invalid argument role | The call crosses the boundary with the wrong ownership state. | Use the correct view, loan, or transfer. |
| Constraint mismatch | A generic argument has no required performance. | Add the performance or choose another type. |

Do not add a wrapper that copies a value or hides a role mismatch. Correct the
role declaration, `perform` implementation, module facade, or call boundary
where the contract is actually owned.

## Public verb and role documentation

Public verbs, roles, and performance methods should explain their purpose,
inputs, receiver and argument roles, return value, typed failures, ownership
transfer/restoration, cleanup, allocation, I/O, bounds, and invariants. Keep
those details in the declaration's Actus documentation block so the contract
travels with the source.

## Related reference material

- [Ownership roles](../ownership/roles.md) explains `erg`, `abs`, `dat`, and
  `ins` at ordinary call boundaries.
- [Structs](structs.md) explains aggregate receivers and field cleanup.
- [Generics](generics.md) explains role-bounded generic declarations.
- [Roles and performances reference](reference/18-roles-and-performance-implementations.md)
  records the compact compiler contract.
- [Module facades](../modules/canonical-facades.md) explains public exposure.
