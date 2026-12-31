# Ownership roles: complete rules

This page holds the full detail of its subject. The shorter handbook pages explain the subject first in everyday words.

## 7. Ownership roles

### 7.1 `erg`: active owner

`erg` declares the binding that owns a resource or value and may mutate it.

```actus compiles
verb main() -> Int {
    erg packet: Buffer = Buffer[128];
    append(handle: ins packet, byte: 0x42u8);
    return buffer_length(buffer: abs packet);
}
```

An `erg` binding may be read, mutated, observed, lent, passed by explicit role,
moved into another owner, or dropped. It is the normal local role for mutable
state.

Passing a resource to an `erg` parameter moves it into the callee, which
cleans it up; the caller binding becomes `Moved`. A value stored in an enum
payload or assigned to a field or element moves in the same way. A struct or an
enum moves whether or not it holds a resource (ADR-0124); only a type declared
`meta copy` can be duplicated, and only by a written `copy(value: abs x)`.

### 7.2 `abs`: read-only view

`abs` creates or accepts a non-owning read-only view:

```actus compiles
verb packet_size(abs packet: Buffer) -> Int {
    return buffer_length(buffer: abs packet);
}
```

The view does not consume the source, cannot mutate it, and cannot outlive its
origin. An owner that a view observes is frozen until the view ends. An `abs`
struct field or `abs` enum payload built from a local freezes that local in
the same way, until the end of the block that builds the holder.

`ref` makes a view explicitly:

```actus compiles
verb main() -> Int {
    erg packet: Buffer = Buffer[128];
    abs view = ref packet;
    return buffer_length(buffer: abs view);
}
```

### 7.3 `dat`: terminal transfer

`dat` transfers ownership into the callee:

```actus compiles
verb consume(dat packet: Buffer) -> Int {
    erg size = buffer_length(buffer: abs packet);
    drop(packet);
    return size;
}

verb main() -> Int {
    erg packet = Buffer[16];
    return consume(packet: dat packet);
}
```

After the transfer the caller binding is `Moved` and cannot be read, mutated,
lent, or dropped again. The receiving scope becomes responsible for
cleanup.

### 7.4 `ins`: exclusive call-scope loan

`ins` temporarily gives a callee exclusive mutation access while the caller
retains ownership after the call:

```actus compiles
verb append_marker(ins packet: Buffer) -> Int {
    append(handle: ins packet, byte: 0x7fu8);
    return buffer_length(buffer: abs packet);
}

verb main() -> Int {
    erg packet = Buffer[16];
    append_marker(packet: ins packet);
    append(handle: ins packet, byte: 0x01u8);
    return buffer_length(buffer: abs packet);
}
```

During the call the source owner is suspended. It cannot be read, moved,
observed, or lent a second time. After the call it returns to an
active mutable state. `ins` is a parameter/call role, not persistent struct
storage. An `ins` field is rejected because a call-scoped loan cannot be
stored as aggregate state.

### 7.5 Ownership state transitions

An agent must reason about these states:

```text
Active erg -> Frozen while an abs view exists -> Active after the view ends
Active erg -> Suspended during ins call       -> Active after call returns
Active erg -> Moved after dat transfer
Active erg -> Dropped after drop or scope cleanup
```

Illegal transitions include mutation of a frozen owner, use of a suspended
owner, use after move, use after drop, aliased `ins`, double cleanup, and a
view that outlives its origin.

### 7.6 Cleanup

Owned values are cleaned in deterministic reverse declaration order. Cleanup
also occurs before `return`, `break`, `continue`, and `?` transfer control out
of the affected scope. Moved fields and explicitly dropped fields are removed
from the cleanup plan exactly once.

Do not insert manual cleanup to work around the compiler. First model the
ownership role correctly. Use `drop` only when an early, intentional release
is part of the operation.
