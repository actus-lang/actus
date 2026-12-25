# Ownership and cleanup

## Inspection

These parameters are only observed:

```actus compiles
import { open std::string };

verb first_byte(abs text: String) -> Result[Int, StringError] {
    return string_byte_at(text: abs text, index: 0);
}

verb first_owned_byte(abs text: Utf8Buffer) -> Result[Int, StringError] {
    return utf8_byte_at(text: abs text, index: 0);
}
```

The callee cannot consume the source through these APIs. `string_length`,
`string_byte_at`, `utf8_length`, and `utf8_byte_at` leave the source available
to the caller after return.

## Consuming destination storage

Constructors take the destination as `dat storage: Buffer`:

```actus compiles
import { open std::string };

verb accept(dat storage: Buffer) -> Result[Utf8Buffer, StringError] {
    return utf8_from_buffer(storage: dat storage);
}

verb copy_text(abs source: String, dat storage: Buffer)
    -> Result[Utf8Buffer, StringError] {
    return utf8_from_string(text: abs source, storage: dat storage);
}
```

The `dat` at the call shows who owns the storage from there on. On success, the returned
`Utf8Buffer` owns the storage. On failure, rejected storage is dropped before
the typed error is returned. The caller must not use the consumed binding as
if the call had only observed it.

## Exclusive provider loan

During `utf8_from_string`, the provider receives the destination as an
exclusive `ins` loan while copying. This allows mutation during the provider
call without publishing a second owner. The public constructor then consumes
the storage into the result or cleans it up on failure.

## Cleanup paths

There are two valid terminal paths for constructor storage:

- success: `Buffer` becomes `Utf8Buffer.storage`;
- failure: the rejected buffer is dropped exactly once.

No partial result is returned. This is especially important for capacity,
provider, and validation failures.

## Reading does not mutate

Byte and length access uses `abs` and does not alter `storage` or `length`.
They may reject an invalid aggregate with `InvalidStorage`, but they never
repair it in place.
