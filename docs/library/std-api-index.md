# Actus standard-library API index

This index lists the public standard-library facades available through the
selected `std` runtime. Internal facades, raw C bridges, and platform types are
not public APIs.

## `std::time`

`std::time` is an integer-only monotonic timing surface. It has no calendar,
timezone, or wall-clock meaning and does not allocate Actus storage.

- `Instant`, `Duration`, and `Deadline` are provider-domain value types.
- `TimeError` reports provider unavailability, overflow, precision loss, zero
  divisors, negative durations, invalid timer periods, and invalid timer state.
- `monotonic_nanos() -> u64` reads the active monotonic provider.
- `now() -> Instant` captures a provider-domain instant.
- `instant_ticks(abs Instant) -> u64` reads the value of an instant.
- `duration_nanos`, `duration_seconds`, `duration_milliseconds`, and
  `duration_microseconds` construct checked durations.
- `duration_as_nanos`, `duration_as_seconds`, `duration_as_milliseconds`, and
  `duration_as_microseconds` perform checked conversions.
- `duration_since` and `elapsed_since` perform checked instant subtraction.
- `duration_add`, `duration_sub`, `duration_mul`, and `duration_div` perform
  checked integer arithmetic.
- `deadline_after` and `deadline_from_now` construct monotonic deadlines.
- `expired` and `remaining` inspect deadlines without mutation.
- `delay` is an explicit busy-wait operation; `sleep` is an explicit
  scheduler-aware provider operation.
- `timer_one_shot`, `timer_periodic`, `timer_arm`, `timer_arm_at`,
  `timer_poll`, `timer_poll_at`, `timer_cancel`, and `timer_state` implement
  caller-owned one-shot and periodic timer state machines.

Hosted availability is selected by the runtime profile and provider contract.
Freestanding targets must declare a compatible provider; the compiler does not
silently link the hosted implementation.

## `std::io`

The guide pages are under [`std::io`](../guide/library/io/README.md).

- `IoError` is the error of every console, stream and filesystem operation.
- The roles `Reader` and `Writer`.
- Console: `print`, `println`, `eprint`, `eprintln`, `read`, `read_line`,
  `read_byte`, `write`.
- `Cursor`, with `cursor`, `cursor_read`, `cursor_write`, `cursor_flush` and
  `seek`: a stream in memory.
- `BufferedReader` and `BufferedWriter`, with `buffered_reader`, `refill`,
  `buffered_writer`, `buffered_write`, `flush_buffer`.
- `copy_stream` moves bytes from a reader to a writer; `reserve` and `clear`
  prepare a buffer.

## `std::fs`

The guide pages are under [`std::fs`](../guide/library/filesystem/README.md).

- `File`: `file_open`, `file_create`, `file_read`, `file_write`, `file_flush`,
  `file_sync_data`, `file_sync_all`, `file_close`, `file_metadata`, and
  `file_seek_start`, `file_seek_current`, `file_seek_end` with `SeekFrom` and
  the role `Seeker`.
- `OpenOptions`: `options_new`, `options_read`, `options_write`,
  `options_append`, `options_truncate`, `options_create`,
  `options_create_new`, `options_close_on_exec`, `options_open`.
- `CopyOptions`: `copy_options_new`, `copy_options_overwrite`,
  `copy_options_preserve_metadata`.
- Paths: `remove_file`, `rename`, `copy_file`, `copy_file_with_options`,
  `create_dir`, `create_dir_all`, `remove_dir`, `remove_dir_all`,
  `canonicalize`, `same_file`.
- Whole files: `read_to_bytes`, `read_to_string`, `write_file`,
  `write_file_atomic`, `write_file_atomic_synced`, `sync_parent_directory`,
  `publish_file_coordinated` with `CoordinatedPublication`.
- `Metadata`: `metadata`, `symlink_metadata`, `metadata_absent`,
  `metadata_detailed` and `symlink_metadata_detailed` with `MetadataError`,
  `is_readonly`, `is_symlink`.
- `Directory`: `read_dir`, `read_dir_ordered`, `read_dir_filtered`,
  `next_dir_entry`, `close_dir`, and `DirectoryEntry` with
  `directory_entry_is_file`, `directory_entry_is_dir`,
  `directory_entry_is_symlink`, `directory_entry_file_type`.
- `Walker`: `walk`, `next_walk_event`, `close_walker`, `release_walker`, with
  `WalkOptions`, `WalkEvent`, `WalkEventKind` and `WalkErrorPolicy`.
- Locks: `file_lock_shared`, `file_lock_exclusive`, `file_try_lock`,
  `file_unlock`.
- Temporary resources: `temporary_file_open`, `temporary_directory_open`,
  `temporary_file_cleanup`, `temporary_directory_cleanup`, with
  `TemporaryFile`, `TemporaryDirectory` and `TemporaryError`.

## `std::path`

The guide pages are under [`std::path`](../guide/library/path/README.md).

- `Path`, `PathPlatform` and `PathError`.
- Construction: `path_from_posix`, `path_from_windows_utf16`,
  `path_from_ascii`.
- `PathComponent` and `PathComponents`: `parent`, `file_name`, `file_stem`,
  `extension`, `components`, `next_component`.
- Questions: `is_absolute`, `is_relative`, `has_root`, `starts_with`,
  `ends_with`, and `posix_root`, `posix_is_separator`, `windows_root`,
  `windows_is_separator` with `PosixRoot` and `WindowsRoot`.
- Changes: `normalize`, `join`, `push`, `reserve_path`, `set_file_name`,
  `set_extension`.

## `std::string`

The guide pages are under [`std::string`](../guide/library/string/README.md).

- `string_length` and `string_byte_at` observe a `String`.
- `Utf8Buffer` owns text: `utf8_from_buffer`, `utf8_from_string`,
  `utf8_length`, `utf8_byte_at`.
- `StringError` is the error of every operation.

## `std::wire`

The guide pages are under [`std::wire`](../guide/library/wire/README.md).

- Frames: `WireHeader`, `wire_crc16_ccitt`, `wire_header_encode`,
  `wire_header_decode`, `wire_frame_encode`, `wire_frame_decode`.
- `WireParser` with `WireParserStatus`: `wire_parser_empty`,
  `wire_parser_feed`, `wire_parser_status`, `wire_parser_header`,
  `wire_parser_consumed`, `wire_parser_reset`.
- `WireSequenceWindow`: `wire_sequence_empty`, `wire_sequence_accept`,
  `wire_sequence_highest`, `wire_sequence_reset`,
  `wire_sequence_replace_context`.
- Fragments with `WireReassembly`, and `WireEndpoint` with
  `wire_endpoint_parse`.
- `WireError` and `WireEndpointError`.

## `std::process`

The guide page is [`std::process`](../guide/library/process/README.md).

- `Arguments`: `arguments`, `count`, `next_arg`.
- `ProcessError`, `PROCESS_MAX_ARGUMENTS` and `PROCESS_MAX_ARGUMENT_BYTES`.

## `std::charmap`

The guide page is [`std::charmap`](../guide/library/charmap/README.md).

- `ka_encode` and `ka_decode` translate between UTF-8 and one byte for each
  Georgian letter.
- `CharmapError`, and the bounds of the code: `KA_FIRST_BYTE`, `KA_LAST_BYTE`,
  `KA_FIRST_UTF8_TAIL`, `KA_LAST_UTF8_TAIL`, `KA_UTF8_PREFIX`,
  `KA_UTF8_SECOND`.

## `std::volatile`

The guide page is [`std::volatile`](../guide/library/volatile/README.md).

- `volatile_read_u8`, `volatile_read_u16`, `volatile_read_u32` and
  `volatile_read_u64` read through a `VolatileAddress[T]`.
- `volatile_write_u8`, `volatile_write_u16`, `volatile_write_u32` and
  `volatile_write_u64` write through a `VolatileWriteAddress[T]`.
- `VolatileError` is the error of every operation.

## `std::region`

`std::region` is the public facade for a bounded logical storage resource. It
keeps a logical index space separate from its bounded resident window. It does
not convert an inline `Array[T, N]`, perform an implicit page fault, open a
file, allocate an unbounded collection, or expose a raw pointer.

### Current public types and errors

- `Region[T]` is an opaque, owned, compiler-defined runtime descriptor for a
  fully sized element type.
- `RegionError` is the typed failure enum for invalid descriptors, handles,
  generations, windows, offsets, buffers, capabilities, and provider failure.

### Current public operations

- `region_open[T](dat backing: Buffer, logical_length: u64,
  window_start: u64, window_count: u64) -> Result[Region[T], RegionError]`
  validates the element stride and opens one explicit resident window.
- `region_read[T](abs region: Region[T], index: u64,
  ins destination: Buffer) -> Result[Int, RegionError]` reads one resident
  element into an exact-size caller-owned buffer.
- `region_write[T](ins region: Region[T], index: u64,
  abs source: Buffer) -> Result[Int, RegionError]` writes one element and
  marks the resident state dirty.
- `region_publish[T](ins region: Region[T]) -> Result[u64, RegionError]`
  publishes the current resident bytes and advances the generation.
- `region_cancel[T](ins region: Region[T]) -> Result[Int, RegionError]`
  restores the last published resident bytes.
- `region_close[T](ins region: Region[T]) -> Result[Int, RegionError]`
  releases the capability exactly once.

- `region_read_range`, `region_write_range`, `region_volatile_read_range` and
  `region_volatile_write_range` copy several elements in one call.
- `region_logical_length`, `region_window_start`, `region_window_count`,
  `region_generation`, `region_dirty` and `region_pinned` observe the state.
- `region_remap` moves the window; `region_pin` and `region_unpin` hold it in
  place.

Their signatures are on the [API page of the guide](../guide/library/region/api.md).

### Public boundary and private implementation

The canonical facade is `library/std/src/region/region.act`. The public
declarations are split between `error.act` and `api.act`. The
`actus_region_open`, `actus_region_read`, `actus_region_write`,
`actus_region_publish`, `actus_region_cancel`, and `actus_region_close`
declarations in `api.act` are private unsafe runtime bridges; applications
must use the typed public verbs above.

The complete Region contract and its planned extensions are recorded in
[ADR-0079](../decisions/ADR-0079-region-capability-completeness.md) and
[Phase 41](../roadmap/phase-41-region-capability-completeness.md).

## `std::boxed`

`std::boxed` builds the owner of one value in a block of its own
([ADR-0147](../decisions/ADR-0147-by-value-storage-and-enum-abi.md)). The type
`Boxed[T]` belongs to the compiler; it is one pointer, and its release ends the
value and frees the block.

- `box[T](dat value: T) -> Result[Boxed[T], BoxedError]` writes a struct
  literal or an array constructor directly into a block. It has the
  `allocation` effect.
- `BoxedError.AllocationFailure` says that no block could be allocated; the
  owners handed over for the value are released.

The canonical facade is `library/std/src/boxed/boxed.act`. The
`actus_boxed_allocate` and `actus_boxed_drop` symbols are private runtime
bridges that the compiler calls.
