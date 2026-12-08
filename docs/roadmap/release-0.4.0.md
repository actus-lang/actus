# Release 0.4.0

Work planned after 0.3.0. Release 0.3.0 removes the old direct Cranelift
emitter, makes the explicit form `verb(self: ROLE x)` the only call form
(ADR-0134), makes a discarded `Result` or `Option` an error and gives console
output one API (bug #155); everything below waits for 0.4.0.

## Package registry and library packages (ADR-0139, ADR-0140)

Landed:

- Library packages: `[package] kind = "library"`, the root file `src/lib.act`,
  `E1807` for `actus run` and `actus build` of a library, and `actus new --lib`
  and `actus init --lib`.
- Registry dependencies: the `[dependencies]` table with `package`, `version`,
  `registry` and `effects`, `[registries]`, version requirements (`^`, `~`, `=`,
  comparators, partial versions, pre-releases) and the lockfile with
  `[[registry_package]]` entries and sha256 checksums.
- Resolution by minimal version selection with one version of each package,
  yanked versions, `actus lock --upgrade`, `actus lock --check` and `actus add`.
- Downloads through the shared, verified cache, `--offline`, and `actus vendor`
  with `[vendor] directory`.
- The effect set of a package, the allow-list of a dependency and the check of
  the fetched sources against the lockfile.
- `actus publish --package`: the gates, the public interface, its hash and the
  version step that a change needs, and the files of the pull request to the
  index repository.
- The archive of a package holds `Actus.toml`, the source tree and the `README*`
  and `LICENSE*` files; `actus new` no longer ignores `Actus.lock`.
- The compiler version of a package: `minimum_compiler` is checked by `actus
  lock` and by every command that reads the manifest.
- The user documentation, [Packages and the registry](../guide/workflow/packages.md).

Open follow-ups:

- The index repository `actus-lang/registry-index`, its CI (owner check,
  byte-identical rebuild of the archive, the gates again) and the hosting at
  `packages.actus-lang.org` are set up outside the compiler.
- The interface comparison compares types as they are written; it compares
  canonical declaration identities (ADR-0108) instead, so that spelling the
  same type another way is no change. (Done on 2026-12-08: ADR-0139, section
  "2026-12-08: interfaces compare canonical identities".)
- An archive over 16 MiB cannot be downloaded: a registry file is read into
  memory, with that size as its limit.
- Git sources (rule R17 of ADR-0139): a pinned commit, in the root project
  only, and never in a published package.
- Library objects: `actus build` of a library is refused (`E1807`) because an
  object is the code reachable from one entry verb. What the build of a library
  produces is not decided.
- Trusted publishing: direct uploads authenticated by the OpenID Connect token
  of the CI provider, `actus yank` and `actus login`.
- One local-name rule for path and registry dependencies (done, ADR-0141 step
  4). The local name of a dependency names the package as a whole (`import wire;`,
  `wire::<module>`); a path dependency is a library package with a root file
  `lib.act`, and the standard library needs no entry (`runtime = "std"`).
- Package-qualified names, in a new ADR: verbs and types are identified by
  package, module and name, and an ambiguity is reported only at an unqualified
  call. Until then verb and type names are one namespace in a build, and two
  packages that export a verb of the same name cannot be used in one program
  (`E1110`).
- The `runtime` field of an index line is recorded and validated, but a build
  does not compare it with the runtime of the project.

## Requirement traceability (ADR-0131)

- Step 4: give identifiers to the normative rules of the remaining areas, one
  area per change. First ADR-0095 (`meta bounded`) and ADR-0103
  (`meta stack_limit`): they are safety proofs and their rules have no
  identifier yet. Then, in this order: FMT, EFF, MOD, FFI, STD, CLI, DIAG,
  TYPE, CG, LEX, PARSE. A Proposed ADR that is implemented becomes Accepted in the
  same change; a superseded rule gets no identifier and is marked in both
  ADRs; process ADRs (0003, 0010, 0045, 0053, 0106), future-design ADRs (0005,
  0011, 0012, 0013) and the editor ADRs (0019, extension/*) get none.
- Step 5: a report of the counts per area, the rules without a test
  (docs/roadmap/untested-requirements.md, which must be empty before 1.0),
  the ADRs that are not implemented, and the editor ADRs left outside the
  qualification scope.

## Tooling

- An analysis cache for `actus mcp`, so a session does not re-analyze an
  unchanged project for every tool call.
- `actus audit`: the traceability report of ADR-0131 (identifiers, their
  ADRs, tests and code) as a command and as an MCP tool.
- A requirements catalog on the website, generated from the same report
  (`cargo test --test traceability -- --format json`) when the site is built:
  every identifier with its ADR, the text of its rule, the tests that verify
  it and its state (covered, without a test, retired). It is never written by
  hand, so a rule added to an ADR appears on the site with the next build.
- Completion after `x.` in the language server (ADR-0134, Editors): it offers
  the verbs and role methods whose `self` parameter takes the type of `x` and
  inserts the call in the one form, `verb(self: ROLE x, )`.

## Language follow-ups

- An aggregate `if` or `case` value as an `erg` or `dat` argument (ADR-0129)
  is still rejected until code generation lowers it.
- `raw_slice(buffer: abs b, start: s, length: n)` checks but has no native
  lowering on LLVM or Cranelift, so a program that uses it cannot be built
  (bug #161); it gets a lowering on both back ends and an execution test.
  (Not done in 0.4.0; done after 0.7.0, ADR-0146, REQ-VIEW-0095, REQ-VIEW-0096,
  REQ-CG-0021.)
- The call graph of `meta bounded` and `meta stack_limit` is built before
  types are known, so a call `name(self: ROLE x)` whose name is both a verb
  with a `self` parameter and a role method gets an edge to each candidate
  (bug #162). It is built after type resolution instead, with the resolved
  target of each call, so it holds exactly the edges the program can take.
  (Done, ADR-0095, REQ-EFF-0004.)
- The plain-import scope check (ADR-0110, REQ-MOD-0004) also runs before types
  are known, so it exempts an unqualified call that passes `self` whenever any
  role declares a method of that name. A free verb with a `self` parameter
  exported by a module imported without `open` can therefore still be called
  unqualified when its name equals a role method (bug #177). With the call
  graph of bug #162, the check uses the resolved callee of each call instead.
  (Done, ADR-0110 of 2026-12-08, which decides the not-inherited check of
  REQ-MOD-0005 the same way.)
- Structured fixes for the remaining diagnostics that have none.
- Unlabelled `print(x)` and `eprint(x)` stay `E1154` in the 0.3.x releases. When
  `E1154` is retired in 0.4.0 they move to `E1021` with the same fix, as the
  unlabelled `println(x)` and `eprintln(x)` already are (ADR-0084, REQ-STD-0017):
  one form for console output. (Not done in 0.4.0, which still reported
  `E1154`; done in 0.5.0, bug #197.)
