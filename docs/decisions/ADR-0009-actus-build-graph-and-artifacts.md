# ADR-0009: Actus Build Graph and Generated Artifacts

- Status: Accepted
- Date: 2026-09-22
- Scope: Actus dependency resolution, unit builds, caching, and artifacts

Implementation status: The P0/P1 artifact boundary is implemented. Builds
select targets from Actus configuration, place generated files under
`capsula/`, emit `.actmeta` with the target specification hash, and invalidate
stale artifacts when the target contract changes. Full lockfile resolution,
multi-unit graph reuse, and package caching remain Phase 15 scope.

## Context

Actus needs a deterministic build graph for packages, units, and modules. It
must resolve dependencies reproducibly, reject incompatible precompiled units,
and keep generated artifacts separate from source files.

The word `target` is reserved for a compilation target: architecture, ISA,
environment, ABI, and related platform requirements. Generated build files
must use a different directory name.

## Decision

Actus models builds through three levels:

```text
package
└── unit
    └── module
```

- A package is the distribution and dependency boundary.
- A unit is the independently compiled component.
- A module is the source namespace within a unit.

The package manifest declares build intent. The lockfile records the exact
resolved graph. Unit metadata validates compatibility. The cache reuses only
exactly matching inputs. Cyclic dependencies are rejected.

## Dependency Declaration

Package dependencies are declared in `Actus.toml`:

```toml
[package]
name = "sensor_app"
version = "0.1.0"

[dependencies]
hal = { package = "owner/hal", version = "0.3.0" }
serial = { package = "owner/serial", version = "1.2.0", registry = "work" }

[registries]
work = "https://packages.example.com"
```

When a package contains multiple independently compiled units, unit-level
dependencies may be declared explicitly:

```toml
[[unit]]
name = "app"
kind = "executable"
root = "units/app.act"
dependencies = ["hal", "serial"]
```

The manifest is the authoritative source for declared dependencies and units.

## Dependency Resolution

Actus resolves:

- package versions and sources;
- required units;
- target and operating profile;
- unit interface compatibility;
- transitive dependencies.

Package and unit dependency cycles are invalid:

```text
package A -> package B -> package A
unit A -> unit B -> unit A
```

Cycle diagnostics must be deterministic and identify the complete cycle.

## Lockfile

`Actus.lock` records the exact dependency solution, including:

- resolved package versions;
- package sources and content hashes;
- the resolved dependency graph;
- selected units;
- compiler and toolchain identity;
- compilation target and profile;
- relevant ABI metadata.

`Actus.toml` expresses version and configuration requirements. `Actus.lock`
records the exact reproducible resolution used for a build.

### Lockfile version and checksums

[REQ-PKG-0001] Every checksum that `Actus.lock` records (the content of a
dependency, the std runtime) and every checksum of a package archive record
(the local registry index, its `TrustPolicy`, the output of `actus publish`)
is a sha256 digest, written as `sha256:` followed by 64 lower-case hexadecimal
digits. A checksum of any other form, or an archive whose bytes do not have
the recorded checksum, is rejected. The earlier 64-bit FNV-1a value detected
change but was not an integrity check, so it is not used for any checksum that
is written to `Actus.lock` or to a package record.

[REQ-PKG-0002] The lockfile version is `4`. A lockfile with any other
`lockfile_version` is out of date, whatever else it holds: the compiler reports
`E1800` on `Actus.lock` with the version it found (`Actus.lock is out of date:
it has lockfile version 3, expected 4; run `actus lock` to update it`), and
`actus lock` writes a new one. There is no migration of an older lockfile: a
lockfile holds only values that `actus lock` derives from the manifest and the
sources.

### Registry packages in the lockfile

[REQ-PKG-0033] A package that comes from a registry (ADR-0139) is one
`[[registry_package]]` entry of `Actus.lock`, after the `[[package]]` entries of
local packages:

```toml
[[registry_package]]
package = "work/wire"
version = "1.0.0"
source = "registry+https://packages.example.com"
checksum = "sha256:..."

[[registry_package.dependencies]]
name = "codec"
package = "work/codec"
requirement = "^1.0"
```

`package` is the full name, `source` is `registry+` and the registry base URL,
`checksum` is the `sha256` of the archive, and `dependencies` are the edges of
the package: the local name it imports a package under, the full name of that
package, the base URL of its registry (`registry`, omitted for the default
registry) and the requirement that was resolved. Entries are sorted by source,
package and version, edges by local name, so the dependency graph can be
audited from the lockfile alone. An entry whose package, version, source,
checksum or edge is malformed, an edge to a package that has no entry, two
versions of one package, or an entry out of order makes the lockfile out of
date. A project without registry dependencies has no such entry, and its
lockfile is the one it had before registry packages existed.

An entry also records `effects`, the effect set the index line claims for the
version, as a sorted list that is absent when empty (REQ-EFF-0003).

### Lockfile writes

Only `actus lock` writes `Actus.lock`, and `actus new` and `actus init` write
it together with the project they create. No other command writes it: `check`,
`watch`, `build`, `run`, `test` and `publish` read and validate it and never
create or update it, so a build is reproducible from the committed files.

A project needs a lockfile when there is something to lock: at least one
dependency, the `std` runtime, or `source_limits = "limitless"`, which the
lockfile records. A `core` or `freestanding` project without dependencies and
with the default source limits needs none. When a needed lockfile is missing,
those commands fail with `E1800` on `Actus.lock`: ``Actus.lock is missing; run
`actus lock` to create it``. An existing lockfile that does not match the
manifest is still the `E1800` out-of-date failure. The language server,
`actus fmt` and `actus conformance` do not depend on the lock and ignore a
missing one.

## Cache Identity

A cached unit is reusable only when all relevant inputs match. The cache key
must include:

```text
package source hash
unit source hash
dependency interface hashes
compiler version
toolchain hash
target triple
target specification hash
profile
ABI identity
build settings
```

Any change to one of these inputs invalidates the affected unit and its
dependent artifacts. The target specification hash is required unless the
target triple is guaranteed to be an immutable identity for the complete
architecture, environment, ABI, linker, startup, runtime capability, and
profile contract.

## Generated Artifact Directory

All generated build files are stored under `capsula/`. The name `target` is
not used for this directory because it is reserved for compilation target
profiles.

The initial layout is:

```text
capsula/
├── debug/
│   └── <target-triple>/
│       ├── <unit>.bin
│       ├── <unit>.bin.symbols
│       ├── <unit>.bin.actmeta
│       ├── <unit>.obj
│       ├── <unit>.obj.symbols
│       └── <unit>.obj.actmeta
├── release/
└── cache/
```

A sidecar carries the whole file name of its artifact (REQ-CLI-0037 in
ADR-0155), and the files that a build makes for itself lie in a directory of its
own that goes with it (REQ-CLI-0035).

`capsula/` is entirely generated and must not be committed to version
control. Debug and release artifacts are separated, and target-specific
artifacts are isolated by target triple.

## Precompiled Units and Source Fallback

Actus may reuse a precompiled unit only when its interface metadata and cache
identity match the current build.

When metadata is incompatible:

1. Actus rejects the stale binary before linking;
2. if compatible source is available, Actus recompiles the unit;
3. Actus regenerates metadata and artifacts;
4. linking continues only after compatibility checks pass.

If source is unavailable, the build fails with a deterministic diagnostic.
An incompatible precompiled unit must never be linked silently.

## Reproducibility

The same source, manifest, lockfile, compiler, toolchain, target, profile, and
build settings must produce the same resolved graph and equivalent generated
artifacts. Artifact naming and metadata emission must be deterministic.

## Consequences

Actus gains an explicit and reproducible package build model. `capsula/`
separates generated state from source and removes ambiguity between artifact
storage and compilation targets. Exact cache identity and source fallback
prevent stale or incompatible units from entering a build silently.
