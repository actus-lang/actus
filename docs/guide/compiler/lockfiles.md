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

## Registry packages

A package from a registry is one `[[registry_package]]` entry: its full name,
its version, the registry it comes from, the sha256 of its archive and the
packages it imports, so the whole dependency graph can be read from the
lockfile. `actus lock` writes these entries; it reads the index of each
registry, selects for every package the lowest version that satisfies the
requirements (a version that is yanked is never selected), and is the only
command that reads an index. Builds read the lockfile, take each archive from
the cache, download the ones the cache lacks and compare each with its
checksum.

| Command | What it does |
|---|---|
| `actus lock` | Resolves the registry dependencies and writes `Actus.lock`. When a package moves away from a version that was yanked, it prints `<owner>/<name> <old> was yanked; selected <new>`. |
| `actus lock --check` | Compares the lockfile with the manifests and the cache; reads no registry, so a package published or yanked later cannot make it fail. |
| `actus lock --upgrade [<local name>]` | Raises the requirements of `Actus.toml` to the newest published version of their major that is not yanked (an exact `=` requirement and a range stay), then locks. |
| `actus add <owner>/<name>[@<requirement>] [--as <local name>] [--registry <name>]` | Adds the dependency to `Actus.toml` and locks. |
| `actus vendor [dir]` | Copies the archives of the lockfile to `dir` (default `vendor`) and records `[vendor] directory = "<dir>"` in `Actus.toml`; builds then need no registry. |

`--offline` on `check`, `build`, `run`, `test`, `lock`, `add` and `vendor`
forbids the network: a build downloads no archive, and `lock`, `add` and
`vendor` read only registries that are files (`file://`).

## Publishing to a registry

`actus publish --package <owner>/<name> [--to <registry>] [--out <dir>]` does
not upload anything. It checks the package and writes the files of a pull
request to the index repository: `index/<owner>/<name>` with the new line,
`owners/<owner>` and the archive. The gates, in order, are the package name
(never `std`, `core` or the owner `actus`) and the manifest (no local `path`
dependency and no git source), a version that is not published yet, the
look-alike rule (a name equal to another name of the owner once `_` is removed
is refused), `actus check --strict`, `actus test --strict` and the interface
check: the public interface (verbs with their roles, types, effects, structs,
enums, roles) is compared with the highest earlier version of the same major,
and the version must take the step the changes need. A role change, a removed
or renamed declaration or an added effect is a major change; a new declaration
is a minor one; before 1.0 each step shifts one place.
