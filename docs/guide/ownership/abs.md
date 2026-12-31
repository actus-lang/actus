# `abs`: read-only view

`abs` is a shared, read-only view. It lets a callee inspect an existing value
without taking ownership or scheduling its cleanup.

```actus compiles
verb checksum(abs input: Buffer) -> u16 {
    erg sum: u16 = 0u16;
    for erg index in 0..buffer_length(buffer: abs input) {
        sum = sum +% (input[index] as u16);
    }
    return sum;
}
```

The source owner remains responsible for the value. While the view is active,
operations that would invalidate or mutate the owner are restricted.

Use `abs` for inspection, comparisons, encoding from existing data, and public
APIs that do not need to modify or consume the input.

A fresh owned value, such as a literal, a constructor or the result of a call, may
be observed without a binding (ADR-0129): `area(of: abs make())`. The verb that writes
the call owns the value, and it ends with the call. A call that gives a view, or a
value that holds one, observes no fresh value, because the view would outlive it. What
the other arguments do, such as leaving with `return` or `?`, changes nothing about that.
`buffer_length(buffer: abs Buffer[3])` and `crc32` observe a new buffer in the same way, and
`area(of: abs (if tall { towers() } else { huts() })[1])` observes an element of the array that
the conditional chooses. The value around what a call observes ends whole, after the call.

A view can also be held by a struct, an `Option` or a `Result`. Such a value may
be returned only when every view in it comes from an `abs` parameter of the verb,
as for a direct `-> abs` return (ADR-0021), or was in a value that the verb was
given. A view of a local or of a value the verb owns is rejected with `E1018`, and
so is any view that is stored in an `ins` parameter: the parameter goes back to
the caller, who does not see what it holds.

The view belongs to the place that holds the value: the source stays
frozen until the end of the scope of the binding, field or element that holds
it, and a source declared in a deeper block than that binding is rejected with
`E1018`, because it would be released first. The same holds for a source that is
declared after a holder with a drop contract, which runs when the source has
ended. A holder may hold what any branch, or any turn of a loop, gave it, an `if` or
`case` value the views of all its arms, and a variable bound by a `case` pattern
the views of the value it matched.

What an `Option[abs T]` or a `Result[abs T, E]` holds is a view as well. Take it out
with a pattern or with `?` behind `ref`:

```actus compiles
struct Page {
    number: Int,
}

struct Book {
    first: Page,
    pages: Int,
}

enum BookError {
    Empty,
}

verb find(abs book: Book) -> Result[abs Page, BookError] {
    if book.pages == 0 {
        return Err(BookError.Empty);
    }
    return Ok(abs book.first);
}

verb first_number(abs book: Book) -> Result[Int, BookError] {
    abs page = ref find(book: abs book)?;
    return Ok(page.number);
}
```

A view owns nothing, so a struct, enum, pack, array or buffer read from one of
its fields or elements cannot be taken by value: `return parser.header;`,
`erg x = parser.header;` or passing `parser.header` on would share the value
silently. The compiler rejects these reads with `E1010` (`E1082` through an
`ins` loan) and names the path. For a type declared
[`meta copy`](../meta-attributes/copy.md) write the duplication,
`copy(value: abs parser.header)`; for any other type keep observing it with
`abs` (`abs h = ref parser.header;`, an `abs` argument) or take ownership of the
parser instead. Scalar fields read through a view are unchanged.

An `abs` view cannot be used as an `erg` owner, a `dat` transfer, or an `ins`
loan. If a callee needs one of those meanings, declare that contract explicitly.

## A view of part of a buffer: `raw_slice`

`raw_slice(buffer: abs b, start: s, length: n)` observes the bytes of `b` from
`start` for `length` bytes. The buffer takes part in the role `abs`, and
`start` and `length` are values, each an `Int`: a literal that no `Int` holds is
`E1068` (REQ-TYPE-0091). The result is not a new owner: it is a view of
`b`, exactly like the result of a verb declared `-> abs Buffer` (ADR-0146,
ADR-0021). Hold it in an `abs` binding, which takes it with `ref`:

```actus compiles
verb main() {
    erg packet = Buffer[8];
    {
        abs header = ref raw_slice(buffer: abs packet, start: 0, length: 4);
        println(int: header[0]);
        println(int: buffer_length(buffer: abs header));
    }
    append(handle: ins packet, byte: 1);
    drop(packet);
}
```

- The view is only read. An `erg` binding of it, storing it in an owner (an
  assignment, an `erg` field, an owned payload) and returning it as an owned
  value are rejected with `E1019`, or `E1018` for the return. `drop` of it is
  `E1008`; passing it as `dat` is `E1010` and as `ins` is `E1016`; a write
  through an index of it is `E1051`. Nothing releases a view: the buffer is
  released by its owner.
- While the view is alive the buffer is frozen: it cannot be changed, moved or
  dropped (`E1011`, `E1009`, `E1016` for `append`). It thaws when the scope of
  the last view of it ends, so `packet` above can grow and be dropped after the
  inner block.
- A view of a view (`raw_slice(buffer: abs header, ...)`) keeps the buffer as
  its origin, so the buffer stays frozen for as long as either lives.
- A verb returns such a view of its one `abs` parameter as `-> abs Buffer`;
  the caller holds the result with `abs` and its own buffer is frozen for as
  long as that binding lives. A view of a local or of two possible sources is
  rejected with `E1066`. The result of every verb declared `-> abs` follows
  the rules of this list, like a `raw_slice` result.
- An `if` or `case` value with a branch that yields a view is a view too:
  hold it with `abs`, and every buffer one of its branches views stays frozen
  while it lives. The other branches may name an owner, a field or a payload
  of the same type: the place only observes, and each branch lends its
  participant, `abs p = ref if ready { pages[0] } else { cover };`.
- A field or an element of what an `abs` parameter or binding observes has a view of its own:
  `abs page = ref pages[0];`. `ref pages` of the whole is `E1004`, because `pages` is that view.
- An owner is never initialized from a `ref` view: `erg copy = ref packet;`
  is `E1019`. Take a view with `abs`, or transfer the owner with `dat`.
- An `abs` binding of a fresh buffer (`abs scratch = ref Buffer[4];`, or the
  owned result of a verb or a role method) is the only participant that
  observes it, so the buffer is released once at the end of the binding's
  scope, on every exit. This holds for an `if` or `case` whose every branch
  makes a fresh buffer; a branch that ends with an `erg` binding it declares
  (`{ erg made = make(); made }`), or whose value is a `?`, makes one too.
  An `abs` binding of an `if` or `case` that makes a fresh buffer in one
  branch and yields a view in another is rejected with `E1061`: the binding
  would hold a buffer to release on one path and nothing on the other, and
  Actus keeps no hidden flag to tell the paths apart (ADR-0125). Write the
  difference, for example an `erg` binding that owns the fresh buffer and an
  `abs` binding that views either buffer, or one `abs` binding in each branch
  of an `if` statement.
- An `abs` binding of a part of a new value, `abs note = ref make().note;`, is `E1010` when the
  whole value has something to release or a drop contract: it ends with the statement, and the view
  would not. Write `erg shelf = make();` and observe `ref shelf.note` (REQ-VIEW-0127).
- An `abs` field or an `abs` payload differs from an `abs` binding: it has no
  scope of its own that could own a fresh buffer, because the holder can be
  handed on. A fresh buffer as its value is rejected with `E1160`; bind the
  buffer to an `erg` binding first and let the field observe it.
- A view of a struct, an enum, a pack or an array is the place it observes: it
  copies nothing, whatever the size of the value is.
- The native form of a view of a buffer is a header in the frame of whoever
  holds it; a verb that returns `-> abs Buffer` fills a header that its caller provides,
  so a view never allocates. A view outside its buffer traps when it is made,
  with the message of `buffer[i]` outside the length.

```actus compiles
verb head(abs input: Buffer) -> abs Buffer {
    return raw_slice(buffer: abs input, start: 0, length: 1);
}
```
