# Comments and documentation

Actus has short implementation comments and declaration documentation.

## Short comments

Use `#` for an implementation comment:

```actus compiles
struct Frame {
    payload_length: u16,
}

verb payload_size(abs frame: Frame) -> Int {
    # The length field excludes the checksum trailer.
    erg payload_length: u16 = frame.payload_length;
    return payload_length as Int;
}
```

`//`, `///`, and foreign-language comment syntax are not Actus comments.

## Documentation blocks

Use `""" ... """` for documentation attached to a declaration:

```actus compiles
enum DecodeError {
    ShortFrame,
}

"""
Reads the payload length of one frame from the caller-owned input storage.

The input is observed through abs and stays with the caller. `Ok` holds the
first byte of the frame, which is the length; `Err(DecodeError.ShortFrame)`
says that the input is empty. The operation does not allocate.
"""
verb read_length(abs input: Buffer) -> Result[Int, DecodeError] {
    if buffer_length(buffer: abs input) == 0 {
        return Err(DecodeError.ShortFrame);
    }
    return Ok(input[0] as Int);
}
```

Document public types, packs, enums, external declarations and constants, and
every verb. `actus check --strict` reports `E1840` for a verb without a
documentation block, also a private one, for an `open` struct or enum, and for
each of its fields or variants; the ordinary check does not. The block must
describe implemented behavior and the source contract; it must not describe an
unimplemented future API as usable code.

## Writing documentation

Explain the purpose first, then the inputs and outputs. State ownership roles
and cleanup when they affect callers. State allocation and I/O behavior when
the operation has a boundary with a runtime or filesystem.

Keep examples close to the declaration they explain. Use links to focused
handbook pages for long explanations instead of copying the same rule into
every page.
