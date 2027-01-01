# `std::volatile`

`std::volatile` reads and writes the registers of a device. Each call makes
exactly one access to the memory of the device: the compiler never removes it,
repeats it or joins it with another one.

A program cannot make the address of a register block from a number. A
provider, written in C or in the runtime of the target, hands over a descriptor
of the block, and the program names a register by its type and by the offset in
it.

```actus compiles
import { open std::volatile };

meta repr(C)
meta volatile
struct UartRegisters {
    control: u32,
    status: u32,
    data: u32,
}

unsafe extern "C" verb uart_status_block() -> VolatileAddress[UartRegisters];
unsafe extern "C" verb uart_data_block() -> VolatileWriteAddress[UartRegisters];

"""Sends one byte when the device is ready; the result says whether it was sent."""
meta effect("volatile")
meta capability("volatile.write")
verb send(erg byte: u8) -> Result[Bool, VolatileError] {
    erg readable = uart_status_block();
    erg status = volatile_read_u32[UartRegisters, 4](address: abs readable)?;
    if (status & 1u32) == 0u32 {
        return Ok(false);
    }
    erg writable = uart_data_block();
    volatile_write_u32[UartRegisters, 8](address: ins writable, value: byte as u32)?;
    return Ok(true);
}
```

## Who takes part

| Descriptor | Role in the call | What it allows |
| --- | --- | --- |
| `VolatileAddress[T]` | `abs` | Reading. Several participants may observe it. |
| `VolatileWriteAddress[T]` | `ins` | Writing. It is lent to one call at a time. |

The provider owns the memory of the device. The descriptor stays with the
caller after each call. `T` is a struct with `meta repr(C)` and [`meta volatile`](../../meta-attributes/volatile.md).

A descriptor has one owner. It moves when a binding, a field or a call with `erg`
or `dat` takes it, and a view, a loan or an array never gives it away. So no two
owners can write to one register block through the same descriptor.

## Public API

```actus fragment
open verb volatile_read_u8[T, OFFSET: Usize](
    abs address: VolatileAddress[T]
) -> Result[u8, VolatileError];
open verb volatile_read_u16[T, OFFSET: Usize](
    abs address: VolatileAddress[T]
) -> Result[u16, VolatileError];
open verb volatile_read_u32[T, OFFSET: Usize](
    abs address: VolatileAddress[T]
) -> Result[u32, VolatileError];
open verb volatile_read_u64[T, OFFSET: Usize](
    abs address: VolatileAddress[T]
) -> Result[u64, VolatileError];
open verb volatile_write_u8[T, OFFSET: Usize](
    ins address: VolatileWriteAddress[T],
    erg value: u8
) -> Result[Void, VolatileError];
open verb volatile_write_u16[T, OFFSET: Usize](
    ins address: VolatileWriteAddress[T],
    erg value: u16
) -> Result[Void, VolatileError];
open verb volatile_write_u32[T, OFFSET: Usize](
    ins address: VolatileWriteAddress[T],
    erg value: u32
) -> Result[Void, VolatileError];
open verb volatile_write_u64[T, OFFSET: Usize](
    ins address: VolatileWriteAddress[T],
    erg value: u64
) -> Result[Void, VolatileError];
```

`OFFSET` counts bytes from the start of `T` and is known at compile time. The
first field of `T` is at offset 0. A caller declares the effect `volatile`, and the capability `volatile.write` for a
write. A verb with `meta deterministic` or `meta realtime` cannot call these
verbs.

## Errors

The call checks the descriptor, the offset and the alignment first. After an
`Err` the device was not touched.

| `VolatileError` | Cause |
| --- | --- |
| `InvalidDescriptor` | The provider gave no valid descriptor. |
| `NullAddress` | The descriptor has no address. |
| `OffsetOverflow` | The end of the access cannot be written as an address. |
| `OutOfBounds` | The access reaches behind the block. |
| `Misaligned` | The address does not fit the width of the access. |
| `TypeMismatch` | The size or the alignment of the block is not that of `T`. |
| `UnsupportedWidth` | The target cannot read this width in one access. |
| `AllocationFailure` | Kept for older programs; no call returns it. |

## Source and decision

- [`meta volatile`](../../meta-attributes/volatile.md), the attribute of the
  register block
- [Volatile ranges of a region](../region/api.md)
- [Implementation](../../../../library/std/src/volatile/)
- [ADR-0101](../../../decisions/ADR-0101-volatile-memory-contract.md)
