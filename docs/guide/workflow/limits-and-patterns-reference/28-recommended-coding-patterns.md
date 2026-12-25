# Recommended coding patterns

This page holds the full detail of its subject. The shorter handbook pages explain the subject first in everyday words.

## 28. Recommended coding patterns

### Typed failure instead of sentinel status

```actus compiles
const HEADER_SIZE: Int = 4;

enum DecodeError {
    ShortFrame,
}

verb parse_length(abs frame: Buffer) -> Result[u16, DecodeError] {
    if buffer_length(buffer: abs frame) < HEADER_SIZE {
        return Result[u16, DecodeError].Err(DecodeError.ShortFrame);
    }
    erg length = (frame[0] as u16) | ((frame[1] as u16) << 8);
    return Result[u16, DecodeError].Ok(length);
}
```

Prefer `Result` at public boundaries. Translate foreign negative statuses once
and preserve the typed error after that.

### Explicit ownership in a pipeline

```actus compiles
import { open std::io };

meta effect("filesystem", "blocking")
verb process(ins storage: Buffer) -> Result[Int, IoError] {
    read_line(buffer: ins storage)?;
    return write(buffer: abs storage);
}
```

Make every transfer visible at the call site. Avoid hidden copies and do not
pass an owner as an ordinary argument when the callee needs a different role.

### Fixed-width protocol arithmetic

```actus compiles
const HEADER_SIZE: u16 = 8u16;
const FLAG_VALID: u8 = 0x01u8;

verb valid_flags(erg flags: u8) -> Bool {
    return (flags & FLAG_VALID) != 0u8;
}
```

Use typed literals and constants. Avoid `Int` for fields whose width is part of
the wire or hardware contract.
