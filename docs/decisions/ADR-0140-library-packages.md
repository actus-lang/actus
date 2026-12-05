# ADR-0140: Library Packages

## Status

Accepted. The rules `REQ-PKG-0059` to `REQ-PKG-0066` are implemented and
tested: `[package] kind`, the root file `lib.act`, the refusal of `actus run`
and `actus build` of a library with `E1807`, the check of a library by
`check`, `test` and `publish`, `actus new --lib` and `actus init --lib`, and
the `.gitignore` that keeps `Actus.lock` under version control. The owner
decided on 2026-12-05 that a library is declared by `[package] kind`, that
`actus build` of a library is refused like `actus run`, and that both refusals
have a diagnostic code. The user documentation is
[Packages and the registry](../guide/workflow/packages.md).

## Context

`[package] entry` of `Actus.toml` is the name of the entry verb of a program
(ADR-0009): `main` by default, and any other name on a freestanding target
(`entry = "start"`). The compiler read the source of a package from
`<source_root>/main.act`, and nothing declared a package that others import and
that has nothing to run. The standard library wrote `entry = "lib"` with
`library/std/src/lib.act`, a file of `open <module>;` lines, but `actus check`,
`test`, `build` and `run` still read `src/main.act`, so such a project failed
with `E1105: cannot read src/main.act`, and `actus publish` (ADR-0139) checked
"the facade of the first module" as a workaround. `entry` is not overloaded for
this: a library is a different kind of package, not an entry verb with a
special name, so it has its own key.

This is a toolchain decision, not a language one. It adds no participant, role
or state to any Actus program, changes no ownership, view or cleanup rule, and
accepts or rejects no source text that was valid or invalid before: the only
programs that become checkable are the packages that declare themselves
libraries. A package that others import has no `erg` that acts: it is the set of
verbs its modules export, and the participants of each verb stay written in its
signature and at its call sites.

## Decision

### The package kind

- [REQ-PKG-0059] `[package] kind` is `"program"` (the default when the key is
  absent) or `"library"`; any other value is a manifest error (`E1800`, at the
  value). `entry` names the entry verb of a program and keeps its meaning: an
  `entry = "lib"` is an entry verb named `lib`. A library has no entry verb, so
  `entry` together with `kind = "library"` is a manifest error (`E1800`, at
  `entry`).
- [REQ-PKG-0060] The root file of a package is `<source_root>/main.act` for a
  program and `<source_root>/lib.act` for a library (`source_root` defaults to
  `src`). A command that is given no file starts from the root file: `actus
  check`, `actus check --strict`, `actus watch`, the `check` tool of `actus mcp`
  and the language server analyze a library from `lib.act`. A library needs no
  `verb main`. Each `open <module>;` line of `lib.act` names a module of the
  package (a directory with its facade, or a source file at the root), and the
  check analyzes that module as the unit a package that imports it sees, so a
  module the root opens that does not exist, or that does not check, fails the
  check. `--strict` adds the source findings of every production file of the
  package, as it does for a program. `actus test` finds the `meta test` verbs of
  a library by the layout of its `tests` directories (ADR-0121), as it does for a
  program, and does not read the root file.
- [REQ-PKG-0061] `actus run` of a library is refused before anything is built
  with `E1807`, which names `Actus.toml` and the `kind` value: ``Actus.toml:
  error[E1807] at 5:8: `<name>` is a library (kind = "library"): it has no main
  verb to run``. The exit status is 1.
- [REQ-PKG-0065] `actus build` of a library, with or without `--emit`, and
  `actus watch --build` are refused the same way with `E1807` ("... it has no
  main verb to build"). No object or executable is produced, because a native
  object is the code reachable from one entry verb (ADR-0113) and a library has
  none. `actus check`, `actus test` and `actus publish` are the commands of a
  library.
- A `path` dependency is a library too, with the same root file and the key that
  names the package as a whole (ADR-0141, REQ-PKG-0070 and REQ-PKG-0071).
- [REQ-PKG-0064] Another package that depends on a library imports its modules
  by module path, and never reads `lib.act`. The public interface of a package
  (ADR-0139) is the interface of its modules; `lib.act` at the source root is
  not a module of the interface, because it only opens modules.

### Publishing

- [REQ-PKG-0062] A package published to a registry is a library, because others
  import it and a program has nothing to import. `actus publish --package`
  refuses a package without `kind = "library"`, in the gate `package kind`,
  before the registry is read. Its two gates run from the root file: `actus
  check --strict` and `actus test --strict`, without a file argument. The
  workaround that named the facade of the first module is removed.

### New projects

- [REQ-PKG-0063] `actus new <name> --lib` and `actus init --lib` create a
  library: `Actus.toml` with `kind = "library"` and no `entry`, `src/lib.act`
  that opens the example module `numbers`, the module directory `src/numbers/`
  with its facade `numbers.act` and one documented open verb `increment` in
  `increment.act`, and a test in `src/numbers/tests/increment.act`. The new
  project passes `actus check --strict` and `actus test --strict` as it is. The
  program template is unchanged.

- [REQ-PKG-0066] The `.gitignore` that `actus new` and `actus init` write (for a
  program and for a library) ignores `/capsula/`, `*.o`, `*.bin` and `*.actus`
  and does not ignore `Actus.lock`: the lockfile is the configuration baseline
  of the project and is committed with the manifest.

## Consequences

- `library/std/Actus.toml` says `kind = "library"` instead of `entry = "lib"`.
  Nothing else read std's `entry`. The checksum of the package changes, so every
  lockfile that records `library/std` is regenerated with `actus lock`.
- Registry packages that a build attaches (ADR-0139 step 8) are libraries. They
  attach and import as before, because an importer resolves modules by path
  (REQ-PKG-0064).
- The next steps `actus new --lib` prints are `actus check` and `actus test`.
- `E1807` has a catalog entry (`docs/language/diagnostics/E1807.md`).
