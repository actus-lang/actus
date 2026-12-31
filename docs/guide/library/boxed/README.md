# `std::boxed`

`Boxed[T]` owns one value of the type `T` in a block of its own. Use it for a
value that is too large for the frame of a verb, such as a struct with a
70 000-byte array in it.

```actus compiles
"""A document that is too large for a frame."""
import { open std::boxed, };

struct Page {
    bytes: Array[u8, 70000],
    count: Int,
}

"""Makes an empty page."""
meta effect("allocation")
verb make() -> Result[Boxed[Page], BoxedError] {
    return box(value: dat Page { bytes: Array[u8, 70000](), count: 0, });
}

"""Writes the last byte of a page."""
verb fill(ins page: Page) {
    page.bytes[69999] = 7;
    page.count += 1;
}

"""Reads a page."""
verb look(abs page: Page) -> Int {
    return page.count + (page.bytes[69999] as Int);
}

"""Ends a page."""
verb finish(dat page: Boxed[Page]) -> Int {
    return page.count;
}

"""Makes a page, uses it and ends it."""
meta effect("allocation")
verb use_page() -> Result[Int, BoxedError] {
    erg page = make()?;
    fill(page: ins page);
    page.count += 10;
    erg seen = look(page: abs page);
    return Ok(seen + finish(page: dat page));
}

"""Entry point: the result of using a page, or -1 without a block."""
meta effect("allocation")
verb main() -> Int {
    erg result = use_page();
    return case dat result { Result.Ok(total) => total, Result.Err(_) => -1, };
}
```

`Boxed[T]` is a type of the compiler and needs no import. The verb `box` and
the enum `BoxedError` come from `std::boxed`.

## The box is the owner

The block is a participant of its own, and the box is its owner. The contents
take part in an action through the role of the box:

| you write | the action gets | the box afterwards |
| --- | --- | --- |
| `look(page: abs page)`, for a parameter `abs page: Page` | a view of the contents | active |
| `fill(page: ins page)`, for a parameter `ins page: Page` | the contents, lent for the call | active |
| `finish(page: dat page)`, for a parameter `dat page: Boxed[Page]` | the box, one pointer | moved |
| `page.count`, `page.bytes[i]` | a place in the contents | active |

The same rule holds wherever an action observes the contents or is lent them:

- `weigh(self: abs page)` calls the method that `Page` performs, and
  `abs page` is a `dynamic Weigh` object of it;
- `for erg i in cells` runs over the index space of a boxed array;
- `abs seen: Page = ref page` is a view of the contents, as is the result of
  `verb inside(abs page: Boxed[Page]) -> abs Page` and an `abs` field or payload
  of the type `Page`;
- `number[T](abs store: Store[T])` called with `store: abs boxed_store` infers
  `T` from the contents.

A bare type parameter is the box: in `keep[T](dat value: T)` called with
`value: dat page`, `T` is `Boxed[Page]`. A bound `T: Weigh` accepts it, because
the contents lend themselves to `weigh(abs self)`; a role with a method that
takes `dat self` does not, because the contents are never handed over.

The box is frozen while a view of the contents lives and suspended while they
are lent, as a struct owner is. Its release ends the contents, in the order a
struct releases its fields, and then frees the block.

## Pages

- [Public API](api.md)
- [Ownership, failure and limits](ownership.md)
- [The decision (ADR-0147)](../../../decisions/ADR-0147-by-value-storage-and-enum-abi.md)
- [Implementation](../../../../library/std/src/boxed/)
