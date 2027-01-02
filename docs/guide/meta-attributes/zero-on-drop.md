# `meta zero_on_drop`

`meta zero_on_drop` marks a concrete `repr(C)` struct whose owned storage must
be overwritten with zero bytes when its owner ends.

```actus compiles
meta repr(C)
meta zero_on_drop
struct SessionKey {
    key_a: u64,
    key_b: u64,
    key_c: u64,
    key_d: u64,
}
```

The declaration is deliberately explicit. The attribute does not make every
copy or view volatile, does not grant access to hardware, and does not
change the ownership role of a binding. An `abs` view observes the value and
does not clear it; the owner is responsible for the eventual cleanup.

The first contract accepts only concrete `repr(C)` structs. Generic structs,
`abs`/`ins` fields, and runtime-resource fields such as `Buffer`, `Region`, and
`String` are rejected until their nested cleanup order has its own contract.
This prevents a secret-clearing promise from being attached to storage whose
layout or ownership is not fully known.

The compiler-generated zeroing operation applies to normal scope cleanup,
explicit `drop`, early return, loop exits, and other ownership cleanup paths.
It runs after any supported nested cleanup and before the owned storage is
released or becomes unreachable. The operation uses the native runtime's
volatile byte-store bridge so an optimizer cannot remove it as a dead ordinary
store.

A value that is handed over leaves no copy behind: when it is at its new place, the
bytes where it lay are overwritten in the same way. This holds for a `zero_on_drop` value
inside another struct, an enum, an array or a box too.

Moving a field out of a `zero_on_drop` owner (`dat owner.field`) is rejected
with `E1145`, because the owner is zeroed as a whole.

`zero_on_drop` is not a substitute for key rotation, process isolation, or
hardware-backed key storage. It clears the storage that Actus owns and
does not promise that copies made outside the contract or prior allocator
backing storage have been erased.
