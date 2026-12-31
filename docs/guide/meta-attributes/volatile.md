# `meta volatile`

`meta volatile` is a closed type/layout attribute for an explicit
hardware-observable memory-access contract. It is accepted only on a
non-generic `repr(C)` struct whose fields satisfy the checked native-layout
rules:

```actus compiles
meta repr(C)
meta volatile
open struct UartRegisters {
    status: u32,
    data: u32,
}
```

The attribute does not make ordinary reads, writes, copies, comparisons, or
serialization volatile. Access must go through an explicit volatile primitive
using a trusted opaque `VolatileAddress[T]`. Raw integer addresses and pointer
arithmetic are not part of the language contract.

This distinction is intentional. A metadata marker by itself cannot force a
backend to emit volatile loads and stores. If the compiler accepted the marker
without a dedicated access primitive, code could look hardware-safe while the
generated object still used ordinary memory operations.

## Contract

The access requires:

- a concrete, fully checked `meta repr(C)` value layout;
- an explicit unsafe native-memory operation at the access site;
- declared access width and alignment;
- target-specific availability and ordering rules;
- ownership and address-provenance checks;
- backend validation that rejects unsupported volatile lowering before object
  emission.

The initial ordering mode is `device`. A target or backend that cannot prove
the requested width, alignment, provenance, or ordering must reject the
program before object emission.

`meta volatile` does not create raw pointers, permit unchecked address
arithmetic, make every copy of a value volatile, or change ownership and
cleanup semantics. It also does not make a value serializable or suitable for
the persistence layer.

## The access operations

The bounded Region operations are
`region_volatile_read_range` and `region_volatile_write_range`. They use
checked Region descriptors and caller-owned buffers, perform volatile access
only on the resident source or destination bytes, and carry the compiler's
`volatile` effect. They do not expose raw addresses or unchecked arithmetic.

The typed `VolatileAddress[T]` read surface and separate
`VolatileWriteAddress[T]` write surface are available through `std::volatile`.
A trusted native provider returns the opaque descriptor; the Actus caller can
only observe a read descriptor with `abs`, or lend a writable descriptor with
`ins`, and select a fixed-width operation at an explicit compile-time byte
offset, which is 0 for the first field. The runtime validates the descriptor marker, write permission, target
size, target alignment, offset arithmetic, bounds, and access alignment before
performing one volatile load or store. Supported widths are `u8`, `u16`,
`u32`, and `u64`. Integer-to-address conversion and unchecked pointer
arithmetic remain forbidden.

The provider remains responsible for the descriptor and the addressed object:
where they come from and how long they exist. A descriptor that does not describe live
storage is outside the contract and must be rejected by the native provider;
the Actus runtime still rejects malformed metadata and every checked access
that it can prove invalid before loading.

## Exclusive writes

Writes are a separate contract from the read-only surface. They use
`VolatileWriteAddress[T]`, not `VolatileAddress[T]`, so a read-only native
descriptor cannot be reused as a writable one. A write requires an
exclusive `ins` loan and the closed `volatile.write` capability in addition to
the `volatile` effect. The runtime validates writable provenance, target
layout, bounds, offset arithmetic, and alignment before one fixed-width
`write_volatile` operation.

The write ordering mode is `device`. There is no ordinary store fallback, no check-then-store emulation, no retained pointer, and no
implicit serialization of device state. Targets without a proven writable
volatile primitive are rejected before object emission. The write API does
not retain the descriptor or expose a raw pointer.

[`std::volatile`](../library/volatile/README.md) lists the operations. The
design is recorded in
[ADR-0101](../../decisions/ADR-0101-volatile-memory-contract.md).

