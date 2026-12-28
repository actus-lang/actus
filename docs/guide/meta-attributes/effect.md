# `meta effect(...)`

`meta effect(...)` is a compiler contract for making operational
properties of a verb visible at its declaration and call sites. The compiler
parses the closed vocabulary, preserves it in verb signatures, and rejects
callers that omit a callee's declared effect.

The canonical form groups all effects declared by one verb:

```actus compiles
import { open std::fs, open std::io, open std::path };

meta effect("filesystem", "blocking")
open verb load_manifest(abs path: Path) -> Result[Buffer, IoError] {
    return read_to_bytes(path: abs path);
}
```

The one-effect form remains valid for compatibility:

```actus fragment
meta effect("filesystem")
```

The compiler stores each name as a separate effect in the verb signature.
Grouping is syntax only: duplicate detection, effect propagation, and caller
requirements remain unchanged. The formatter emits adjacent effect metadata in
the grouped canonical form.

The supported vocabulary is deliberately closed:

- `blocking`
- `clock`
- `filesystem`
- `network`
- `allocation`
- `entropy`
- `volatile`

The vocabulary and propagation rules are compiler contracts. The compiler must
reject unknown names rather than treating them as documentation-only
annotations.

## Intended contract

Effects belong to verb signatures. If a verb calls another verb with a
registered effect, that effect must remain visible in the caller's checked
contract. Imports, aliases, generic specialization, facades, external ABI
declarations, and dynamic dispatch must not hide it.

An owner that ends runs the drop contract of its type, and that counts as a call in the verb in
which it ends (REQ-EFF-0013): at the end of its scope, by `drop`, by an assignment that replaces it, or
as a value that no binding receives. A verb that ends a `File` therefore declares `filesystem` and
`blocking`, also when it calls nothing. A verb that observes or borrows the file ends nothing.
[`meta deterministic`](deterministic.md), [`meta realtime`](realtime.md) and
[`meta bounded`](bounded.md) count a release in the same way.

Effects do not grant permissions, insert runtime code, change ownership roles,
or imply that an operation is safe in a realtime or bounded context.
[`meta deterministic`](deterministic.md) and [`meta realtime`](realtime.md)
reject calls by their effects.

## Role and dynamic-dispatch contracts

Role methods may declare effects:

```actus compiles
struct File {
    descriptor: Int,
}

role Writer {
    meta effect("filesystem")
    verb write(abs self: Self) -> Int;
}

perform Writer for File {
    meta effect("filesystem")
    verb write(abs self: File) -> Int { return 0; }
}
```

The role method declares every effect that any implementation may have. An
implementation declares the same set or a subset of it: an implementation
with fewer effects, or with none, is accepted, while an implementation that
adds an effect the role does not declare is rejected with `E1122`, because it
would make a dynamic or generic call graph unsound. Dynamic and generic
role-bound calls use the role method's declared effects when checking their
caller, and a direct call to an implementation uses that implementation's
own effects.

External ABI declarations use the same rule as ordinary verbs:

```actus compiles
meta effect("network")
extern "C" verb host_call() -> Int;
```

The caller must explicitly declare `network`; the metadata does not authorize
the native operation or insert a runtime guard.

`volatile` marks an explicit hardware-observable memory access. It is not a
permission to use arbitrary addresses: the operation must still use a checked
native memory contract. The effect propagates to callers and is rejected from
deterministic and realtime contexts.

The contract is compile-time only. It does not authorize an operation, alter
ownership, or by itself make a verb safe for a realtime or bounded context.
