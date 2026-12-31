# Boxes: ownership, failure and limits

## Moving an owner field out

An owner field of the contents moves out by the rules of a
[partly moved struct](../../language/structs.md). Until the field is given a
value again, the box cannot be observed, lent or handed over as a whole; its
other fields stay usable. The end of the box releases the remaining fields and
the block. When the contents perform `Drop`, the field is given a value again
before the box ends (`E1175`).

```actus compiles
"""Takes the title out of a boxed page."""
import { open std::boxed, };

struct Page { bytes: Array[u8, 70000], count: Int, erg title: Buffer, }

"""Takes the title of a page and gives it another."""
verb retitle(ins title: Buffer) {
    append(handle: ins title, byte: 65);
}

"""Reads a page after its title came back."""
meta effect("allocation")
verb swap() -> Result[Int, BoxedError] {
    erg page = box(value: dat Page { bytes: Array[u8, 70000](), count: 1, title: Buffer[0], })?;
    erg title = page.title;
    retitle(title: ins title);
    page.count += buffer_length(buffer: abs title);
    page.title = title;
    return Ok(page.count);
}

"""Entry point."""
meta effect("allocation")
verb main() -> Int {
    erg count = swap();
    return case dat count { Result.Ok(n) => n, Result.Err(_) => -1, };
}
```

## When there is no block

`box` returns `Err(BoxedError.AllocationFailure)`; it never traps. The parts
of the value are evaluated before the block is asked for, so the owners handed
over for them exist by then. Each is released once on that path, the last
declared field first. The value itself was never built, so its own drop
contract does not run, and neither does that of a literal written inside it.
An owner that must end by its contract on this path is bound first and handed
over: `file: file` instead of `file: File { .. }`.

A test selects this path with
[`meta fault("allocation_failure")`](../../meta-attributes/fault.md).

## Replacing a box

An assignment releases the box it replaces. An `ins` parameter of the type
`Boxed[T]` takes the place that holds the box, so a callee can replace it:

```actus compiles
"""Replaces a box that is lent."""
import { open std::boxed, };

struct Page { bytes: Array[u8, 70000], count: Int, }

"""Puts another page in place of the one that is there."""
verb turn(ins page: Boxed[Page], dat next: Boxed[Page]) {
    page = next;
    page.count += 1;
}

"""Entry point."""
verb main() -> Int {
    return 0;
}
```

## Boxes in fields, options and arrays

A field, an `Option` and an enum payload hold a box like any owner. An array
constructor zeroes its elements, and a zeroed box would be an owner without a
block, so `Array[Boxed[Page], 4]()` is
[`E1166`](../../../language/diagnostics/E1166.md). Let each element hold an
`Option` of the box; every element starts as `None`:

```actus compiles
"""Keeps pages in an array."""
import { open std::boxed, };

struct Page { bytes: Array[u8, 70000], count: Int, }

"""Puts one page in an array of four places."""
meta effect("allocation")
verb shelve() -> Result[Int, BoxedError] {
    erg pages = Array[Option[Boxed[Page]], 4]();
    erg page = box(value: dat Page { bytes: Array[u8, 70000](), count: 5, })?;
    pages[2] = Option[Boxed[Page]].Some(page);
    return Ok(case abs pages[2] { Option.Some(held) => held.count, Option.None => 0, });
}

"""Entry point."""
meta effect("allocation")
verb main() -> Int {
    erg count = shelve();
    return case dat count { Result.Ok(n) => n, Result.Err(_) => -1, };
}
```

## What a box does not do

- A box is not copied: `copy(value: abs page)` is `E1021`. Copy the scalar
  fields you need, or build another box.
- Its contents are not handed over by value: a `dat page: Page` parameter does
  not take them (`E1025`). Give such a verb the box, or lend it the contents.
- A box has no drop contract of its own (`E1169`): its release ends the
  contents, with their contracts, and frees the block.
- A type does not hold itself through a box: `struct Node { erg next:
  Option[Boxed[Node]], }` is `E1044`.

## Freestanding targets

The block comes from the target support, through the symbols
`actus_boxed_allocate` and `actus_boxed_drop`. The target support that comes
with Actus has no allocator, so `box` returns `Err` there. A target with an
allocator provides both symbols itself; the block it hands out is zeroed and
aligned as asked. A program that never calls `box` and never ends a box needs
neither symbol.
