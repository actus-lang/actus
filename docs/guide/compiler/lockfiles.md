# Lockfiles

`Actus.lock` records resolved package and runtime dependency state. It keeps
repeated package operations deterministic and lets the compiler check whether
the manifest and resolved state agree.

Only `actus lock` writes `Actus.lock`, and `actus new` and `actus init` write
it with the project they create. `check`, `watch`, `build`, `run`, `test` and
`publish` never write it. A project needs a lockfile when it has a dependency,
uses the `std` runtime or sets `source_limits = "limitless"`; when that
lockfile is missing those commands fail with `E1800`, "Actus.lock is missing;
run `actus lock` to create it", and an existing lockfile that no longer matches
the manifest fails as out of date. A `core` or `freestanding` project without
dependencies and with the default source limits needs no lockfile. The language
server, `actus fmt` and `actus conformance` ignore a missing lockfile.

Every checksum in `Actus.lock` (the content of a dependency, the `std` runtime)
is a sha256 digest written as `sha256:` followed by 64 lower-case hexadecimal
digits, and the lockfile carries `lockfile_version = 4`. A lockfile with any
other version is out of date: the failure names the version it found and says
to run `actus lock`, which writes a new lockfile. A package archive record in
a registry and the checksum that `actus publish` prints use the same form.

Use the lock command described by the project workflow to synchronize and check
the lockfile. Review lockfile changes separately from language or runtime
changes. Do not hand-edit a generated lock value to hide a dependency mismatch.
