# `std::boxed` API

```actus fragment
import { open std::boxed, };
```

## `Boxed[T]`

The owner of one value of `T` in a block of its own. It is one pointer wide
whatever the size of `T`, and it is a resource: it moves, it is released, and
it is not copied. `T` is one type that is not a view; `Boxed[abs Page]` is
[`E1165`](../../../language/diagnostics/E1165.md).

## `box`

```actus fragment
meta effect("allocation")
meta intrinsic("box")
open verb box[T](dat value: T) -> Result[Boxed[T], BoxedError];
```

Builds `value` in a block and returns its owner. The language performs this
verb ([`meta intrinsic`](../../meta-attributes/intrinsic.md)).

- `value` is a struct literal or an array constructor, written in the call. It
  is written directly into the block, and so are the literals inside it, so no
  frame holds it. A value that a binding or a call already holds is
  [`E1164`](../../../language/diagnostics/E1164.md).
- The owners written inside the literal are handed over with it.
- `T` is the type of `value`.
- The verb has the `allocation` effect: a caller declares
  `meta effect("allocation")` (`E1121`), and a `meta realtime` verb cannot call
  it (`E1125`).

```actus compiles
"""Boxes of an array and of a struct that owns a buffer."""
import { open std::boxed, };

struct Letter { text: Array[u8, 4096], erg stamp: Buffer, }

"""Counts the bytes of two boxed values."""
meta effect("allocation")
verb count() -> Result[Int, BoxedError] {
    erg zeros = box(value: dat Array[u8, 100000]())?;
    zeros[99999] = 1;
    erg stamp = Buffer[3];
    erg letter = box(value: dat Letter { text: Array[u8, 4096](), stamp: stamp, })?;
    letter.text[0] = 2;
    return Ok((zeros[99999] as Int) + (letter.text[0] as Int) + buffer_length(buffer: abs letter.stamp));
}

"""Entry point."""
meta effect("allocation")
verb main() -> Int {
    erg total = count();
    return case dat total { Result.Ok(bytes) => bytes, Result.Err(_) => -1, };
}
```

## `BoxedError`

| variant | meaning |
| --- | --- |
| `AllocationFailure` | The target has no allocator, or it has no block of the size. |
