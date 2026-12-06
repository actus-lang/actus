# Release 0.5.0

Release 0.5.0 retires `E1154` and carries the compiler side of the registry
operations of ADR-0142, so the registry can build every published version from
its source.
The open follow-ups of [release 0.4.0](release-0.4.0.md) still apply, apart
from the index repository and the hosting, which ADR-0142 now decides.

## Console output: `E1154` retired (ADR-0084, bug #197)

`E1154` was to be retired in 0.4.0 and was not. In 0.5.0 it is a retired
code: the unlabelled `print(x)` and `eprint(x)` are `E1021` with the same fix
as the unlabelled `println(x)` (REQ-STD-0017), and a call of a console verb
that `std::io` no longer declares is an ordinary error (`E1069`, or `E1012` for
`print(text:)`), with no fix. No program that was rejected is accepted.

## Registry operations (ADR-0142)

Landed:

- `[package] repository` in `Actus.toml`, exactly
  `https://github.com/<account>/<repository>` (`E1800` otherwise), required by
  `actus publish --package` (REQ-PKG-0073, REQ-PKG-0074).
- The gate `source` of `actus publish --package`: the package must be inside a
  git work tree, and every archived file must be committed (REQ-PKG-0075,
  REQ-PKG-0076).
- The provenance record `provenance/<owner>/<name>/<version>.json` with the
  commit, the directory, the repository and the tag (REQ-PKG-0077).
- A test that pins the bytes of the archive of a fixed package
  (REQ-PKG-0078).
- The code of the registry, in `actus-lang/registry` (step 3).

Next:

- Step 4: `actus-lang/registry-index`, the R2 bucket with its lock rule on
  `archives/`, the custom domain `packages.actus-lang.org` and branch
  protection, set up from `docs/operations.md` of `actus-lang/registry`. Its
  workflows pin this release by version and sha256.
- Step 5: a dry run with a test package, and the repair procedure run once.
- The search catalog and the registry tools of `actus mcp` (ADR-0142 [O22]),
  in their own record.
- The website pages for `repository`, the git rule and the provenance record,
  once this release is published.
