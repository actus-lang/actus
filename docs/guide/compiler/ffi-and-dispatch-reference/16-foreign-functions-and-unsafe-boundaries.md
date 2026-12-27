# Foreign functions and unsafe boundaries: complete rules

This page holds the full detail of its subject. The shorter handbook pages explain the subject first in everyday words.

## 16. Foreign functions and unsafe boundaries

Foreign declarations require an explicit boundary:

```actus compiles
unsafe extern "C" verb device_read(ins buffer: Buffer) -> Int;
```

`unsafe` tells the compiler and reviewer that safety depends on an external
contract. `extern "C"` selects the C ABI. The boundary is layout-checked: the
table below lists how each type crosses it, and a type without a defined layout
is rejected. The roles of the parameters are checked before the call as for
any other verb.

Rules for an external bridge:

1. Document the exact ABI, status values, ownership role, and side effects.
2. Keep the raw bridge private behind a typed Actus facade whenever possible.
3. Translate raw statuses into `Result[T, E]` before exposing the API.
4. Never encode errors through undocumented arithmetic such as `status - 1`.
5. Validate pointer/resource handles and layout assumptions at the boundary.
6. Add accepted and rejected native execution tests.

The standard library uses this pattern: private `unsafe extern "C"` bridges,
public typed wrappers, and facade-controlled exports.

A parameter `ins text: String`, `ins at: VolatileWriteAddress[T]`, `ins data: Buffer` or
`ins window: Region[T]` reaches the C function as one pointer, the one that the participant
is. The function may change what the pointer names. It cannot give the participant another
pointer, which an Actus verb can.

### Returned values: the caller's result slot

The value a foreign verb returns is a participant handed to the caller, and the
caller is its owner from the start (ADR-0147). How it crosses the
C boundary depends on its type:

| Return type | C signature |
| --- | --- |
| scalar (`Int`, `u8` to `u64`, `Bool`, floats) | returned directly |
| handle (`Buffer`, `Region[T]`, `String`, `Boxed[T]`) | one pointer, returned directly |
| `-> abs Buffer` view | the view's handle, returned directly |
| `-> abs T` view of a struct, an enum with a payload, a pack or an array | one pointer, the address of the `T` it observes |
| enum without payloads, or a view of one | its `u32` tag, returned directly |
| `Option[abs T]`, `Option[ins T]`, unless `T` is `Buffer` or an enum without payloads | one pointer, null for `None` |
| declared enum with a payload, `Option[T]` with any other payload, `Result[T, E]`, array, pack, struct | written into the caller's slot; returns `void` |

For the last row the caller lends a slot of the value's layout and passes its
address as a hidden first argument. The C function writes the value there and
returns nothing, so no block is allocated between the two sides and the C side
never releases anything. The layout of an enum, `Option[T]` and `Result[T, E]`
is fixed: a `u32` tag at offset 0, and the payload of every variant at one
offset, the largest alignment that any payload needs and never
below 4. The slot is as large as that offset plus the largest payload, rounded
up to the alignment. The C function writes the tag and the payload of the
variant it returns and no byte outside the slot.

| Type | Tag 0 | Tag 1 |
| --- | --- | --- |
| `Option[T]` | `None` | `Some` |
| `Result[T, E]` | `Ok` | `Err` |
| declared enum | its first variant | its second variant, and so on |

`None` is 0 on purpose: a value whose bytes are all zero holds no
participant, so it is `None`, as a null view is.

```actus compiles
enum Fault { Odd, Negative, }
unsafe extern "C" verb checked_half(erg value: Int) -> Result[Int, Fault];
```

```c
#include <stdint.h>

/* Result[Int, Fault]: tag at 0, payload at 4, an 8-byte slot. */
void checked_half(void *result, int32_t value) {
    uint32_t *words = result;
    if (value < 0) { words[0] = 1; words[1] = 1; }      /* Err(Fault.Negative) */
    else if (value % 2) { words[0] = 1; words[1] = 0; } /* Err(Fault.Odd) */
    else { words[0] = 0; words[1] = (uint32_t)(value / 2); } /* Ok(value / 2) */
}
```

### Views in fields, payloads and elements

A field, a payload or an array element that holds a view of a `Buffer` holds the view's
header: three words, the address of the first byte, the length and the
capacity. A view of an enum without payloads is the tag. Any other view is one word, the
address of what it observes, so an `Array[abs Page, 2]` is two addresses in C,
`const struct page *pages[2]`, and an `Array[abs Buffer, 2]` is two headers. A C
declaration of a struct or an enum writes the header in the place of the view,
so a struct of an `abs` field `bytes: Buffer` and an `Int` has 32 bytes on a
64-bit target, and `Option[abs Buffer]` has its tag at 0 and its header at 8.

```actus compiles
struct Seen { abs bytes: Buffer, n: Int, }
unsafe extern "C" verb find_bytes(abs bytes: Buffer, erg wanted: Int) -> Option[abs Buffer];
unsafe extern "C" verb count_seen(abs seen: Seen) -> Int;
```

```c
#include <stddef.h>
#include <stdint.h>

struct view { const uint8_t *data; size_t length; size_t capacity; };
struct option_view { uint32_t tag; struct view view; };
struct seen { struct view bytes; int32_t n; };

/* An `abs Buffer` parameter is the address of a header. */
void find_bytes(struct option_view *result, const struct view *bytes, int32_t wanted) {
    result->tag = wanted ? 1 : 0;
    if (wanted) result->view = *bytes;
}

int32_t count_seen(const struct seen *seen) {
    return (int32_t)seen->bytes.length + seen->n;
}
```

The C function that keeps a header does not own the bytes: they end with their
owner. A view that a C function gives is taken for one of any byte of what its
`abs` participants are, so it is not kept in a place that holds
those participants when an assignment ends them.

The runtime bridges of `std::region` and `std::volatile` follow the same
contract, on hosted and freestanding targets: a checked region or volatile read
allocates nothing, and a freestanding target provides no result storage.
