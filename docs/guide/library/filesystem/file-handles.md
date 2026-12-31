# File handles and streaming

## Opening

`file_open` opens an existing path for reading. `file_create` creates or
truncates a path for writing. Both observe the `Path` only for the provider call
and return `Result[File, IoError]`.

```actus compiles
import { open std::fs, open std::io, open std::path };

meta effect("filesystem", "blocking")
verb first_chunk(abs path: Path, ins bytes: Buffer) -> Result[Int, IoError] {
    erg opened = file_open(path: abs path);
    return case dat opened {
        Result.Ok(file) => file_read(self: ins file, buffer: ins bytes),
        Result.Err(error) => Err(error),
    };
}
```

A failed open does not produce a usable handle and has no handle cleanup path.
A successful open creates one owned `File`.

## Reading

Reading needs an exclusive loan of both the file and destination buffer:

```actus compiles
import { open std::fs, open std::io };

meta effect("filesystem", "blocking")
verb read_some(ins file: File, ins bytes: Buffer) -> Result[Int, IoError] {
    erg count = file_read(self: ins file, buffer: ins bytes)?;
    return Ok(count);
}
```

The provider writes into existing storage and returns an exact byte count.
The library does not return a hidden newly allocated buffer from this verb.
The caller decides capacity and may reserve it before reading.

## Writing

Writing takes an `ins` loan of the file and an immutable `abs` view of the
source buffer:

```actus compiles
import { open std::fs, open std::io };

meta effect("filesystem", "blocking")
verb write_some(ins file: File, abs bytes: Buffer) -> Result[Int, IoError] {
    erg written = file_write(self: ins file, buffer: abs bytes)?;
    return Ok(written);
}
```

The source remains available after the call. A short successful count is
visible to the caller and must be handled when the application requires a
complete write.

## Flush and close

`file_flush` asks the provider to commit buffered file state. `file_close`
releases the underlying resource and marks a successful handle invalid. The
`Drop` performance invokes cleanup when the owner leaves scope, so explicit
close is useful when the application needs to observe a close result but is
not required to invent a second cleanup mechanism.

A failed close leaves the handle live for deterministic cleanup retry. Do not
copy the `File` value or extract its opaque handle for external storage.

## Cursor movement

Use `file_seek_start`, `file_seek_current`, or `file_seek_end` directly, or
use the `Seeker` performance with `SeekFrom`. Success returns the new absolute
byte position:

```actus compiles
import { open std::fs, open std::io };

meta effect("filesystem", "blocking")
verb move_by(ins file: File, abs relative_offset: Int) -> Result[Int, IoError] {
    erg position = file_seek_current(
        self: ins file,
        offset: abs relative_offset
    )?;
    return Ok(position);
}
```

The offset is signed. Seeking does not read or write payload bytes.

## Metadata from a handle

`file_metadata(ins self: File)` returns copied `Metadata` facts while retaining
ownership of the file. It does not close or transfer the handle.

## Reader, Writer, Seeker, and Drop

`File` implements the standard performances:

- `Reader.read(ins self, ins buffer)` delegates to `file_read`;
- `Writer.write(ins self, abs buffer)` delegates to `file_write`;
- `Writer.flush(ins self)` delegates to `file_flush`;
- `Seeker.seek(ins self, dat from)` dispatches on `SeekFrom`;
- `Drop.drop(ins self)` closes the resource during scope teardown.

These performances preserve the same ownership and typed-result contracts as
the named verbs.
