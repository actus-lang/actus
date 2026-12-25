# Release and Versioning Policy

Actus is currently in the `alpha` language edition. Until a stable edition is
declared, the compiler, language syntax, semantic rules, and internal unit ABI
may change only through the classification and migration rules below.

## Alpha edition and compiler commands

An Actus package declares `edition = "alpha"` in `Actus.toml`. `alpha` is the
only accepted language edition; an unknown edition is a configuration error.
These commands make up the daily workflow (`actus --help` lists all of them):

| Command | Contract | Strict mode |
| --- | --- | --- |
| `actus check` | Parse, resolve, and semantically validate without code generation. | `--strict` supported |
| `actus build` | Emit an object or executable for the configured target. | `--strict` supported |
| `actus run` | Build a temporary executable, run it, and remove the artifact. | Normal run surface only |
| `actus test` | Discover and run Actus `meta test` verbs. | `--strict` supported |
| `actus fmt` | Format source or verify with `fmt --check`. | Not applicable |
| `actus fix` | Apply the safe fixes of diagnostics. | Not applicable |
| `actus watch` | Re-run the selected validation workflow after source changes. | Not applicable |
| `actus lock` | Resolve dependencies into `Actus.lock`, or validate it with `--check`. | Not applicable |
| `actus add` | Add a registry dependency to `Actus.toml` and lock it. | Not applicable |
| `actus publish` | Check a package and publish it to a registry. | Runs the strict check and tests itself |

Release evidence uses the strict forms where the command supports them. The
absence of `--strict` from `run`, `fmt`, `watch`, and `lock` is intentional and
must not be hidden by documentation or shell wrappers. Those commands reject
`--strict` as an unknown option (exit status 2) instead of treating it as a path.

## Change classification

- **Compatible:** preserves accepted source meaning, public signatures, error
  contracts, and artifact/lockfile interpretation.
- **Diagnostic-only:** changes wording, rendering, or source location while
  retaining the stable diagnostic code and acceptance behavior.
- **Edition-gated:** introduces syntax or semantics behind a new declared
  edition; `alpha` behavior remains unchanged.
- **Breaking:** changes accepted meaning, ownership, ABI, public library
  signatures, diagnostic code meaning, lockfile interpretation, or artifact
  identity. A breaking change requires an ADR or roadmap update and a
  migration note when practical.

Every change is classified in its commit/PR description. A feature is not
silently treated as compatible merely because old sources still parse.

## Stability contracts

Semantic diagnostics use stable `E####` codes within the Alpha edition. Message
wording and terminal rendering may improve without changing the code; a code's
meaning may change only through an edition-gated or breaking decision.

The public `std::io`, `std::fs`, and `std::path` APIs expose typed `Result` or
`Option` contracts. Raw runtime/C statuses remain implementation details of
unsafe bridges. Public API changes require a compatibility classification and
accepted and rejected tests.

`Actus.lock` is deterministic dependency metadata. Its package checksums and
source paths are part of the validation contract; stale or conflicting lock
state is rejected. Native artifacts are target- and profile-specific, and the
internal Actus unit ABI is unstable in Alpha, so artifacts require the exact
compiler and target contract that produced them.

## Experimental and deferred work

Experimental features must be identified in the relevant ADR and roadmap.
They are not Alpha guarantees until their acceptance tests, documentation,
and compatibility classification are complete. Deferred features must name a
future owner phase; extension-platform work remains outside the Alpha core.

The C ABI boundary remains the stable interoperability boundary for external
libraries and platform runtimes. The internal Actus unit ABI, compiler
implementation details, and unsupported host substitutions are not stable
interoperability contracts.

Alpha releases use `0.y.z` versions. Patch releases contain compatible fixes
and documentation corrections. Minor Alpha releases may add language features
or change explicitly unstable behavior only under the classification policy.
A release is published by pushing a `v<version>` tag whose version equals the
`version` in `Cargo.toml`; the release workflow builds, verifies and
publishes the archives, and GitHub generates the release notes from the pull
requests merged since the previous tag.

The first published compiler release is `v0.1.0`. A tag with a pre-release
suffix, such as `v0.2.0-rc.1`, publishes a GitHub pre-release that never
becomes the repository's `latest` release; the installers install `latest`
unless a version is requested. Compiler versions are Semantic Versioning
identifiers; the language edition is a separate manifest field and remains
`edition = "alpha"`. Breaking changes remain permitted in
the `0.x` series under the classification policy. Actus will not publish
`1.0.0` until the Actus compiler is self-hosted by Actus itself.
