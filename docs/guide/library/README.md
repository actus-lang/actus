# Actus standard library

This section is the practical guide to the public modules under
`library/std/src/`. Each library has its own directory with an index and API
reference. Module-specific ownership, failure, lifecycle, and runtime details
are kept beside the module they describe.

## Libraries

- [`std::io`](io/README.md): console streams, reader and writer contracts,
  cursors, buffering, and stream copying.
- [`std::fs`](filesystem/README.md): hosted files, metadata, options, seeking,
  and atomic file operations.
- [`std::path`](path/README.md): platform-aware path values and builders.
- [`std::string`](string/README.md): observed strings and owned UTF-8 buffers.
- [`std::time`](time/README.md): monotonic time, durations, deadlines, and
  timers.
- [`std::region`](region/README.md): bounded logical regions and lifecycle.
- [`std::boxed`](boxed/README.md): the owner of one large value in a block of
  its own.
- [`std::wire`](wire/README.md): bounded binary framing and reassembly.
- [`std::process`](process/README.md): the arguments of the command line.
- [`std::charmap`](charmap/README.md): text with one byte for each letter.
- [`std::volatile`](volatile/README.md): single reads and writes of device
  registers.
- [Errors and results](errors/README.md): typed failure handling used by the
  standard library.

## Package and runtime selection

The standard library is selected through the package build setting:

```toml
[build]
runtime = "std"
```

Read [runtime profiles](runtime-profiles.md) before importing hosted modules.
The compiler resolves canonical facades such as `std::io`, `std::fs`,
`std::path`, and `std::string`; application code must not import their raw
runtime bridges.

## Complete references

- [Declaration inventory for the original standard-library guide](reference/20-standard-library.md)
- [Standard-library source](../../../library/std/src/)
- [Standard-library tests](../../../tests/)

Each module guide explains its public operations beside their actual use. The
implementation source docstrings and tests remain the declaration-level and
behavioral contracts.

## How to use a library

1. Import the public facade, for example `import std::io;`, and use the local
   namespace (`io::...`). Use `import { open std::io };` only when unqualified
   access is intentional.
2. Read the module's ownership page before passing buffers or resources.
3. Declare the effects of the calls on your verb: `meta effect("filesystem",
   "blocking")` before a verb that opens a file. The compiler names a missing
   effect (`E1121`). See [`meta effect`](../meta-attributes/effect.md).
4. Handle every fallible result with `case` or `?`.
5. Use the public facade; raw runtime bridges are implementation details.
6. Check the selected runtime profile before using hosted services.
