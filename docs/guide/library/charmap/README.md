# `std::charmap`

`std::charmap` writes text with one byte for each letter and reads it back. It
is for places where the size of a text matters, such as a record in a file or a
frame on a wire. It has one code today, `ka`, for modern Georgian.

A Georgian letter takes three bytes in UTF-8. In the code `ka` it takes one:

| UTF-8 | `ka` |
| --- | --- |
| an ASCII byte, `0` to `127` | the same byte |
| a letter from `ა` (`E1 83 90`) to `ჰ` (`E1 83 B0`) | one byte, `128` to `160` |

The result is not UTF-8 and not ASCII. Decode it before it goes to a verb that
expects text.

```actus compiles
import { open std::charmap, open std::io, open std::string };

"""Writes a Georgian word in one byte for each letter and reads it back."""
meta effect("filesystem", "blocking")
verb round_trip(dat text: Utf8Buffer) -> Result[u32, CharmapError] {
    erg encoded = Buffer[9];
    erg letters = ka_encode(input: abs text.storage, output: ins encoded)?;
    erg decoded = Buffer[27];
    ka_decode(input: abs encoded, output: ins decoded)?;
    println(buffer: abs decoded);
    return Ok(letters);
}

"""Entry point: the number of letters, or -1 when the word is rejected."""
meta effect("filesystem", "blocking")
verb main() -> Int {
    erg storage = Buffer[0];
    drop(reserve(buffer: ins storage, capacity: 32));
    erg made = utf8_from_string(text: "გამარჯობა", storage: dat storage);
    return case dat made {
        Result.Ok(text) => {
            erg done = round_trip(text: dat text);
            return case dat done {
                Result.Ok(letters) => letters as Int,
                Result.Err(_) => -1,
            };
        },
        Result.Err(_) => -1,
    };
}
```

The program prints `გამარჯობა` and ends with the status 9, the number of
letters.

## Public API

```actus fragment
open verb ka_encode(abs input: Buffer, ins output: Buffer) -> Result[u32, CharmapError];
open verb ka_decode(abs input: Buffer, ins output: Buffer) -> Result[u32, CharmapError];
```

Both verbs observe `input` and are lent `output`; the caller keeps both
buffers. `Ok(count)` is the number of bytes written, from offset zero.

The room of `output` is its length, not its capacity, and the call does not
change that length. `Buffer[9]` has room for nine bytes. When `output` is
longer than the result, the bytes after `count` stay as they were.

The whole input is checked before the first byte is written. After an `Err`
the contents of `output` are unchanged.

## Errors

| `CharmapError` | Cause |
| --- | --- |
| `InvalidUtf8` | The input of `ka_encode` ends in the middle of a letter or is not UTF-8. |
| `UnmappedByte` | The input holds a character, or a byte, that the code does not have. |
| `InsufficientCapacity` | `output` is shorter than the result. |
| `InvalidStorage` | A buffer is not valid. |

A character without a code is never replaced by another one and never left out.

## Availability

The code calls no operating system, opens nothing and allocates nothing.

## Source and decision

- [Implementation](../../../../library/std/src/charmap/)
- [ADR-0083](../../../decisions/ADR-0083-bounded-charmap-codecs.md)
