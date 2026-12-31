# Arrays and buffers

## Bounded arrays

`Array[T, N]` is fixed-capacity inline storage. `N` is a compile-time extent;
it is not runtime capacity and does not allocate an unbounded collection.

```actus compiles
verb main() -> Int {
    erg values: Array[u32, 4] = Array[u32, 4]();
    values[0] = 10u32;
    values[1] = values[0] + 1u32;
    return values[1] as Int;
}
```

The elements of a new array are zeroed: a scalar is 0, a struct or an array is
zeroed part by part, an enum is its first variant, and an `Option` is `None`
at any depth. So `Array[Option[Buffer], 8]()` is eight free places, and an
assignment puts a buffer in one. A view has no zeroed form, so elements that
hold one are written as `Option` too (`E1166`).

Constant indexes outside the array are rejected during semantic analysis.
Computed indexes retain runtime bounds checks. The array's ownership role is
preserved through indexed access and instrumental loans.

Arrays can contain supported scalar, struct, pack, and other fixed-size element
types. The element must have a known native layout.

An array that is too large for the frame of a verb is built in a block:
`box(value: dat Array[u8, 100000]())` gives the `Boxed[Array[u8, 100000]]`
that owns it, and `owner[i]` reads and writes its elements. See
[`std::boxed`](../library/boxed/README.md).

## Buffers

`Buffer` is caller-owned byte storage with a bounded current length and
capacity. A new `Buffer[n]` holds `n` bytes, all zero, so its length is `n`. The
length is an `Int`; a number of another integer type is converted, `Buffer[n as Int]`.
`append` adds a byte after them. `Buffer[0]` is empty: start with it when the
content is appended. Use `abs Buffer` for inspection and `ins Buffer` for
exclusive in-place mutation.

```actus compiles
verb append_marker(ins output: Buffer) -> Int {
    append(handle: ins output, byte: 0x2Au8);
    return buffer_length(buffer: abs output);
}
```

The exact public operation names and errors come from the standard-library
facade being used. Do not assume a buffer operation allocates or grows storage
unless its API says so.

## Indexed access

Indexed arrays, buffer bytes, and array-backed pack fields use checked access.
An `abs` owner cannot be mutated through an index. An `ins` indexed loan is
scoped to the call and restores the original owner afterward.
