# `Buffer`, `Array`, `pack`, and `Arena`: complete rules

This page holds the full detail of its subject. The shorter handbook pages explain the subject first in everyday words.

## 15. `Buffer`, `Array`, `pack`, and `Arena`

### 15.1 `Buffer`

`Buffer` is the primary owned byte container. It has a live length and a
capacity and is used for protocol frames, file data, streams, and raw I/O.

```actus compiles
verb main() -> Int {
    erg buffer: Buffer = Buffer[128];
    append(handle: ins buffer, byte: 0x42u8);
    erg length = buffer_length(buffer: abs buffer);
    return length;
}
```

Buffer indexing is checked against the live range. A zero-length buffer is
valid, but reading or writing an index outside the live range is invalid. Use
the standard-library buffer operations or documented runtime intrinsics for
reserve, append, clear, length, and range operations. Do not assume a null
terminator; binary output uses the live length.

`abs Buffer` reads without consuming or allocating. `ins Buffer` mutates the
caller-owned storage in place. `dat Buffer` transfers cleanup responsibility.

### 15.2 `Array[T, N]`

`Array[T, N]` is contiguous, fixed-capacity storage:

```actus compiles
verb main() -> Int {
    erg values: Array[u32, 4] = Array[u32, 4]();
    values[0] = 10u32;
    values[1] += 1u32;
    return (values[0] + values[1]) as Int;
}
```

Indexing accepts `Int`, `Usize`, and unsigned integer indices where the
semantic contract permits. Capacity and runtime bounds are checked before
native load/store. Array slots can participate in exclusive `ins` loans without
copying the entire array.

### 15.3 `pack`

`pack` expresses an explicit storage layout for registers, headers, flags, and
protocol fields. Follow the accepted repository form when adding new code:

```actus compiles
pack Register {
    erg storage: u8;
    layout little;
    fields {
        erg value: u8 at 0;
    }
}
```

Pack fields are read and written through field access. The compiler performs
shift/mask lowering, validates field widths and offsets, and preserves the
declared endianness/layout contract. Do not manually duplicate bit shifts when
a pack declaration expresses the actual representation.

### 15.4 Declarative serialization contracts

Fixed-width binary formats may be declared with `serialize` when the byte
layout is part of the type contract:

```actus compiles
pack FramePack {
    erg storage: Array[u8, 22];
    layout little;
    fields {
        erg version: u16 at 0;
        erg payload: Array[u8, 16] at 16;
        erg checksum: u32 at 144;
    }
}

serialize Frame from FramePack {
    layout little;
    version u16 at 0;
    payload bytes at 2 length 16;
    checksum crc32 over 0 .. 18 at 18;
}
```

The first accepted profile requires exactly one `version u16`, one fixed-size
payload, and one `crc32` section. Offsets, lengths, checksum ranges, and the
source pack's byte capacity are validated at compile time. Sections may not
overlap, and the checksum field may not overlap its input range. The
declaration does not allocate memory, open files, or perform I/O. Generated
read, write, validation, and migration operations must use caller-owned
buffers and explicit ownership roles. The `crc32` intrinsic computes an IEEE
CRC32 over a validated buffer range, whose bounds are numbers of any integer
type, such as the `Int` of `buffer_length`. It gives an `i64`, which is the checksum, a
number from 0 to 4294967295, or `-1` for a range that the
buffer does not have (a bound above the limit of `i64` stops the program), while
`crc32_matches` compares the checksum of such a range with an expected number of
any integer type and gives `1` or `0`. A range that the buffer does not have and an
expected number below zero match nothing, so `expected: -1` is always `0`. A literal
without a suffix is an `Int`, so a checksum above its limit is written with one,
`expected: 3421780262u32`. The
`validate_fixed_frame` intrinsic exposes the fixed-frame runtime validator, which
checks version, payload bounds, endianness, and stored CRC without allocation. It
takes numbers of the same types and gives `0` for one that no frame has. These operations
do not allocate. Generated serialization operations use the compiler-provided
`SerializationError` enum. The compiler currently generates
`<contract>_validate`, which accepts a caller-owned `Buffer` and a read-only
expected version, and `<contract>_encode`, which accepts an `abs` source pack
and an `ins` output `Buffer`, copies the fixed storage bytes, and returns a
typed `Result[u32, SerializationError]`. It also generates
`<contract>_decode`, which accepts an `abs expected_version: u16`, checks the
input length through the compiler-provided `buffer_length` primitive, validates
the encoded version and checksum, and returns an owned pack or a typed
`InvalidLayout`, `InvalidVersion`, or `InvalidChecksum` error. Both operations
derive their fixed storage bounds from the declaration. The compiler also
generates `<contract>_migrate`, which validates `from_version`, copies the fixed
frame into an empty caller-owned output, writes `to_version`, recomputes the
declared checksum, and returns a typed byte count. Dynamic payloads, implicit
allocation, and automatic filesystem commits remain outside this profile until
their contracts are implemented and tested.

Call the generated migration in its explicit form,
`<contract>_migrate(abs input: Buffer, abs from_version: u16,
abs to_version: u16, ins output: Buffer)`. It validates the source version,
rewrites the target version, recomputes the declared checksum, and writes into
the caller-owned output. The output must be empty before migration. Migration
does not perform filesystem I/O; atomic file replacement belongs to the
filesystem persistence layer.

### 15.5 `Arena[N]`

The native backend contains bounded arena support used by current aggregate
and systems examples:

```actus compiles
verb main() -> Int {
    erg arena: Arena[64] = Arena[64]();
    erg slot = place(arena: ins arena, value: Array[Int, 2]());
    slot[0] = 42;
    return slot[0];
}
```

Arena capacity and cleanup are explicit. Treat this as a bounded storage
primitive, not a garbage collector or an unbounded heap. Verify the exact
constructor and method contract against current examples before using it in a
new public API.
