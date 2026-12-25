# Filesystem errors

Filesystem operations use `IoError` from `std::io` so applications can handle
I/O failures consistently across console, file, and path APIs.

## `Failed`

The host rejected the operation or the provider could not complete it. This
covers missing paths, invalid host state, failed close, failed seek, rejected
directory operations, and failed publication steps. Most operations also give
`Failed` when the host denies permission, and `options_open` gives it when
`options_create_new` finds an existing file. `metadata_detailed` tells a missing
path from a denied one.

## `EndOfStream`

A read or write reached the provider's end-of-stream status. A read caller may
use the successful byte count it already received; it must not silently treat
an end status as arbitrary data.

## `InvalidInput`

The operation received an invalid input under the shared I/O contract. Path
construction and option selection should normally reject invalid values before
filesystem execution, but this result remains part of the public error domain.

## `InvalidData`

The bytes were not valid for the requested representation. `read_to_string`
uses this error for invalid UTF-8 and does not return the malformed buffer as
text.

## `Unsupported`

The target has no such operation, for example a directory sync, a file lock or
the replacement of a file in one step.

## `PermissionDenied`

`walk` and `next_walk_event` met a directory that the caller may not read.

## `Busy`

`file_try_lock` and `publish_file_coordinated` found the lock held by another
owner.

## `CrossDevice`

`rename` cannot move a file to another filesystem. Copy it and remove the
source.

## `AlreadyExists`

`copy_file_with_options` found a file at the destination, and its options do not
select `copy_options_overwrite`. The file is unchanged.

## Error ownership

The facade cleans temporary file and buffer resources before returning an
error. The caller keeps the paths and the write buffers that the operation
observed. The caller owns successful returned buffers and files and must handle them as moved
values.

## Preserve distinctions

Do not map every `IoError` to an empty buffer, zero byte count, or a generic
success. The variants represent different recovery decisions.
