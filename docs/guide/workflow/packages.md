# Packages and the registry

A package is the unit that Actus distributes and depends on. It has a name, a
version and a manifest, `Actus.toml`. A package is either a program, which
runs, or a library, which other packages import. A package can depend on a
local package by `path`, or on a published package from a registry.

This page covers:

- [libraries and programs](#libraries-and-programs);
- [depending on a package](#depending-on-a-package) and
  [version requirements](#version-requirements);
- [`actus add`, `actus lock`, the cache and `actus vendor`](#adding-locking-and-fetching);
- [the effects a dependency may bring](#the-effects-of-a-dependency);
- [publishing a library](#publishing-a-library);
- [the layout of a registry](#the-layout-of-a-registry).

The rules are in ADR-0139 (the registry) and ADR-0140 (library packages). The
manifest keys are listed in [`Actus.toml`](../compiler/actus-toml.md) and the
lockfile in [Lockfiles](../compiler/lockfiles.md).

## Libraries and programs

`[package] kind` says what the package is.

| | Program | Library |
|---|---|---|
| `kind` | `"program"` (the default when the key is absent) | `"library"` |
| Root file | `src/main.act` | `src/lib.act` |
| Entry verb | `entry` names it (`main` by default) | none: `entry` is an error |
| Content | a `verb main` that runs | modules that others import |

The root file of a library only opens modules. Each `open <module>;` line names
a module of the package: a directory with its facade, or a source file at the
root of `src`.

```actus compiles
"""
Root of the library: it opens the modules the library exports.
"""

"""Re-export the frame helpers."""
open frames;
```

Another package never reads `lib.act`. It imports the modules by their names.

Create a library with `actus new <name> --lib`, or with `actus init --lib` in
the current directory. (`--no-git` leaves out the git repository that
`actus new` otherwise creates.) The options may come before or after the name.

```text
$ actus new wire --lib --no-git
created `wire`

Next steps:
  cd wire
  actus check
  actus test
```

The new project has these files:

```text
wire/Actus.toml
wire/Actus.lock
wire/.gitignore
wire/src/lib.act
wire/src/numbers/numbers.act
wire/src/numbers/increment.act
wire/src/numbers/tests/increment.act
```

`Actus.toml` has `kind = "library"` and no `entry`:

```toml
[package]
name = "wire"
version = "0.1.0"
edition = "alpha"
kind = "library"

[build]
target = "host"
profile = "debug"
runtime = "std"
```

The `.gitignore` lists `/capsula/`, `*.o`, `*.bin` and `*.actus`. It does not
list `Actus.lock`: the lockfile is the configuration baseline of the project and
is committed with the manifest.

`lib.act` opens the example module `numbers`. The module has one documented
open verb, `increment`, and one test. The project passes `actus check --strict`
and `actus test --strict` as it is.

| Command | In a library |
|---|---|
| `actus check`, `actus check --strict`, `actus watch` | start from `src/lib.act` and load every module it opens; a module that is missing or does not check fails the check |
| `actus test` | finds the `meta test` verbs by the layout of the `tests` directories, as in a program |
| `actus publish --package` | publishes the library (see [Publishing a library](#publishing-a-library)) |
| `actus run`, `actus build`, `actus watch --build` | refused with `E1807`; nothing is built |

A library has no entry verb, so there is nothing to run, and a native object
is the code reachable from one entry verb. `actus run` says so and exits with
status 1:

```text
$ actus run
/work/wire/Actus.toml: error[E1807] at 5:8: `wire` is a library (kind = "library"): it has no main verb to run
For more information about an error, run `actus explain E1807`.
```

`actus build` gives the same message with "to build". To get something that
runs, make the package a program: remove `kind = "library"` and give it a
`verb main`.

## Depending on a package

A dependency is a table in `[dependencies]`. The key of the table is the
dependency's local name.

```toml
[dependencies]
wire = { package = "work/wire", version = "^1.0", registry = "work" }
board = { path = "../board" }

[registries]
work = "https://packages.example.com"
```

| Key | Meaning |
|---|---|
| `package` | The full name of a registry package, `<owner>/<name>`. |
| `version` | The version requirement. Required with `package`. |
| `registry` | The name of an entry of `[registries]`. Without it the dependency comes from the default registry. |
| `effects` | The effects the dependency may perform (see [The effects of a dependency](#the-effects-of-a-dependency)). |
| `path` | A local package, relative to the manifest. It excludes `package`. |

`package` and `path` are mutually exclusive. `registry` and `effects` belong to
a `package` dependency. A bare version string (`wire = "1.0"`) cannot name an
owner and is rejected. The old `[package] dependencies` key no longer exists.
The error message shows the table form:

```text
Actus.toml: error[E1800] at 11:8: cannot parse the manifest: a dependency is a table and a bare version string cannot name an owner; write `<name> = { package = "<owner>/<name>", version = "<requirement>" }` or `<name> = { path = "<directory>" }` in `dependencies.wire`
```

### Package names

A published package has the full name `<owner>/<name>`.

- The owner is a user or organisation. It has lower case ASCII letters,
  digits and `-`. It does not start or end with `-`, has no two `-` in a row
  and has at most 39 characters.
- The name has lower case ASCII letters, digits and `_`. It starts with a
  letter and has at most 64 characters.
- The owner `actus` and the names `std` and `core` are reserved. `std` is part
  of the toolchain and is never read from a registry.

A manifest that names a package of another form is rejected. A name that equals
another name of the same owner once every `_` is removed is refused when the
package is published, so look-alike names cannot be taken.

### Local names and imports

The key of a dependency is its local name. The two kinds of dependency use it
in different ways.

**A registry dependency.** The local name names the package as a whole, as
`std` does. `import wire;` reaches the root file `lib.act` of the package and
the modules it opens. `wire::<module>` is a module of the package.

```toml
[dependencies]
wire = { package = "work/wire", version = "^1.0", registry = "work" }
```

```actus fragment
import wire;

"""Entry point: read the size of a frame and return it as the exit status."""
verb main() -> Int {
    erg frame: wire::Frame = wire::Frame {
        length: 8,
    };
    return wire::size(frame: abs frame);
}
```

A module can also be imported by its own path:

```actus fragment
import wire::frames;
```

Several items of one import share a block, and a module is followed by braces
to select its declarations: `import { wire, wire::frames };` binds two
namespaces, and `import { wire { Frame, size } };` brings `Frame` and `size`
into the unqualified scope of the file; the exports of `wire` that it does not
select are not reachable through it. An import
path names modules only, so `import wire::size;` is `E1158`, and a selection
can name only what the package exports, each name once (`E1159`). See
[Imports and module namespaces](../modules/imports.md).

The local name is the identity of the package in the build. Packages of two
owners with the same `<name>` live in one project under two keys. The owner
never appears in source:

```toml
[dependencies]
wire_work = { package = "work/wire", version = "^1.0", registry = "work" }
wire_home = { package = "home/wire", version = "^1.0", registry = "work" }
```

The key must be a valid module name: one identifier that is not a keyword.
One local name means one package in the whole graph. A local name that names two packages
is an error that names both packages and the path from the root to each.

**A path dependency.** The local name names the package as a whole, as for a
registry dependency. A path package is a library: its `Actus.toml` says
`kind = "library"` and its root file `src/lib.act` opens its modules. A package
`board` with the module `ports` is imported with the key `board` (or any key
that is a valid module name):

```toml
[dependencies]
board = { path = "../board" }
```

```actus fragment
import board::ports;

"""Entry point: count the ports of the board."""
verb main() -> Int {
    return ports::count();
}
```

`import board;` reaches the root file of the package, whose `open ports;` line
exports the module, so the same verb is `board::count()`. A path package that is
no library, or has no root file, is rejected on `Actus.toml`, and the message
says what to add:

```text
/work/app/Actus.toml: error[E1800]: dependency `board`: the package at `../board` is not a library, so `import board;` has nothing to reach: a dependency names a package as a whole, and a library package opens its modules in its root file (ADR-0140); declare `kind = "library"` in its `[package]` and add the root file `src/lib.act` that opens its modules
```

The standard library is no dependency: `runtime = "std"` supplies `std::<module>`,
and a `path` dependency on the compiler's own `library/std` is `E1800`.

**Verbs of the same name.** Two packages, or two modules, can export a verb of
the same name. They are two verbs with two native symbols, and a qualified call
names one of them (ADR-0141):

```actus fragment
import wire_home;
import wire_work;

"""Calls the frame verb of each package by its local name."""
verb main() -> Int {
    return wire_home::frame(length: abs 1) + wire_work::frame(length: abs 1);
}
```

A call that does not say which package it means is rejected at the call, with
both modules named:

```text
/work/app/src/main.act: error[E1155] at 5:12: `size` is ambiguous in the program: it names the declarations of `wire_home` and `wire_work`; write `wire_home::size` or `wire_work::size` for the one you mean, because an unqualified name must name one declaration
```

That happens when two packages are brought in with `open` (or a selecting
import) and the name is written without a qualifier. Call the verbs of other
packages qualified. Constants follow the same rule: `left::LIMIT` and
`right::LIMIT` are two constants. Structs, enums and packs of one name in
two modules are two types, written `wire_home::Header` and `wire_work::Header`;
a value of one is not a value of the other, even when the two have the same
fields, and an unqualified `Header` that two opened modules offer is `E1155` too.
Roles follow the same rule: two modules can each declare a role `Speaker` with its
own performers and its own `dynamic Speaker` verbs, a value is dispatched through the
role its verb names, and an unqualified `Speaker` that two opened modules offer is
`E1155`.

Constants named in a type position follow the module that writes them: the
capacity of `Array[Int, SLOTS]` in a struct of module `holder` is the `SLOTS` of
`holder`, and a pack field `at HI` is the `HI` of the module that declares the
pack, whatever constants of those names the program and its other modules
declare (ADR-0141).

Native symbols never name the local name an importer gave a package. A type, a
role or a generic instance over a type that two modules declare is named in a
symbol by its package, its module and its name, so renaming a dependency changes
no symbol.

### Registries

`[registries]` maps a name to the base URL of a registry. The URL starts with
`https://` or `file://`.

```toml
[registries]
work = "https://packages.example.com"
```

A dependency without `registry` comes from the default registry,
`https://packages.actus-lang.org`. The service at that address is set up
separately from the compiler. A `registry` that is not in `[registries]` is an
error:

```text
Actus.toml: error[E1800]: dependency `wire`: registry `nope` is not declared; add `nope = "<base URL>"` to `[registries]`
```

An `https://` registry is read by the system `curl`, which must be on `PATH`.
The compiler holds no network library of its own. A `file://` registry is read
from the file system.

### Path dependencies

A `path` dependency is a local library package (`kind = "library"` and the root
file `lib.act`, ADR-0140). It is not published, has no registry
version, and its registry dependencies join the build graph. A published
package cannot have a `path` dependency, because nobody else can resolve it.

## Version requirements

A requirement says which versions of a package are acceptable. Versions follow
semantic versioning 2.0.

| Requirement | Allows |
|---|---|
| `^1.2.3` or `1.2.3` | `>=1.2.3, <2.0.0` |
| `^0.3.1` | `>=0.3.1, <0.4.0` |
| `^0.0.3` | exactly `0.0.3` |
| `~1.2.3` | `>=1.2.3, <1.3.0` |
| `~1` | `>=1.0.0, <2.0.0` |
| `=1.2.3` | exactly `1.2.3` |
| `>=1.2, <2` | the comparators `>=`, `>`, `<` and `<=`, joined by `, ` |

A caret requirement keeps the leftmost non-zero number. A version written
without an operator is a caret requirement. The minor and patch numbers may be
left out (`^1.2`, `~1`).

A pre-release version is lower than its release (`1.2.3-alpha.1` is lower than
`1.2.3`). It is selected only by a requirement that names a pre-release of the
same `major.minor.patch`. Build metadata (`+...`) is not accepted:

```text
Actus.toml: error[E1800]: dependency `wire`: invalid version requirement `1.0+build`: build metadata (`+...`) is not supported in `1.0+build`; remove the part after `+`
```

## Adding, locking and fetching

Only `actus lock` and `actus add` select versions and write `Actus.lock`. The
commands `check`, `test`, `run` and `build` never resolve. They read the lockfile
and fetch the archives that it names.

### `actus add`

```text
actus add <owner>/<name>[@<requirement>] [--as <local name>] [--registry <name>] [--offline]
```

`actus add` writes a dependency to `[dependencies]`, creating the table when it
is missing, and then locks.

- Without `@<requirement>` the requirement is `^` and the newest published
  version that is not yanked and not a pre-release.
- The local name is the name of the package, unless `--as` gives another one.
  It must be a valid module name, and a key that the manifest already uses is
  an error.
- `--registry <name>` names an entry of `[registries]`.
- When the lockfile cannot be resolved, `Actus.toml` is written back as it was.

```text
$ actus add work/wire@^1.0 --as wire --registry work
added `wire = { package = "work/wire", version = "^1.0", registry = "work" }` to `./Actus.toml`
updated `./Actus.lock`
```

### `actus lock`

```text
actus lock [--check | --upgrade [<local name>]] [--offline]
```

`actus lock` resolves the registry requirements of the manifest and of every
local package it reaches by `path`. It writes one `[[registry_package]]` entry
for each package in the graph. The entry has the package name, the version, the
registry, the `sha256` of the archive and the packages it imports. A manifest
without registry dependencies gives the lockfile it gave before.

```toml
[[registry_package]]
package = "work/wire"
version = "1.0.0"
source = "registry+file:///work/registry"
checksum = "sha256:3dc7b1b62341912a432237e90c0e18a20d8a987b77bc495d564f9be454a2a0a0"
```

Commit `Actus.lock` with the manifest.

Resolution follows these rules.

- **Minimal version selection.** For every package, the selected version is
  the highest of the lowest versions that the manifests require. Resolution
  never picks a newer version that nobody asked for. The result depends only on
  the manifests and the index, so the same manifests give the same graph on every
  machine and on every day.
- **One version of each package.** Types belong to one package, so a build
  holds one version of it. When two requirements cannot meet, `actus lock`
  fails and names the path to each requirement, and it writes nothing:

  ```text
  ./Actus.toml: error[E1800]: one version of `work/wire (file:///work/registry)` cannot satisfy every requirement: `root -> work/wire (file:///work/registry) ^1.0.1` and `root -> board -> work/wire (file:///work/registry) ^2.0`; the selected version 2.0.0 does not satisfy `^1.0.1`
  ```

- **No version that satisfies a requirement.** The error lists what is
  published:

  ```text
  ./Actus.toml: error[E1800]: no published version of `work/wire (file:///work/registry)` satisfies `~1.0.1`: root -> work/wire (file:///work/registry) ~1.0.1; published versions: 1.0.0 (yanked), 1.1.0, 2.0.0
  ```

- **Yanked versions.** A version whose index line has `"yanked": true` is
  never selected by a new resolution. A lockfile that already names it still
  builds. When `actus lock` moves a package away from a yanked version, it
  says so:

  ```text
  updated `./Actus.lock`
  work/wire 1.0.0 was yanked; selected 1.1.0
  ```

- **The index is the only input.** The dependencies of a selected version are
  the `dependencies` of its index line. No archive is read to resolve.

### `actus lock --upgrade`

`actus lock --upgrade` raises the requirements written in `Actus.toml`, and
then locks. `--upgrade <local name>` raises one dependency.

A requirement becomes the newest published version that is not yanked, not a
pre-release, and has the same major version (for major 0, the same major and
minor). `^` and `~` keep their operator. An exact `=` requirement, a range and a
requirement that names a pre-release stay as they are, and the command says so
for each dependency. Only the changed values of `Actus.toml` change: comments,
order and layout stay. When the lockfile cannot be resolved, the manifest is
written back as it was.

```text
$ actus lock --upgrade
upgraded `wire`: ^1.0 -> ^1.1.0
updated `./Actus.lock`
```

When the requirement already allows the newest compatible version, the command
reports it and changes nothing:

```text
kept `wire` at ^1.1.0: it already allows the newest compatible version
```

An upgrade is a visible change of the manifest, made on request. No other
command upgrades anything.

### `actus lock --check`

`actus lock --check` compares `Actus.lock` with the manifests. It reads no
registry, whatever the options, and never changes the lockfile. It needs an
existing `Actus.lock`. It verifies that:

- every requirement of the manifests is met by the version of its entry;
- every package has one version, and every entry is reached from a requirement;
- the entries have the shapes and the order that `actus lock` writes;
- the runtime, the source limits and the local packages are as the manifests
  give them;
- for each package that has a cache entry, the checksum of the archive that
  the entry was made from equals the checksum of the lockfile, and the
  extracted files still have the content checksum recorded when they were
  written. A package that is not cached is not an error.

A version published or yanked after the lockfile was written cannot make the
check fail:

```text
$ actus lock --check
checked `./Actus.lock` successfully
```

A cache entry that was made from another archive fails it:

```text
./Actus.lock: error[E1800]: Actus.lock is out of date: the cached archive of `work/wire 1.1.0` has the checksum `sha256:00e9d3d1284490ca1b9433c4ccc38e13bf05dbaf0ee8c5c1f6a86ff64b6eee3f`, but the lockfile names `sha256:13e9d3d1284490ca1b9433c4ccc38e13bf05dbaf0ee8c5c1f6a86ff64b6eee3f`; remove the cache entry or run `actus lock` to update it
```

So does a cache entry whose files were changed after they were written. The
message is the one a build gives (see [The cache](#the-cache)):

```text
./Actus.lock: error[E1800]: the cache entry of work/wire 1.1.0 is not valid: its files have the checksum `sha256:243f29e9b63e7f531924129380cce1b74aebb5a3e2837f46f8e117543543d104`, but `sha256:325d24a05abd91bd0e347b9fb92bb586ea2b37f7569cc2ee4557d7250f523b46` was recorded; remove the directory `/work/home/cache/registry/local-21f49e57af21d160/work/wire/1.1.0` and run the command again
```

### `--offline`

`--offline` is accepted by `check`, `build`, `run`, `test`, `lock`, `add` and
`vendor`. No command then uses the network.

- A build downloads no archive. A package that is not in the cache is an
  error that names the entry:

  ```text
  /work/app2/Actus.toml: error[E1800]: work/wire 1.0.0 is not in the cache (`/work/home-empty/cache/registry/local-21f49e57af21d160/work/wire/1.0.0`) and --offline does not allow downloading it
  ```

- `lock`, `add` and `publish` read only a registry that is a `file://`
  directory. Another registry is reported as not readable offline:

  ```text
  ./Actus.toml: error[E1800]: https://packages.actus-lang.org: --offline does not allow reading a registry over the network; needed by root -> work/wire ^1
  ```

- `vendor` takes the archives that are already in its directory. An archive
  that would have to be downloaded is an error, even when the cache holds it:

  ```text
  ./Actus.toml: error[E1800]: work/wire 1.0.0 must be downloaded, and --offline does not allow it
  ```
- `lock --check` reads no registry with or without the option.

### The cache

A build fetches each archive that the lockfile names and that is missing from
the cache. It computes the `sha256` of the archive before anything else, and an
archive with another checksum is an error that writes nothing.

The cache is shared by every project of the user.

| System | Cache root |
|---|---|
| `ACTUS_HOME` is set | `<ACTUS_HOME>/cache` |
| Windows | `%LOCALAPPDATA%\Actus\cache` |
| Other systems | `~/.actus/cache` |

An entry is the directory
`<cache root>/registry/<registry key>/<owner>/<name>/<version>/`. The registry
key is the host of the registry followed by the first 16 hex digits of the
`sha256` of its base URL. Two registries on one host never share a directory.
A `file://` registry has the host name `local`.

```text
registry/local-21f49e57af21d160/work/wire/1.0.0/marker.toml
registry/local-21f49e57af21d160/work/wire/1.0.0/package/Actus.toml
registry/local-21f49e57af21d160/work/wire/1.0.0/package/src/lib.act
registry/local-21f49e57af21d160/work/wire/1.0.0/package/src/frames/frame.act
```

The extracted package is in `package/`. `marker.toml` records the `sha256` of
the archive and the `sha256` of the extracted files:

```toml
archive = "sha256:3dc7b1b62341912a432237e90c0e18a20d8a987b77bc495d564f9be454a2a0a0"
content = "sha256:017a18662d8fe09fc9b53a8eb5301fd5ea527217a24cd0d871e98aa6f18692d0"
```

Every use verifies the entry again. It is used only when the marker names the
archive of the lockfile and the files hash to the recorded content. The
archive reader refuses anything that is not a plain file with a relative path
(links, devices, `..`, absolute paths, repeated paths), and it extracts into a
temporary directory that is renamed to the entry, so an entry is complete or
absent.

A package that is in the cache and valid is returned without any call to a
transport, not even for `config.json`.

When an entry no longer matches, the build stops and names it. The compiler
does not delete or repair a cache entry:

```text
/work/app2/Actus.toml: error[E1800]: the cache entry of work/wire 1.1.0 is not valid: its files have the checksum `sha256:243f29e9b63e7f531924129380cce1b74aebb5a3e2837f46f8e117543543d104`, but `sha256:325d24a05abd91bd0e347b9fb92bb586ea2b37f7569cc2ee4557d7250f523b46` was recorded; remove the directory `/work/home/cache/registry/local-21f49e57af21d160/work/wire/1.1.0` and run the command again
```

Remove the directory the message names and run the command again. The next run
downloads the archive and verifies it against the lockfile.

An archive over 16 MiB cannot be downloaded in phase 1. That is also the size
limit of every file a registry serves.

### `actus vendor`

```text
actus vendor [dir] [--offline]
```

`actus vendor` copies every archive that `Actus.lock` names to
`<dir>/<owner>/<name>/<version>.tar`. The default `dir` is `vendor`. Each
archive is compared with the checksum of the lockfile before it is written, and
an archive that is already there with the right checksum is kept. The lockfile
must match the manifests.

```text
$ actus vendor
vendored 1 archives into `./vendor` (0 already there)
```

The command adds the table to `Actus.toml` when it is missing. The table names
the directory, relative to the manifest:

```toml
[vendor]
directory = "vendor"
```

While the table names a directory, `actus vendor` refuses another one, and the
default `vendor` counts as another one when the table names, for example,
`v-on`:

```text
./Actus.toml: error[E1800]: the manifest names the vendor directory `v-on`, not `other`
```

A build of a manifest with a `[vendor]` table takes the archives from that
directory and compares each with the lockfile. It contacts no registry. The
archives go into the usual cache, so a machine with an empty cache and no
network builds.

## The effects of a dependency

An effect says that an action reaches outside the participants written at the
call: the file system, the network or the clock take part in it too. The
compiler's closed vocabulary is `blocking`, `clock`, `filesystem`, `network`,
`allocation`, `entropy` and `volatile`. A verb declares its effects with
`meta effect(...)` and its callers must declare them too (see
[`meta effect(...)`](../meta-attributes/effect.md)).

The effect set of a package version is the union of the effects of its public
verbs, external verbs, role methods and `perform` methods, sorted by name.
Publishing writes it into the index line. A dependency that starts to use the
network brings a new participant into your program, so you can limit what a
dependency may do.

```toml
[dependencies]
net = { package = "work/net", version = "^1.0", registry = "work", effects = ["allocation"] }
```

`effects` is an allow-list.

- A dependency without `effects` accepts any effect set.
- An empty list (`effects = []`) allows no effect.
- The list belongs to the manifest that wrote it. A package that a local
  package depends on has the list of that local package.

`actus lock` rejects a version whose effect set is not within the list. It names
the package, the version, the effects that are not allowed, and the path to the
dependency:

```text
./Actus.toml: error[E1800]: `work/net (file:///work/registry) 1.0.0` performs effects that dependency `net` does not allow: network (allowed: allocation); root -> net
```

When the list names the effects, the lock succeeds and records the set of the
index line in the entry (the key is absent when the set is empty):

```toml
[[registry_package]]
package = "work/net"
version = "1.0.0"
source = "registry+file:///work/registry"
checksum = "sha256:cbf53edcb13a687dbe99dd716742edd97304da919032f124b06891873f6adfe4"
effects = ["network"]
```

The index is not trusted for effects. When a build attaches a registry
package, it computes the effect set of the fetched sources and requires it to
equal the recorded set. It also requires the set to be within the list of the
dependency. Both failures stop the build with `E1800`. An index that claims
fewer effects than the package performs (or more) is reported like this:

```text
/work/app4/Actus.toml: error[E1800]: the registry says work/net 1.0.0 performs [], but the package performs [network]
```

A package that performs an effect the list does not name, after the manifest
was changed, is reported like this:

```text
/work/app4/Actus.toml: error[E1800]: work/net 1.0.0 performs effects that dependency `net` does not allow: network
```

## Publishing a library

A published package is a library. Others import it, and a program has nothing
to import. Set `kind = "library"`, and make `src/lib.act` open the modules the
package exports.

```text
actus publish --package <owner>/<name> [--to <registry>] [--no-wait] [path]
actus publish --package <owner>/<name> [--to <registry>] --out <dir> [--offline] [path]
```

`actus publish --package` runs the gates and then either sends the publication
to the registry's service (without `--out`, see
[Publishing with one command](#publishing-with-one-command)) or writes the
files that a pull request to the index repository contains and sends nothing
(with `--out`, see [The output directory](#the-output-directory)). The form
without `--package` is the local registry of the earlier phase and is
unchanged.

- `--to` is a registry base URL (`https://` or `file://`), or the name of an
  entry of `[registries]`. Without it, the default registry is used.
- `--out` is the output directory. Nothing is sent. It may not be inside the
  package, except below `target`.
- `--no-wait` returns once the service accepted the publication, instead of
  waiting for the outcome. It cannot be combined with `--out`.
- `--offline` refuses to send, because publishing needs the network. With
  `--out` it reads only a registry that is a directory, such as a checkout of
  the index repository.
- `minimum_compiler` in `[package]` is the lowest compiler version that builds
  the package. It is written to the index line as `compiler`. Without it the
  line records the version of the compiler that publishes. See
  [Compiler versions](#compiler-versions).

### Signing in

```text
actus login [--registry <name or URL>]
actus logout [--registry <name or URL>]
```

Publishing to a registry's service needs a sign-in, once per machine. `actus
login` asks the service for the client id of its GitHub App and starts the
GitHub device flow. It prints two lines: a code, and the address
`https://github.com/login/device`. Open the address in a browser and enter the
code; `actus login` waits until you confirm it (it asks GitHub again every few
seconds and stops when the code expires, or when you deny it) and then prints
`signed in to <registry> as <login>`.

`actus` sends the GitHub token it received once to the service, which answers
with a registry token of its own. Only the registry token is kept, in
`credentials.toml` of the Actus home directory (`ACTUS_HOME`, otherwise
`~/.actus`). The file is readable by you only and has one table per registry,
keyed by the registry URL, with `token`, `login`, `account_id` and `expires_at`.
The GitHub token is never written. A registry token expires after 90 days; then
`actus publish` asks you to run `actus login` again.

`--registry` is a registry base URL, or a name of `[registries]` in the
`Actus.toml` of the current directory; without it the default registry is used.
A registry whose `config.json` has no `service` field cannot be signed in to.

`actus logout` revokes the registry token at the service and removes it from
`credentials.toml`, then prints `signed out of <registry>`. When the service
cannot be reached, it says so and removes the local entry anyway.

`actus whoami [--registry <name or URL>]` shows whom the stored sign-in belongs
to and until when it is valid, without the network:

```text
magradze (github:42) on https://packages.actus-lang.org, valid until 2027-03-07
```

An expired sign-in prints `expired on <date>` in place of `valid until <date>`.
Without a stored sign-in for the registry the command prints `not signed in to
<registry>` and exits with status 1, so a script can test it. It reads
`credentials.toml` alone and never prints the token.

`curl` sends these requests, as it does for reading a registry. A request and
its token are handed to `curl` on its standard input, so a token is never on a
command line, in the process list or in a file.

### Publishing with one command

```text
$ actus publish --package work/wire
accepted work/wire 1.1.1: publication 7, https://github.com/actus-lang/registry-index/pull/7
published work/wire 1.1.1: https://packages.actus-lang.org/work/wire/1.1.1.tar
```

Without `--out`, `actus publish --package` runs the gates exactly as before and
then sends the publication to the service of the registry (the `service` field
of its `config.json`) with the registry token of `actus login`: the index line
and the provenance record. The archive is not sent, because the registry builds
its own from the commit. The service opens a pull request to the index
repository, the check builds the package again, and the pull request merges
itself when the check passes.

`actus publish` then asks the service every 5 seconds, for at most 20 minutes,
and prints the outcome:

- `published <owner>/<name> <version>: <url>` and exit status 0: the archive
  answers at its download URL.
- `refused <owner>/<name> <version>` followed by one line `<code>: <message>`
  for each finding of the check, and exit status 1.
- `still running (<state>): <url>` and exit status 1, when 20 minutes have
  passed. `<url>` is the pull request; the publication may still finish.

With `--no-wait` the command returns with exit status 0 once the service has
accepted the publication and has printed its number and the address of the pull
request.

The service can also refuse at once, for example when the version is already in
the index or the signed-in account is not the owner. The error carries the
code and the message of the service. A registry without `service` cannot be
published to directly; `actus publish` says so and points to `--out`. Without a
sign-in, or with an expired one, it asks you to run `actus login`.

### From GitHub Actions

A workflow publishes without a stored secret. The step
`actus-lang/registry/actions/publish` asks GitHub for an OpenID Connect token
for the repository the workflow runs in, and sends the publication with it
instead of a registry token. The service accepts the token only when the
repository and its owner are the source binding and the owner account of the
package. The workflow needs the permission `id-token: write`. See the
repository `actus-lang/registry` for the action and its inputs.

### The description

A package may say in one line what it is for:

```toml
[package]
name = "wire"
version = "1.2.0"
kind = "library"
description = "Frames and unframes messages on a byte wire."
repository = "https://github.com/work/wire"
```

`description` is a string of 1 to 200 characters on one line, without control
characters; any other value is `E1800` at the value. The key is optional for
every command, and a package without it can still be published. `actus publish
--package` writes it to the index line as the key `description` when the
manifest has it, and leaves the key out when it does not. The description
belongs to a version; the catalog shows the one of the newest version.

### The repository and the commit

A package that is published to a remote registry names its source in
`Actus.toml`:

```toml
[package]
name = "wire"
version = "1.2.0"
kind = "library"
repository = "https://github.com/work/wire"
```

`repository` is exactly `https://github.com/<account>/<repository>`. The
account has ASCII letters, digits and single hyphens, and at most 39
characters. The repository name has ASCII letters, digits, `.`, `_` and `-`.
There is no trailing `/`, no `.git`, no query and no fragment. The key is
optional for every other command. The directory of the package inside the
repository is not written in the manifest; `actus publish` reads it from git.

The registry builds the package again from the commit that you publish, so the
package has to be in a git repository, and the work tree has to hold the files
that the archive holds. `actus publish --package` runs `git` and refuses when:

- the package is not inside a git work tree, `git` cannot be started, or the
  repository has no commit;
- a file that the archive holds is untracked, ignored by git, or different from
  `HEAD`, staged or not. The error lists the files.

A file that the archive does not hold, such as `notes.txt` at the package root,
may change freely. There is no option to skip these rules. The local
`actus publish` without `--package` does not read git.

### The gates

The gates run in order. The first one that fails stops the publication with
its name and its reason, before anything is written.

| Gate | What it requires |
|---|---|
| `package name` | `--package` is a valid `<owner>/<name>`, neither the owner `actus` nor the names `std` and `core`, and the manifest names the same package. |
| `manifest` | The manifest is read. A git source is refused here (phase 1 has none; every other command reports a `git` key as an unknown field, `E1800`). The key `repository` is required. |
| `package kind` | `kind = "library"`. |
| `path dependency` | No `path` dependency. |
| `source` | The package is in a git work tree with a commit, and every file the archive holds is committed and unchanged. |
| `registry` | `config.json`, the index file of the package and `owners/<owner>` can be read. |
| `version` | The version is not published yet. A published version is never changed. |
| `look-alike name` | The name is not equal, without `_`, to another name of the owner. |
| `output` | `--out` is not inside the package. |
| `check --strict` | `actus check --strict` passes from `src/lib.act`. It includes the documentation rule `E1840` and the source-limit and structure findings. |
| `test --strict` | `actus test --strict` passes. |
| `interface` | The version step is large enough for the changes (see below). |

The gates `package kind` and `source` run before the registry is read. `actus conformance`
scans the repository of the compiler and is not a gate.

For example, a manifest that names the wrong version fails at `version`:

```text
error: publication refused at the gate `version`: work/wire 1.0.0 is already published, and a published version is never changed; raise `version` in Actus.toml
```

### The interface and the version step

A public verb is a promise to every caller about the participants of the call:
which participants take part, in which role, and in which state each one is
after the call. The caller writes the role again at every call site. So a
change of a role in a public signature is a change that every caller has to
write.

The interface of a package version is the set of its public declarations with
their full signatures: names, parameters with their roles and types, return
types, effects, struct and enum shapes, and role methods. The declarations are
the ones that the modules of the package export with `open`. A private
declaration, a body, a document or a constant value is not part of it.

Publishing compares the interface with the highest earlier version of the same
major version. It requires the step that the change needs:

| Change to a public declaration | Required step |
|---|---|
| a role of a parameter changes (any of `erg`, `abs`, `ins`, `dat`) | major |
| a parameter is added, removed, renamed or changes type | major |
| a return type changes; a declaration is removed or renamed | major |
| a struct field or enum variant is added, removed, renamed or changes type | major |
| an effect is added to a public verb | major |
| a new public declaration is added | minor |
| an effect is removed from a public verb | minor |
| no change to the interface | patch |

The first version of a major version has nothing to compare with. Before 1.0.0
the steps shift one place: a change that needs a major step needs a minor
step, and every other change needs a patch.

Types are compared by the declaration they name, not by the way the source
writes them. Spelling the same type another way (`Buffer` and `io::Buffer`, an
alias, or a facade that re-exports it) is no change. A type that names another
declaration, in another module or another package, is a change even when its
name is the same. A type from a dependency also carries the dependency's
compatibility series: `work/codec@1::Header` for codec 1.x, `@0.4` for 0.4.x.
Moving to codec 2 while one of its types is in your public signatures is a
breaking change, because a caller's codec-1 value cannot take part where a
codec-2 one is expected. Moving to codec 1.5, or to codec 2 when none of its
types is public, is not. To see what each name resolves to, publishing loads both
versions with all their dependencies, as a project that imports the package
would: the new version with its `Actus.lock`, the earlier version by resolving
the dependencies of its own `Actus.toml`. When a dependency of the earlier
version cannot be found in the registry, or is not in the cache with
`--offline`, the publication is refused at the gate `interface` and the
message names the dependency.

A role change needs a major version. Take `size` in version 1.0.0 of
`work/wire`:

```actus compiles
struct Frame {
    erg length: Int,
}

"""
Reads the payload size of a frame.

Inputs: `frame` is observed; the caller keeps it unchanged.
Outputs: the number of payload bytes.
Errors: none.
Side effects: none.
"""
open verb size(abs frame: Frame) -> Int {
    return frame.length;
}
```

The caller of this verb keeps its frame. If the next release hands the frame
over, every call site must change, and the caller's frame is moved after the
call:

```actus compiles
struct Frame {
    erg length: Int,
}

"""
Reads the payload size of a frame.

Inputs: `frame` is taken; the caller cannot use it afterwards.
Outputs: the number of payload bytes.
Errors: none.
Side effects: none.
"""
open verb size(dat frame: Frame) -> Int {
    return frame.length;
}
```

Publishing this as 1.1.1 is refused:

```text
$ actus publish --package work/wire --to file:///work/registry --out out
error: publication refused at the gate `interface`: work/wire 1.1.1 changes the interface of 1.1.0 and needs a major step; a breaking change needs a new major version. The changes:
  verb frames::size: parameter `frame` was `abs` and is `dat`
```

Published as 2.0.0, the gate has nothing to compare with and accepts it.

A new public verb needs a minor step:

```text
error: publication refused at the gate `interface`: work/wire 1.0.2 changes the interface of 1.0.0 and needs a minor step; raise the version of work/wire by a minor step or more. The changes:
  verb frames::is_empty: added
```

### The output directory

With `--out <dir>`, nothing is sent. This is the way to publish to a registry
that has no service, and to look at a publication before sending it. When every
gate passes, the command prints the checksums and the index line, and lists the
files it wrote:

```text
$ actus publish --package work/wire --to file:///work/registry --out target/actus-publish/work-wire/1.1.1
prepared work/wire 1.1.1 for the index
archive checksum: sha256:869ff7c262c3735d512798f1b262ed39b8783c900df3fb0eea277ce91fcfaa80
interface hash: sha256:2da86871bf23a09d58c03c1991f7e020b80e70aa342df7725d31965f854c409e
index line: {"compiler":"0.3.0","dependencies":[],"effects":[],"interface":"sha256:2da86871bf23a09d58c03c1991f7e020b80e70aa342df7725d31965f854c409e","name":"work/wire","runtime":"core","sha256":"sha256:869ff7c262c3735d512798f1b262ed39b8783c900df3fb0eea277ce91fcfaa80","version":"1.1.1","yanked":false}
directory: /work/wire/target/actus-publish/work-wire/1.1.1
  index/work/wire
  owners/work
  archives/work/wire/1.1.1.tar
  provenance/work/wire/1.1.1.json
copy these files to the index repository and open a pull request
```

- `index/<owner>/<name>` holds the lines already published, then the new line.
- `owners/<owner>` holds the names of the owner, with this name added.
- The archive is at the path that the `dl` template of the registry names, below
  the base URL of the registry.
- `provenance/<owner>/<name>/<version>.json` records where the version was
  built from: one line of JSON with the keys `commit`, `directory`,
  `repository` and `tag`, in this order, followed by a newline. For example
  `{"commit":"<40 hex digits>","directory":"libs/wire","repository":"https://github.com/work/wire","tag":"libs/wire/v1.1.1"}`.
  `commit` is the commit of `HEAD`. `directory` is the directory of the package
  relative to the root of the work tree, with `/` separators, and is empty at
  the root. The tag is `v<version>` at the root and `<directory>/v<version>`
  below it. The registry trusts the commit, not the tag, because a tag can be
  moved.

The index line has the keys in alphabetical order, so the line is the same each
time. The line records `name`, `version`, `sha256` of the archive, `compiler`,
`runtime` (the `[build] runtime` of the package), `dependencies` (the local
name, the package, the requirement and, when it is not the default, the registry
URL), `effects`, `interface` and `yanked`, which is `false`.

The archive is the deterministic archive of the package: the files are sorted
and the headers are fixed, so publishing the same sources gives the same
archive and the same line. It holds only:

- `Actus.toml`;
- the tree of the source root (`src`, or the `source_root` of the manifest),
  module tests included;
- the files at the package root whose names start with `README` or `LICENSE`.

Everything else is left out: a local `Actus.lock`, `target`, `capsula`, `.git`,
editor files and any other file. A path in the archive has at most 100
characters.

Phase 1 needs no registry server. The source of truth is the index repository.
Its pull request adds the index line, and its CI checks the pull request before
the archive and the index file are served. That repository, its CI and the
hosting are set up separately from the compiler.

### Compiler versions

`minimum_compiler` is the lowest compiler version that builds a package. Two
rules use it.

`actus lock` selects versions without regard to the compiler, so the same
manifests give the same lockfile with every compiler. When a selected version
needs a newer compiler, `actus lock` stops and names the package, the version
and the compiler it needs. It never skips the version silently:

```text
./Actus.toml: error[E1800]: work/net 1.0.0 needs actus >= 9.0.0; this is actus 0.3.0
```

A package whose own `minimum_compiler` is newer than the running compiler is
refused by every command that reads its manifest (`check`, `build`, `run`,
`test`), at the value:

```text
/work/app6/Actus.toml: error[E1800] at 6:20: the package `app` needs actus >= 9.0.0; this is actus 0.3.0
```

## Finding a package

A registry can publish a catalog, `search.json`, next to `config.json`. It
lists every package that has a version that is not yanked, with the
description of its newest version. Two commands read it:

```text
actus search <word>... [--registry <name or URL>]
actus info <owner>/<name> [--registry <name or URL>]
```

`actus search` prints one package per line, the name, the version and the
description, best match first:

```text
work/json 1.0.0  Parses JSON text into a tree.
work/tree 0.3.0  A JSON-like tree.
```

A package matches when every word occurs, without regard to case, in its name
or its description. A package whose name holds more of the words is listed
before one that matches only in its description. Without a match the command
prints `no package of <registry> matches` and exits with status 0.

`actus info` prints the catalog entry of one package, one fact per line: `name`,
`description` (when the package has one), `version` (the newest), `other
versions`, `runtime`, `effects`, `repository` (when it has one) and the line
`add: actus add <owner>/<name>`. A name that the catalog does not hold is an
error.

`--registry` is as for `actus login`: a base URL, or a name of `[registries]`
in the `Actus.toml` of the current directory; without it the default registry
is used. A registry without `search.json` is an error that names the file, and
a catalog of a format version that this compiler does not know is refused.
`--offline` is refused, because the catalog is read from the registry.

The description is text that the package author wrote. The commands show it
as it is, with control characters replaced by spaces, and never act on it. The
catalog is a convenience: `actus add` and `actus lock` never read it, so a
missing or old catalog never changes what a build resolves. The agent server
(`actus mcp`) offers the same two reads as the tools `package_search` and
`package_info`; see [Using Actus with an agent](agent-protocol.md).

## Yanking a version

A published version is never changed or deleted. An owner can still say that a
version should not be chosen any more, because it has a bug or was published
by mistake: the version is yanked.

```text
actus yank <owner>/<name>@<version> [--undo] [--reason <text>] [--registry <name or URL>] [--no-wait]
```

The command needs the sign-in of `actus login` and refuses `--offline`. It
sends the request to the service of the registry, which opens a pull request
that changes the `yanked` flag of that one line of the index. The command
prints `accepted yank of <owner>/<name> <version>` with the address of the pull
request and waits for the outcome as `actus publish` does: `yanked <owner>/<name>
<version>` once the pull request is merged, `refused` with one line per finding
(exit 1), or `still running` with the address after 20 minutes (exit 1).
`--no-wait` returns once the request is accepted.

`--undo` takes a yank back (`unyanked`). `--reason <text>`, at most 500
characters, is written into the body of the pull request for the record and
nowhere else; the index line gets no new key. Only a person signed in with
`actus login` can yank: the owner of the package, or for a package of an
organisation a publisher that the organisation lists. The tools of `actus mcp`
never yank, and a workflow token of trusted publishing cannot. A registry
without a `service` cannot be yanked through the command.

A yanked version is not selected by a new `actus lock` or `actus add`. A
lockfile that names it still builds, and its archive stays where it is.

## The layout of a registry

A registry is a base URL that serves static files. A mirror or an air-gapped
registry is a copy of these files.

```text
config.json
search.json
index/<owner>/<name>
owners/<owner>
<archives, at the path the dl template names>
```

`search.json` is the catalog that `actus search` and `actus info` read (see
[Finding a package](#finding-a-package)); a registry without it works for every
other command.

`config.json` is a JSON object with one required field, `dl`: the download
template of archives. It is an `https://` or `file://` URL that holds `{owner}`,
`{name}` and `{version}`:

```json
{"dl": "https://packages.example.com/archives/{owner}/{name}/{version}.tar"}
```

`index/<owner>/<name>` has one JSON object per line, one for each published
version. A reader skips blank lines. The fields are:

| Field | Meaning |
|---|---|
| `name` | The full name `<owner>/<name>`. Required. |
| `version` | The version. Required. |
| `sha256` | The checksum of the archive, `sha256:` and 64 hex digits. Required. |
| `compiler` | The lowest compiler version that builds the package. Required. |
| `runtime` | `core`, `freestanding` or `std`. Required. |
| `dependencies` | A list of `{name, package, requirement, registry}`. Optional. |
| `description` | One line that says what the package is for (`description` of `[package]`). Optional. |
| `effects` | The effect set of the public interface. Optional. |
| `interface` | The interface hash. Optional. |
| `yanked` | `true` for a version that new resolutions skip. Optional, default `false`. |

A field that this compiler does not know is ignored. An index file holds only
the versions of its own package, and each version once. An error in a line
names the URL of the file and the line number.

`owners/<owner>` lists the package names of one owner, one per line. The
look-alike rule reads it, because a static registry cannot list a directory.

To serve a copy:

1. Copy the files of the registry to the new location.
2. Change `dl` in `config.json` to the URL of the copy. The template is an
   absolute URL, so a copied `config.json` still points to the old location.
3. Name the new base URL in `[registries]` of every manifest that uses it.
   `file://` mirrors work with `--offline`.

For a build that never touches a registry, use [`actus vendor`](#actus-vendor).
It needs neither a mirror nor a network.

## Related pages

- [Project setup](project-setup.md)
- [Check, test, and build](check-test-and-build.md)
- [`Actus.toml`](../compiler/actus-toml.md)
- [Lockfiles](../compiler/lockfiles.md)
- [Modules and imports](../modules/imports.md)
