# ADR-0139: Package Registry

- Date: 2026-12-04
- Scope: remote package sources, version resolution, publishing, the
  compatibility of published interfaces, and the effects a dependency may bring

## Status

Accepted. The design questions were decided by the owner on 2026-12-04 (see
"Decisions taken"). Phase 1 is implemented and tested in the compiler: the
manifest, the index reader, resolution, the cache and the archive reader, the
lockfile, `actus lock`, `actus add`, `actus vendor`, `--offline`, the effect
allow-list, the interface comparison and `actus publish --package`. The draft
rules `[R1]` … `[R17]` below are implemented by the rules with a
`REQ-PKG-<NNNN>` or `REQ-EFF-<NNNN>` identifier (ADR-0131), each cited by tests.
The index repository `actus-lang/registry-index`, its CI and the hosting at
`packages.actus-lang.org` are outside the compiler and are set up separately
(ADR-0142, which amends the publishing workflow and the hosting below);
phase 2 (direct uploads, `actus yank`, `actus login`, package pages and git
sources) is not implemented. The phase 1 limitations are listed in the
subsection "Phase 1 limitations". The user documentation is
[Packages and the registry](../guide/workflow/packages.md).

## Context

ADR-0009 already defines the package as the distribution and dependency
boundary, the `[dependencies]` table of `Actus.toml`, and `Actus.lock` as the
exact, reproducible resolution with content hashes. The compiler has the pieces
of a registry, but only on the local disk:

- `actus publish` builds a deterministic package archive
  (`src/packages/archive.rs`: files sorted, fixed headers) and records its checksum;
- `src/packages/registry/` holds a local registry (`index.toml` and `packages/`), a
  package cache and a `TrustPolicy` that verifies an archive against its
  checksum before it is accepted;
- the lockfile records a dependency source as `path` or `registry`.

What is missing is a registry that other machines can read: a published index,
downloads, version requirements wider than one exact version, a way to publish
without a shared disk, and a page where people find packages. Today one downstream
application is the only Actus project, so nothing breaks if the design starts clean and strict;
it must still be right for projects that come later, including safety-critical
ones that build without network access.

Most of this record is a toolchain decision: it adds no participant, role or
state to an Actus program. Two parts are argued from the role model because
they are about what a verb promises to the participants of a call: the
compatibility of published interfaces ([R12], [R13]) and the effects a
dependency may perform ([R14], [R15]).

## Decision

### Index: static files, one per package

[R1, PKG] A registry is a base URL that serves static files. `config.json` at
the base names the download location of archives. The index has one file per
package at `index/<owner>/<name>`. Each line of the file is one JSON object for
one published version: full name, version, `sha256` of the archive,
dependencies with their requirements, the minimum compiler version, the
runtime profile (`core`, `freestanding` or `std`), the effect set of the public
interface ([R14]), the interface hash ([R12]), and `yanked`.

A names file `owners/<owner>` lists the package names of one owner, one per line
(REQ-PKG-0054).

Reason: a client reads only the files of the packages it resolves, a few
kilobytes each, in parallel, from a content delivery network. There is no index
to clone and no server code on the read path, so reads are fast, cheap to host
and trivial to mirror or copy for a build without network.

- [REQ-PKG-0012] `config.json` at the base URL is a JSON object with one
  required field, `dl`: the download template of archives, an `https://` or
  `file://` URL that holds `{owner}`, `{name}` and `{version}`, for example
  `{"dl": "https://packages.example.com/{owner}/{name}/{version}.tar"}`. A
  `config.json` that is not JSON, has no `dl`, or has a `dl` that is not such a
  template is an error that names the URL of `config.json`.
- [REQ-PKG-0013] The index file of a package is at `index/<owner>/<name>` under
  the base URL. A reader fetches a file through a transport chosen by the
  scheme of the base URL: `file://` reads the file system and `https://` reads
  the network; no other scheme is read. A file the registry does not serve is
  reported as missing, apart from a file that cannot be read.
- [REQ-PKG-0079] An archive is fetched through the transport of the scheme of
  its own URL, not of the registry's base URL: `https://` reads the network
  through `curl` and `file://` reads the file system, so the `dl` template of a
  `file://` registry may name `https://` archives and the reverse; any other
  scheme is refused. The index files (`config.json`, `index/...`, `owners/...`)
  keep the transport of the base URL (REQ-PKG-0013). `--offline` refuses an
  `https://` archive that is not in the cache with the offline message and
  reads no network, whatever the scheme of the registry; the checksum
  verification of REQ-PKG-0025 is unchanged.
- [REQ-PKG-0018] The `https://` transport runs the system `curl` as a child
  process, with the program name `curl` on every platform (`curl.exe` on
  Windows is found on `PATH`). The compiler holds no TLS library: `curl` is
  already needed to install the toolchain, and the integrity of what is read
  comes from the `sha256` of the index line and of the lockfile, not from the
  transport. This transport is the only code of the compiler that reads a
  registry over the network. It runs without a shell, with the arguments
  `--proto =https --tlsv1.2 --silent --show-error --connect-timeout <s>
  --max-time <s> --proto-redir =https --fail --location --max-filesize <cap>
  --write-out "\n%{http_code}" --config -`, reads the URL from standard input and
  writes the answer to standard output, with the HTTP status on a line of its own
  after it. It never runs
  for a URL that does not start with `https://`. Exit status 22 with HTTP
  status 404 or 410 is a missing file; every other failure is reported with
  what `curl` wrote on standard error. When `curl` cannot be started, the error
  says that curl is needed to read the registry over https.
- [REQ-PKG-0014] An index file holds one JSON object per line, one per
  published version, and blank lines are skipped. A line has the fields
  `name` (the full name `<owner>/<name>`), `version` (a version of [R6]),
  `sha256` (the archive checksum, `sha256:<64 hex digits>`), `compiler` (the
  lowest compiler version that builds the package, a version) and `runtime`
  (`core`, `freestanding` or `std`), which are required. The fields
  `dependencies` (a list of `{name, package, requirement, registry}`: the
  local name, the full package name, a requirement of [R6] and, when the
  package is not on the default registry, the `https://` or `file://` base URL
  of its registry), `effects` (names of the effect vocabulary of ADR-0091),
  `interface` (the interface hash, `sha256:<64 hex digits>`) and `yanked` are
  optional and default to none, none, absent and false. The effect set and the
  interface hash are computed by publishing ([R12], [R14]); they are read and
  validated here and may be absent in an index written before that exists. A
  line with a missing required field, a value of the wrong type, a malformed
  version, requirement, name or checksum, or an unknown effect is an error.
- [REQ-PKG-0015] Fields of `config.json` and of an index line that this
  compiler does not know are ignored, so the index can grow without breaking
  older compilers.
- [REQ-PKG-0016] A registry error names the URL of the file and the problem;
  an error in an index line names the line number, counted from 1 in the file
  and counting blank lines.
- [REQ-PKG-0017] An index file holds only versions of its own package, and each
  version once; a line for another package, or a second line for a version, is
  an error that names the line. Versions are returned in file order.

### Archives are immutable

[R2, PKG] A published version is never changed or deleted. Its archive is
served at an immutable URL and is accepted only when its `sha256` equals the
index line and, after resolution, the `Actus.lock` entry. A version can be
**yanked**: a new resolution does not select it, but a lockfile that names it
still builds.

A build and `actus lock --check` never resolve (see [R10]). `actus lock --check`
never reads a registry: it verifies that the lockfile satisfies every
requirement of the manifests and holds one version of each package, so that a
later publish or yank never makes a check fail. A lockfile that names a
yanked version still builds. An explicit `actus lock` that moves away from a
yanked version says so, for example `work/pkg 1.2.0 was yanked; selected 1.2.1`,
by comparing the old and the new lockfile.

### Names belong to an owner

[R3, PKG] A published package has a full name `<owner>/<name>`. `<owner>` is a
GitHub user or organisation, and only that owner may publish under it ([R11]
says how this is proven). `<owner>` follows the rule of a GitHub user name:
lower case ASCII letters, digits and `-`, not starting or ending with `-`, no
two `-` in a row, at most 39 characters. `<name>` is lower case ASCII letters,
digits and `_`, starts with a letter and is at most 64 characters. A name
that equals an existing name of the same owner once every `_` is removed from
both is rejected, so look-alike names cannot be taken. The owner `actus` and the
names `std` and `core` are reserved. A manifest checks the syntax and the
reserved names; the look-alike rule is checked when a package is published:

- [REQ-PKG-0006] A package named in a manifest is `<owner>/<name>`. The owner
  is lower case ASCII letters, digits and `-`; it does not start or end with
  `-`, has no two `-` in a row and has at most 39 characters. The name is lower
  case ASCII letters, digits and `_`, starts with a letter and has at most 64
  characters. A manifest that names a package of another form is rejected.
- [REQ-PKG-0007] A manifest that names the owner `actus` or a package named
  `std` or `core` is rejected.

[R4, PKG] In `Actus.toml` the key of a registry dependency is its local name,
and the local name names the package as a whole, as `std` does: `import wire;`
reaches the library root `lib.act` of the package, and the modules of the
package are `wire::<module>`:

```toml
[dependencies]
wire = { package = "actus-lang/wire", version = "^1.0" }
```

```actus
import wire;                    # the library root: lib.act and the modules it opens
import wire::frames as frames;  # a module of the package
```

Two dependencies with the same `<name>` from different owners can live in one
project under different local names. The owner never appears in Actus source.

- [REQ-PKG-0008] The key of a registry dependency must be a valid module name:
  one identifier that is not a keyword. It is the local name of the package as
  a whole: `import <local>;` reaches the root file `lib.act` of the package
  (ADR-0140), whose `open <module>;` lines export the modules, and a module of
  the package is `<local>::<module>`. The local name is also the identity of the
  package in the build, so packages of two owners with the same `<name>` are
  accepted under two different keys and are imported side by side. (The sentence
  that gave a local (`path`) dependency its own rule, a key that names one module
  of the package, is retired by REQ-PKG-0070 of ADR-0141: the key of a path
  dependency names the package as a whole too.)

### Where dependencies come from

[R5, PKG] A dependency is a registry package (as above), a registry package of
a named registry, or a local package:

```toml
[dependencies]
wire = { package = "actus-lang/wire", version = "^1.0" }
serial = { package = "work/serial", version = "^1.2", registry = "work" }
board = { path = "../board" }

[registries]
work = "https://packages.example.com"
```

The default registry is `https://packages.actus-lang.org`. The lockfile records
the source as `registry+<base URL>` or `path`, with the archive checksum. Git
sources are not part of phase 1 (see [R17]).

- [REQ-PKG-0009] A dependency is a table. It has `package` and `version` (a
  requirement of [R6]), optionally `registry` and `effects`; or it has `path`,
  optionally with `version`. `package` and `path` are mutually exclusive,
  `package` needs `version`, and `registry` and `effects` are only for a
  `package` dependency. A bare version string (`name = "1.0"`) cannot name an
  owner and the key `[package] dependencies` no longer exists: a manifest that
  uses either is rejected with a message that shows the table form.
- [REQ-PKG-0010] `[registries]` maps a name to a base URL that starts with
  `https://` or `file://`. `registry = "<name>"` must name an entry of
  `[registries]`; a dependency without `registry` comes from the default
  registry.
- [REQ-PKG-0011] Every item of `effects` is a name of the closed effect
  vocabulary of ADR-0091. The manifest only validates the names; the effect
  allow-list is enforced by resolution ([R15]).

### Versions and resolution

[R6, PKG] Versions follow semantic versioning 2.0, and a requirement is read
the way semantic versioning tools read it:

- [REQ-PKG-0003] A requirement is `^x.y.z`, `~x.y.z`, `=x.y.z`, or one or more
  comparators `>=`, `>`, `<` and `<=` joined by `, ` (for example
  `>=1.2, <2`). A version written without an operator is a caret requirement,
  so `1.2.3` means `^1.2.3`. The minor and patch numbers may be left out
  (`^1.2`, `~1`). Build metadata (`+...`) is rejected with a message that says
  so.
- [REQ-PKG-0004] A caret requirement allows every version that does not change
  the leftmost non-zero number: `^1.2.3` is `>=1.2.3, <2.0.0`, `^0.3.1` is
  `>=0.3.1, <0.4.0`, and `^0.0.3` is `=0.0.3`. A tilde requirement allows the
  versions of the named minor version: `~1.2.3` is `>=1.2.3, <1.3.0`, and `~1`
  is `>=1.0.0, <2.0.0`.
- [REQ-PKG-0005] Versions are ordered by semantic versioning 2.0: a version
  with a pre-release part is lower than its release (`1.2.3-alpha.1` is lower
  than `1.2.3`), and pre-release parts are compared identifier by identifier,
  numeric identifiers by value, others lexically in ASCII order, a numeric
  identifier lower than an alphanumeric one, and a shorter part lower than a
  longer one that starts with it. A pre-release version is selected only by a
  requirement that names a pre-release of the same `major.minor.patch`.

[R7, PKG] Resolution is **minimal version selection**: for every package, the
selected version is the highest of the minimum versions that the root and the
selected dependencies require, and never a newer version that nobody asked
for. The result depends only on the manifests in the graph, not on what was
published later, so the same manifest resolves to the same graph on every
machine and on every day. Resolution is linear in the size of the graph; there
is no search and no backtracking.

- [REQ-PKG-0019] Resolution starts from the registry dependencies of the root
  manifest and of every local package it reaches through `path`. A local
  package has no registry version; its registry dependencies join the graph,
  and a requirement is reported under the chain of local packages that leads
  to it (`root -> board -> work/wire ^1.0`).
- [REQ-PKG-0020] The minimum of a requirement is the lowest published version
  that satisfies it, with the pre-release rule of REQ-PKG-0005, and is not
  yanked. The selected version of a package is the highest of the minimums
  required by the root and by the selected versions of the packages that
  depend on it. The dependencies of a selected version are the `dependencies`
  of its index line; no archive is read. Selection repeats until no selected
  version changes. A selected version only rises, and a package that no
  selected version reaches is not in the graph. A graph holds each package
  identity, the registry base URL and the full name, once; the same package
  on two registries is two identities.
- [REQ-PKG-0021] After selection every requirement on a package must be
  satisfied by its selected version. When one is not, resolution fails with
  one message that names the package and the path from the root to both
  requirements, for example `root -> work/a 1.0.0 -> work/pkg ^1.2` and
  `root -> work/b 1.0.0 -> work/pkg ^2.0`. A requirement that no non-yanked
  published version satisfies, and a package the registry does not serve, fail
  with a message that names the package and the path to the requirement.
- [REQ-PKG-0022] The versions of a package are read from its index file only,
  once per resolution, and the order in which the index lists them does not
  matter.
- [REQ-PKG-0023] A yanked version is never selected: it is never the minimum of
  a requirement, so a new resolution moves to the next published version that
  satisfies the requirement. That is the only effect of yanking on resolution.
  Resolution takes no lockfile and no earlier result as input; a lockfile is a
  record of its result. The reason is that the selection must be recomputable
  from the manifests and the index alone, so that an auditor can reproduce it.
- [REQ-PKG-0024] The graph is sorted (packages by identity, edges by local
  name), and resolving the same requirements against the same index content
  gives the same graph, whatever the order of the requirements, of the index
  lines and of the reads.

[R8, PKG] `actus lock --upgrade` raises the requirements written in
`Actus.toml` to the newest compatible published versions (`--upgrade <name>`
for one dependency), writes the manifest, then resolves as [R7] says. An
upgrade is therefore always a visible change of the manifest, made on request;
nothing is upgraded by any other command.

[R9, PKG] A build graph holds one version of a package. Types and canonical
declaration identities (ADR-0068, ADR-0108) belong to one package, so two
versions of one package in one program would give two distinct types with one
name. When the requirements cannot meet in one version, `actus lock` fails with
a diagnostic that names both requirement paths.

### What touches the network

[R10, PKG] Only `actus lock` resolves and writes `Actus.lock` (ADR-0009,
unchanged). `check`, `build`, `run` and `test` never resolve: they download
only archives that the lockfile names and that are missing from the cache,
verify each checksum, and never contact the index. With `--offline` no command
contacts the network, and a missing archive is an error that names it. A cached
archive is shared by every project of the user and verified again on each use.
Archives are downloaded through the `https://` transport of [R1]. `actus lock
--check` does not resolve either: it compares the lockfile with the manifests
and the cache, never reads a registry (REQ-PKG-0039) and never changes the
lockfile.

- [REQ-PKG-0025] An archive is named by the registry base URL, the package, the
  version and its `sha256` (from the lockfile). It is downloaded through the
  transport of its registry (REQ-PKG-0013) from the `dl` template of the
  registry's `config.json`, as bytes in memory (an archive over the 16 MiB
  size of one registry file cannot be downloaded in phase 1). Its `sha256` is
  computed before anything else is done with it: a different checksum is an
  error that names the package, the expected and the actual checksum, and
  writes nothing to the cache.
- [REQ-PKG-0026] A cache entry is the directory
  `<cache root>/registry/<registry key>/<owner>/<name>/<version>/`. The registry
  key is the host of the base URL followed by the first 16 hex digits of the
  `sha256` of the base URL (without a trailing `/`), so two registries on one
  host never share a directory. The entry holds the extracted package in
  `package/` and `marker.toml`, which records the `sha256` of the archive and
  the `sha256` of the extracted directories and files as they were written.
- [REQ-PKG-0027] A cache entry is written atomically: the archive is extracted
  into a temporary directory next to the entry and renamed to the entry. When
  the rename fails because another writer published the entry first, the entry
  that is there is verified as in REQ-PKG-0029 and used, so concurrent writers
  end with one valid entry.
- [REQ-PKG-0028] The archive reader accepts only what the deterministic archive
  writer produces: regular files with a relative UTF-8 path of `/`-separated
  components in ustar blocks, ended by zero blocks. It rejects, naming the
  entry, an absolute path, an empty, `.` or `..` component, a backslash or `:`
  in a path, a hard link, a symbolic link, a device, a directory, a named pipe
  or any other entry type, a name that is not UTF-8, a name prefix, a path that
  appears twice (also when it differs only in case) or is a file and the
  directory of another entry, a wrong header checksum, an archive cut short or
  without its end, data after its end, and an archive over the limits of
  entries and content bytes. Nothing is written unless the whole archive is
  valid.
- [REQ-PKG-0029] A cached entry is used only when its marker names the expected
  archive `sha256` and the content `sha256` of its files, computed again, equals
  the one recorded; a link or any other kind of file in the entry is a
  mismatch. A mismatch is an error that names the entry and tells the user to
  remove its directory; nothing is deleted or repaired by the compiler.
- [REQ-PKG-0030] With `--offline` the fetch layer calls no transport: a package
  that is not in the cache is an error that names the package and the entry.
- [REQ-PKG-0031] The default cache root is `<ACTUS_HOME>/cache`, as the
  installer's `ACTUS_HOME` names the toolchain directory; without it
  `%LOCALAPPDATA%\Actus\cache` on Windows and `~/.actus/cache` elsewhere. The
  fetch layer takes the root as a parameter and does not read the environment.
- [REQ-PKG-0032] A package that is in the cache and valid is returned with no
  call to any transport, not even for `config.json`.
- [REQ-PKG-0034] `actus lock` resolves the registry requirements of the manifest
  and of its local packages with the resolver of [R7], reads the indexes
  through the transport of each registry, and writes the result as the
  `[[registry_package]]` entries of ADR-0009 (REQ-PKG-0033). It is the only
  command that writes them. A manifest without registry dependencies gives the
  lockfile it gave before: byte for byte.
- [REQ-PKG-0035] `check`, `build`, `run` and `test` read the registry entries of
  `Actus.lock`, fetch each archive that is not in the cache (REQ-PKG-0025,
  REQ-PKG-0029) and give the source root of each package to the dependency
  graph as the root of the package named by the local name (REQ-PKG-0008), so
  `import <local name>;` reaches its library root and `<local name>::<module>`
  its modules. The dependencies of a registry package are the
  edges of its lock entry; they are never resolved again and the manifest in
  its archive does not decide them. The cache root is `ACTUS_HOME` or the home
  directory (REQ-PKG-0031), read when the project is loaded.
Layering of the implementation: the types a manifest and a registry share (the
package name, versions, requirements and the runtime profile) are in
`packages::identity`, which depends on neither; `packages::registry` (index, resolution,
fetch and the registry context) depends on `packages::identity` only; and
`configuration` (manifests, `Actus.lock`, project loading) uses `packages::registry`.
The dependency is one way, and `tests/architecture_conformance.rs` checks it.
Project loading takes a load policy: what to do about a missing lockfile and a
registry context (the cache root, read from `ACTUS_HOME` or the home directory,
and the offline flag). The command line creates the context where it reads the
environment, and the language server and the agent server do the same at their
start; the commands that build download the archives the cache lacks, and the
language server and the agent server use the cache only and download nothing
and write nothing. A library caller that passes no policy gets a context
without a cache, which downloads nothing and finds no cached package.

- [REQ-PKG-0036] There is one way to write a lockfile with registry packages:
  `actus lock` resolves them. A lockfile that has no `[[registry_package]]`
  entry for the registry dependencies of its manifests is rejected with
  `E1800`, which names the first dependency and says to run `actus lock`; the
  library functions that write a lockfile without a registry
  (`ActusLock::generate_from_manifest` and `sync`) refuse a manifest that has a
  registry dependency.
- [REQ-PKG-0037] A lockfile is checked against the manifests without reading a
  registry: the runtime, the source limits and the local packages must be as
  the manifests give them; every registry requirement of the manifests must be
  met by the version of its entry; every edge must be met by the version of the
  entry it points at; and every entry must be reached from a requirement.
  Otherwise it is out of date (`E1800`).
- [REQ-PKG-0038] The import names of a build are one namespace: one local name
  means one package in the whole graph, whether the name is a key of the root
  manifest, of a local package or an edge of a registry package. A local name
  that names two packages is an error that names both packages and the path
  from the root to each, for example `the local name `wire` names two
  packages: work/wire 1.0.0 (root -> wire) and home/wire 2.0.0 (root ->
  work/a 1.0.0 -> wire)`. This is a limit of phase 1; scoping names per package
  is a language change and has its own ADR (ADR-0141).
`actus vendor` copies every archive the lockfile names into the project, and a
build reads them from there without network. A registry mirror is a copy of the
static files, so `[registries]` can point at an internal mirror.
- [REQ-PKG-0039] `actus lock --check` never resolves and never reads a registry.
  It verifies that the lockfile satisfies every requirement of the manifests,
  holds one version of each package, has every entry reached from a
  requirement, has the shapes and the order of REQ-PKG-0033, and has the
  runtime, the source limits and the local packages the manifests give
  (REQ-PKG-0037). A version published or yanked after the lockfile was written
  cannot make it fail.
- [REQ-PKG-0040] `actus lock --check` also compares the cache with the lockfile:
  for each registry package that has a cache entry, the checksum of the archive
  the entry was made from (its marker) must equal the checksum of the
  lockfile, and the extracted files must still have the content checksum
  recorded when they were written, which is the check a build makes before it
  uses an entry (REQ-PKG-0029). A package that is not cached is not an error.
- [REQ-PKG-0041] `actus lock --upgrade [<local name>]` raises the requirements of
  the registry dependencies of `Actus.toml` (all of them, or the one named) to
  the newest published version that is not yanked, not a pre-release and has
  the major of the requirement (for major 0, the major and minor). A `^` or `~`
  requirement, or one without an operator, keeps its operator and gets the new
  minimum; an exact `=` requirement, a range and a requirement that names a
  pre-release are left as they are, and the command says so for each
  dependency. Only the changed values of `Actus.toml` change: the file is edited
  at the byte ranges of those values, so comments, order and layout stay. Then
  the lockfile is resolved; when that fails the manifest is written back as it
  was.
- [REQ-PKG-0042] `actus add <owner>/<name>[@<requirement>] [--as <local name>]
  [--registry <name>]` adds `<local name> = { package = "<owner>/<name>",
  version = "<requirement>" }` (with `registry = "<name>"` when given) to the
  `[dependencies]` table of `Actus.toml`, creating the table when it is missing,
  and resolves the lockfile. Without `@<requirement>` the requirement is `^` and
  the newest version that is published, not yanked and not a pre-release. The
  local name is the name of the package unless `--as` gives one, and must be a
  module name. A key the manifest already uses is an error, and when the
  lockfile cannot be resolved the manifest is written back as it was.
- [REQ-PKG-0043] `actus vendor [dir]` (default `vendor`) copies the archive of
  every registry package of the lockfile to `<dir>/<owner>/<name>/<version>.tar`,
  each compared with the checksum of the lockfile before it is written, through
  a temporary file; an archive that is already there with the right checksum
  is kept. It needs the lockfile to match the manifests.
- [REQ-PKG-0044] The vendor directory is named in the manifest, explicitly:
  `[vendor]` with `directory = "<dir>"`, relative to the manifest. `actus
  vendor` adds the table when it is missing and refuses another directory. A
  build of a manifest with a `[vendor]` table takes the archives from there,
  compares each with the checksum of the lockfile, and contacts no registry. The
  archives are extracted into the usual cache, so a machine with an empty cache
  and no network builds.
- [REQ-PKG-0045] `--offline` on `check`, `build`, `run`, `test`, `lock`, `add` and
  `vendor` forbids the network. A build downloads no archive (REQ-PKG-0030);
  `lock`, `add` and `vendor` read only registries that are files (`file://`)
  and report any other registry as not readable offline. `lock --check` reads
  no registry whatever the option.
- [REQ-PKG-0046] An explicit `actus lock` compares the old lockfile with the new
  one. For each package whose old version was yanked and is not the selected one
  it prints `<owner>/<name> <old> was yanked; selected <new>`.

### Publishing

[R11, PKG] `actus publish` to a remote registry runs the gates a package must
pass before it is offered to others: `actus check --strict` (which includes the
documentation rule of E1840), `actus test --strict`, the interface check of
[R13], and the rule of [R17] on git sources. It then builds the
deterministic archive and computes its checksum, interface hash and effect set.

- [REQ-PKG-0051] `actus publish --package <owner>/<name> [--to <registry>] [--out
  <dir>] [--offline] [path]` prepares a publication to a remote registry; the
  form without `--package` is the local registry of the earlier phase and is
  unchanged. `--to` is a base URL (`https://` or `file://`) or a name of
  `[registries]` in the manifest, the default registry without it; `--out`
  may not be inside the package except below `target`, and with it nothing is
  uploaded.
  Without `--out` the command publishes through the service of the registry
  (ADR-0143, REQ-CLI-0018); there is no default output directory.
  The directory it writes is what the pull request to the index repository
  contains: `index/<owner>/<name>` (the lines already published, then the new
  one), `owners/<owner>` (the names of the owner, with this name), the
  archive at the path the registry's `dl` template names, below the registry's
  base URL, and `provenance/<owner>/<name>/<version>.json`, the record of the
  commit it was built from (ADR-0142, REQ-PKG-0077). The registry is read
  through the transports of [R1]; with `--offline` only a registry that is a directory (a checkout of the index
  repository) is read.
- [REQ-PKG-0052] The gates run in order and the first one that fails stops the
  publication with its name and its reason, before anything is written. The
  gates are, in this order: `package name` (the name of `--package`), `manifest`
  (the manifest is read; a git source is refused here, and the key `repository`
  is required, REQ-PKG-0074), `package kind` (REQ-PKG-0062), `path dependency`,
  `source` (the package is in a git work tree and the files the archive holds
  are committed, REQ-PKG-0075, REQ-PKG-0076), `registry` (the index and the
  names file are read), `version`, `look-alike name`, `output` (the directory is not inside
  the package), `check --strict`, `test --strict`, `interface`, and `archive`. `check --strict` carries
  the documentation rule (E1840) and the source-limit and structure findings of
  a package, so it is the conformance gate of a package; `actus conformance`
  scans the compiler's own repository and is not a gate. A published package is
  a library (REQ-PKG-0062), so both gates run without a file argument and
  start from its root file `src/lib.act` (REQ-PKG-0060, ADR-0140).
- [REQ-PKG-0053] The package version must not be published yet. The manifest of a
  published package names no local (`path`) dependency, which no one else can
  resolve, and no git source. Phase 1 has no git source ([R17]), so `actus
  check`, `build` and every other command reject a `git` key of a dependency as
  an unknown field of the manifest (`E1800`), and `actus publish` reads the
  manifest first and refuses it at the gate `manifest` with its own reason: the
  dependency "is a git source, and a published package depends on registry
  packages only".
- [REQ-PKG-0054] The look-alike rule of [R3] reads the names of the owner from the
  names file `owners/<owner>` of the index: one package name per line, read
  through the same transports as the index files (a static https registry cannot
  list a directory). A name that equals another name of the owner once every
  `_` is removed from both is refused; the name of the package itself is not a
  look-alike of itself. The names file is maintained by the index repository and
  the publication adds the name to it.
- [REQ-PKG-0055] The interface check of [R13] runs on the highest earlier version of
  the same major that is not yanked: its archive is fetched through the cache
  and verified, its interface read, and the changes to the new interface listed.
  A release whose step is smaller than the step the changes need (with the
  shift before 1.0.0) is refused with the list. The first version of a major has
  nothing to compare with, and a breaking change within a major is refused.
- [REQ-PKG-0056] The index line records `name`, `version`, `sha256` of the
  archive, `compiler` (the version of the publishing compiler, or the
  `[package] minimum_compiler` of the manifest), `runtime` (the `[build]
  runtime`), `dependencies` (local name, package, requirement and, when it is
  not the default, the registry URL), `effects` (REQ-EFF-0001), `interface`
  (REQ-PKG-0048) and `yanked`, which is false. The keys are written in
  alphabetical order, so the line is the same each time.
- [REQ-PKG-0057] The archive is the deterministic archive of the package, so
  publishing the same sources again gives the same archive and the same line;
  the output directory may not be inside the package, where its files would be
  archived.
- [REQ-PKG-0067] The archive of a package, for the local registry and for a
  remote one, holds `Actus.toml`, the tree of the source root (`src`, or the
  `source_root` of the manifest), module tests included, and the files at the
  package root whose names start with `README` or `LICENSE`. Everything else is
  left out: a local `Actus.lock`, `target`, `capsula`, `.git`, editor files and
  any other file. The files are sorted by path, so the archive is deterministic.
- [REQ-PKG-0068] `actus lock` selects versions without regard to the compiler,
  so the same manifests give the same lockfile with every compiler. When a
  selected version has an index `compiler` newer than the running compiler,
  `actus lock` fails and names the package, the version and the compiler it
  needs, for example `work/x 1.3.0 needs actus >= 0.5.0; this is actus 0.4.0`.
  A version is never skipped silently.
- [REQ-PKG-0069] A package whose own `[package] minimum_compiler` is newer than
  the running compiler is refused by every command that reads its manifest
  (`check`, `build`, `run`, `test`) with `E1800` at the value: `the package
  `<name>` needs actus >= <version>; this is actus <running>`.
- [REQ-PKG-0058] `std`, `core` and the owner `actus` are never published
  (REQ-PKG-0006, REQ-PKG-0007 apply at publication, where they are the gate
  `package name`): `std` stays part of the toolchain ([R16]).

Phase 1 needs no registry server. The source of truth is the GitHub repository
`actus-lang/registry-index`: publishing is a pull request that adds the index
line. Its CI checks that the pull request comes from the owner of the name,
rebuilds the archive from the tagged source, checks that it is byte-identical,
runs the gates again, and after the merge uploads the archive and the index file
to the registry storage. The history of that repository is the audit record of
who published what and when. Phase 2 adds direct uploads authenticated with the
CI provider's OpenID Connect token ("trusted publishing"), which proves the
owner without a stored token; a personal token (`actus login`) is the fallback.
ADR-0142 amends this workflow: the pull request carries no archive, the
registry builds every archive itself from the recorded commit, and the CI code
lives in a separate repository, `actus-lang/registry`.

### Interface compatibility follows the roles (argued from the model)

A public verb is a promise to every caller about the participants of the call:
which participants take part, in which role, and in which state each one is
after the call. The caller writes that role again at every call site
(`archive(log: dat log)`), the way a case ending marks a noun. So a change of a
role in a public signature is a change the caller has to write: every call
site that names the old role stops compiling, whatever the direction of the
change. Moving a parameter from `abs` to `dat` also changes the state of the
caller's participant after the call (active becomes moved), and from `ins` to
`dat` it stops coming back.

[R12, PKG] The interface of a package version is the set of its public
declarations with their full signatures: names, parameters with their roles
and types, return types, effects, struct and enum shapes, and role methods. Its
hash is part of the index line.

- [REQ-PKG-0047] The interface of a package is read from the declarations its
  modules export, as the module layer decides what is exported (the
  declarations marked `open` in a facade and in the siblings it opens). A
  module is a directory with its facade, or a source file at the source root
  other than `main.act`. Every exported verb, external verb, struct, pack,
  enum, role, `perform`, serialize and constant is part of it, with its full
  signature; a private declaration is not.
- [REQ-PKG-0048] The interface has a canonical text: the line `actus-interface 2`
  and one line for each declaration, sorted by kind, module and name, written
  in Actus vocabulary (`verb wire::archive(dat log: builtin::Buffer) ->
  builtin::Int effects(filesystem)`: roles by name, every type that names a
  declaration by its canonical identity (ADR-0108) in path form, with its type
  arguments in the same form (`builtin::Result[builtin::Int, app::Error]`),
  the role of a reference type and `abs` in front of a borrowed return type as
  before, generic parameters by their declared name, effects sorted). The
  identity is the one the compilation plan gives the declaration: the
  package, the module of the package whose facade exports it, and the name.
  The package is `builtin` for a compiler type, `std` for the standard
  library, the identity namespace of the package's manifest for its own
  declarations, and `<owner>/<name>` for a registry dependency, written with
  the compatibility series of its resolved version (REQ-PKG-0086:
  `work/codec@1::Header`); the key a
  build gave a dependency, an alias, an import path and an open re-export are
  no part of it. A `perform` is named by the identities of its role and its
  target (`perform app::wire::Show for app::wire::Log`), without the module
  that exports it. The interface is always read from the package's manifest,
  so its own declarations are named by its package name. The types are read from the compilation plans of the package with every
  dependency resolved, the way a project that imports the package loads it;
  a type that resolves to no declaration stops the reading. Its hash is the
  `sha256` of that text, `sha256:<64 hex digits>`. Neither the order of the
  declarations in the sources, nor the files they are in, nor bodies,
  documents, constant values, private declarations nor the spelling of a type
  change the text. (Changed 2026-12-08; the text was `actus-interface 1` with
  types as written. An index line keeps the hash it was published with: the
  hash is recorded and never verified on read.)

[R13, PKG] Publishing compares the interface with the highest earlier version
of the same major version and requires the version step the change needs. It
is a gate from the first release of the registry:

| Change to a public declaration | Required step |
| --- | --- |
| a role of a parameter changes (any of `erg`, `abs`, `ins`, `dat`) | major |
| a parameter is added, removed, renamed or changes type | major |
| a return type changes; a declaration is removed or renamed | major |
| a struct field or enum variant is removed, renamed or changes type | major |
| an effect is added to a public verb ([R14]) | major |
| a new public declaration is added | minor |
| an effect is removed from a public verb | minor |
| no change to the interface | patch |

Before 1.0.0 the steps shift one place (minor for breaking, patch otherwise),
as semantic versioning allows. A release whose step is smaller than the change
requires is rejected with the list of changes.

- [REQ-PKG-0049] The comparison of two interfaces lists the changes, each with
  the declaration it is in, and the step of the table above. A declaration
  that is added is minor, one that is removed or renamed is major (a rename is
  a removal and an addition). In a verb or a role method, a parameter that
  changes its role (any change among `erg`, `abs`, `ins` and `dat`), is added,
  removed, renamed or retyped, a return type or its access that changes, and a
  change of the generic parameters are major; an effect added is major and an
  effect removed is minor. Any change of a struct, pack or enum (a field or a
  variant added, removed, renamed or retyped), of the type of a constant and of
  the methods of a role or of a `perform` is major: adding a field or a
  variant also breaks the code that builds the value or matches every
  variant. The step of a whole change is the highest step of its changes, and
  patch when there is none.

Types are compared by their canonical declaration identity (ADR-0108), not as
they are written: spelling the same declaration another way (`Buffer` and
`io::Buffer`) is no change, and a type that resolves to another declaration
is. The argument and the rules of the resolution are in the section
"2026-12-08: interfaces compare canonical identities".
- [REQ-PKG-0050] Before 1.0.0 the steps shift one place: a change that needs a
  major step needs a minor step, and every other change a patch. A release is
  a patch, minor or major step by the numbers of its version, and it is
  accepted when its step is not smaller than the step the change requires.

### The effects a dependency may bring (argued from the model)

Effects (ADR-0091: `blocking`, `clock`, `filesystem`, `network`, `allocation`,
`entropy`, `volatile`) are part of a verb's signature and propagate to its callers. An
effect means that the action reaches outside the participants written at the
call: the file system, the network or the clock take part in it too. A
dependency that starts to use the network brings a new participant into the
consumer's program that the consumer never wrote.

[R14, EFF] The effect set of a package version is the union of the effects of
its public verbs, as the compiler checks them; it is part of the index line and
is shown on the package page.

- [REQ-EFF-0001] The effect set of an interface is the union of the effects
  declared by its public verbs, external verbs and role and `perform` methods
  (`meta effect(..)`), sorted by name. The compiler requires a declaration to
  carry every effect of the verbs it calls (ADR-0091), so the declared set is
  the checked one for a package that checks.

[R15, EFF] A dependency may carry an allow-list:

```toml
[dependencies]
wire = { package = "actus-lang/wire", version = "^1.0", effects = ["allocation"] }
```

Resolution rejects a version whose effect set is not a subset of the list, and
names the effects that are not allowed. Without `effects` any effect set is
accepted. The rule is enforced from the first release of the registry.

- [REQ-EFF-0002] Resolution rejects a selected version of a dependency with an
  `effects` list when its index line names an effect that is not in the list
  (an empty list allows no effect), and says which package and version, which
  effects are not allowed and the path to the dependency. A dependency
  without an `effects` key allows every effect. The list belongs to the
  dependency of the manifest that wrote it, so a package that a local package
  depends on has the list of that local package's manifest.
- [REQ-EFF-0003] The index is not trusted for the effects. The lockfile records the
  effect set of the index line in the `[[registry_package]]` entry (`effects`,
  absent when empty). When a build attaches a registry package it computes the
  effect set of the fetched sources (REQ-EFF-0001) and requires it to equal the
  recorded set: a difference is an error that says "the registry says <package>
  <version> performs [..], but the package performs [..]". It also requires
  the computed set to be within the `effects` list of the dependency.

### The standard library

[R16, PKG] `std` stays part of the toolchain (ADR-0050) and is never resolved
from a registry.

### Git sources, later and narrow

[R17, PKG] Phase 1 has no git sources: local work uses `path`. When git
sources are added, a git dependency names a full commit hash (never a branch or
a tag), is allowed only in the root project, and is recorded in the lockfile
with the commit and a content hash. `actus publish` rejects a package that has
a git dependency, so everything in the registry stands on immutable, hashed
archives.

### Phase 1 limitations

- (Closed by ADR-0141, REQ-PKG-0070.) The local name of a path dependency named a
  module of the path package, while a registry dependency's local name names the
  package as a whole; both name the package as a whole now.
- Type names are still one namespace in a build (`E1110`), so two packages that
  declare a struct, enum, pack or role of the same name cannot be used in one
  program yet. Verbs and constants of the same name coexist and are used
  qualified (ADR-0141, step 2, done); package-qualified types follow in its type
  step (step 3).

### Commands

`actus add <owner>/<name>[@<requirement>] [--as <local name>]` writes the
dependency to `Actus.toml` and runs `actus lock`. `actus lock [--upgrade
[<name>]]`, `actus publish`, `actus vendor`, and in phase 2 `actus yank` and
`actus login`. Each command gets its own section in the command-line reference
when it is implemented.

### Hosting

The registry is served at `packages.actus-lang.org` from Cloudflare R2 (index
files and archives; R2 has no charge for downloads) behind Cloudflare's network,
where the website already runs. The index repository on GitHub is the source of
truth and can rebuild the storage. Archives may also be attached to a GitHub
release of the index repository as a second copy. (Amended by ADR-0142: there is no
GitHub release copy; the upload is built for a second, independent store that
is added later.)

### Phases

1. The index format, owner-scoped names with local names, requirements and
   minimal version selection with `--upgrade`, downloads with checksum
   verification and the shared cache, `--offline`, `actus add`, `actus vendor`,
   publishing by pull request to the index repository, and the gates of [R11],
   including the interface check [R13] and the effect allow-list [R15].
2. Direct uploads with trusted publishing, `actus yank`, `actus login`, the
   package pages on the website (description, versions, documentation of the
   public verbs with their role signatures, effect set), and git sources under
   [R17].

## Decisions taken (2026-12-04)

1. Names carry an owner (`<owner>/<name>`), and the program imports the local
   name chosen in `Actus.toml` ([R3], [R4]).
2. Minimal version selection is the only resolution strategy; upgrades are
   explicit with `actus lock --upgrade` ([R7], [R8]).
3. The interface check and the effect allow-list are gates from the first
   release, while the registry is empty and no published package can break
   ([R13], [R15]).
4. No git sources in phase 1; later only a pinned commit in the root project,
   and never in a published package ([R17]).
5. The registry is `packages.actus-lang.org` on Cloudflare R2, with
   `actus-lang/registry-index` on GitHub as the source of truth.
6. Registry rules use a new area `PKG`; the effect rules [R14] and [R15] use
   `EFF`.

## 2026-12-08: interfaces compare canonical identities

Until this date the interface wrote every type as the package's source spells
it, so `Buffer` and `io::Buffer` for one declaration were a change that needed
a major step. The owner decided that the interface compares canonical
declaration identities, resolved in full, the way a consumer builds the
package.

**The argument from the model.** The interface lists, for each public action,
its participants with their roles and their types. A participant's type is the
declaration its name resolves to, not the path the source writes to reach it:
an import path, an alias, an opened module or a re-export of a facade are ways
of naming, and the caller's participant is the same value of the same
declaration whichever way the verb names it. So two spellings of one
declaration are one participant type, and the caller writes nothing new and
finds its participant in the same state after the call: no change. A type that
resolves to another declaration, in another module or another package, is
another participant type even when its name is the same: the caller's value
of the old declaration no longer takes part, which is a major change, as
before. The roles are untouched by this decision: a role is still written in
front of each parameter and compared by name.

**What a consumer would see.** The identity of a type depends on what its
name resolves to, so the reading needs the dependencies of the version it
reads, exactly those a consumer of that version would build with. A partial
or local resolution could resolve a name to nothing or to another declaration,
and the comparison would be wrong in either direction; comparing spellings
again when the resolution fails would hide the failure. So there is no
fallback.

- [REQ-PKG-0084] The earlier version that the interface check reads is
  resolved from the `Actus.toml` of its archive: the archive holds no
  lockfile (REQ-PKG-0067), so its registry dependencies are resolved at
  publication by the same resolver as `actus lock` (minimal version
  selection) and fetched through the same `sha256`-verified cache as a build;
  nothing is written next to the cached archive. With `--offline` only a
  registry that is a directory is read and only cached archives are used, and
  anything else fails with the offline message.
- [REQ-PKG-0085] Both interfaces of the check are read with every dependency
  resolved: the new version with the lockfile and the cache that the gate
  `check --strict` has just built with (nothing is resolved or downloaded
  again), the earlier version by REQ-PKG-0084. When a version, one of its
  dependencies or one of its modules cannot be fetched, resolved or loaded,
  the publication is refused at the gate `interface` with the package and the
  version, and with the dependency when the failure is one; it never falls
  back to comparing types as written.

**The dependency's series is part of the participant type.** Two builds of
one dependency in different compatibility series are different packages to a
caller: a caret requirement never moves a build from codec 1 to codec 2, so a
caller that holds a codec-1 `Header` cannot hand it over to a verb whose
participant is a codec-2 `Header`, even when the declaration has the same name
and the same module. A version inside the series is compatible by the rule of
[R6], so the caller's participant still fits. A series change of a dependency
whose types appear in no public signature changes no participant.

- [REQ-PKG-0086] A type that comes from a dependency is written with the
  compatibility series of the dependency version resolved for the build being
  read: `<package>@<series>::<module>::<name>`, where the series is what a
  caret requirement on that version keeps (REQ-PKG-0004): the major from
  1.0.0 on (`work/codec@1::Header`), `major.minor` for 0.x (`@0.4`) and the
  whole version for 0.0.x (`@0.0.3`). The version is the one the lockfile
  names for the new version, the one the fresh resolution of REQ-PKG-0084
  selects for the earlier version, and the manifest version of a path
  dependency. `builtin`, `std` and the package's own types have no series. A
  type of a dependency whose version is not known stops the reading. So a
  release that moves a dependency to another series while a type of it is in
  the interface is a major change; a move inside one series, and a series
  change of a dependency whose types are not in the interface, are no change.

Loading a project reads the effect set of each registry dependency
(REQ-EFF-0003). An effect is declared by name and does not depend on what a
type resolves to, so that read stays a parse of the exported declarations,
without a compilation plan and without the network: `actus lock`, `build`
and `check` need nothing new.

## Consequences

- A build with a lockfile and a filled cache never touches the network; the
  registry adds no time to it. A new dependency costs a few small index reads.
  The cost of a first build is compiling the dependencies, which the unit cache
  of ADR-0009 pays once per compiler, target and profile.
- A resolution cannot change because someone published a new version, which
  suits reproducible and qualified builds.
- A consumer sees, before adding a package, which effects it brings, and a
  library author cannot ship a role change or a new effect as a patch.
- Hosting is static files and archive storage; the only server code before
  phase 2 is the CI of the index repository.

## Alternatives considered

- **Flat names.** The first to arrive takes the general names, and who may
  publish needs a separate permission system. Rejected for [R3].
- **One index cloned with git.** Every client downloads the history of every
  package; this was the slowest part of registries that used it. Rejected for
  [R1].
- **A resolver that searches for the newest compatible versions.** It can pick
  different graphs on different days and can take long on conflicts. Rejected
  for [R7].
- **Several versions of one package in one program.** Conflicts with one type
  identity per declaration (ADR-0068, ADR-0108). Rejected for [R9].
- **Reporting the interface and effect checks first and enforcing them later.**
  Tightening a rule after packages are published breaks them; while the
  registry is empty the strict rule costs nothing. Rejected for [R13], [R15].
- **Dependencies on a git branch or tag.** Neither is immutable. Rejected for
  [R17].
