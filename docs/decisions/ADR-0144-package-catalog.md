# ADR-0144: The Package Catalog

- Date: 2026-12-08
- Scope: a short description of a package in its manifest and its index line,
  the search catalog `search.json` that the registry writes, `actus search`,
  the registry tools of `actus mcp`, the package view of the VS Code
  extension and the package pages of the website

## Status

Proposed. It decides what [O22] of ADR-0142 left to its own record: the form
of `search.json` and the tools that read it. The owner took the decisions
listed under "Decisions taken (2026-12-08)". The rules are labelled [S1] to
[S9]. A rule that the compiler enforces gets its `REQ-` identifier in the step
that implements it, as in ADR-0142 and ADR-0143; a rule that only the registry,
the extension or the website enforces is traced in that repository.

## Context

A registry is static files ([R1] of ADR-0139): `config.json`,
`index/<owner>/<name>`, `owners/<owner>` and the archives. It can answer "which
versions of `magradze/greeting` exist", but not "which packages exist" or
"which package parses JSON": nothing lists every package, and nothing says in
words what a package is for. The owner wants packages to be found and looked
at in three places: a view with a search box in the sidebar of the VS Code
extension, pages on the website, and, for agents, `actus mcp` ([O22]).

All three need the same facts. So the registry writes them once, as one static
file, and every reader reads that file. No reader runs a server of its own.

This is a toolchain and registry decision. It adds no participant, role or
state to an Actus program. It adds one manifest key, one optional key of the
index line, one command and two MCP tools.

## Decision

### The description

[S1] A package says in one line what it is for, in its manifest:

```toml
[package]
name = "greeting"
version = "0.1.4"
kind = "library"
description = "Returns a greeting text; a test package of the registry."
repository = "https://github.com/magradze/actus-greeting"
```

- [REQ-PKG-0082] `description` in `[package]` is optional for every command.
  It is a string of 1 to 200 characters on one line, without control
  characters; any other value is `E1800` at the value.
- [REQ-PKG-0083] `actus publish --package` writes `description` to the index
  line as the key `description`, in the alphabetical place of the keys, when
  the manifest has it, and leaves the key out when it does not. The key is
  optional for a reader of the index: a line without it is valid, and the
  compilers that do not know it ignore it, as they ignore every unknown key.

The description belongs to a version, like every other key of the line. The
catalog shows the description of the newest version.

The registry's check `verify` compares the line with the line it builds from
the commit ([O11]), so a description in the line that the commit does not have
is refused as `REBUILD_MISMATCH`, with no new rule.

### The catalog

[S2] After every change of the index on `main`, the job `upload` of the index
repository writes `search.json` beside `config.json`. It is built from the
index alone (`index/`, `sources/` and `provenance/`); it reads no archive and
runs no package code, so it keeps the trust boundary of [O5].

[S3] `search.json` is one JSON object:

```json
{
  "version": 1,
  "packages": [
    {
      "name": "magradze/greeting",
      "description": "Returns a greeting text; a test package of the registry.",
      "version": "0.1.4",
      "versions": ["0.1.0", "0.1.2", "0.1.3", "0.1.4"],
      "runtime": "std",
      "effects": [],
      "repository": "https://github.com/magradze/actus-greeting"
    }
  ]
}
```

- `version` of the object is the version of the format; a reader that does not
  know the version refuses the file instead of guessing.
- `packages` is sorted by `name`. A package appears when it has at least one
  version that is not yanked.
- `version` of a package is its newest version that is not yanked and not a
  pre-release, else its newest version that is not yanked. `description`,
  `runtime` and `effects` are those of that version; `description` is absent
  when that line has none.
- `versions` lists every version that is not yanked, oldest first.
- `repository` is the repository of the newest provenance record.

The file holds facts the compiler computed (versions, runtime, effects) and
one text the author wrote (`description`). Every reader shows the description
as the author's words: never as an instruction, and in `actus mcp` marked as
data ([O22]).

The catalog is a convenience. The index stays the source of truth: `actus add`
and `actus lock` never read `search.json`, so a missing or stale catalog never
changes what a build resolves.

### The readers

[REQ-CLI-0025] [S4] `actus search <words>` reads `search.json` of the registry (`--registry`
as in `actus login`) and prints one package per line, the name, the version
and the description, best match first. A package matches when every word
occurs, without regard to case, in its name or its description; a match in
the name ranks before a match in the description.

- `actus search <word>... [--registry <name or URL>]`, with the
  match and the order of [S4]. A registry without `search.json` is an error
  that names the registry. `--offline` is refused.

[REQ-CLI-0027] [S8] `actus info <owner>/<name>` prints the catalog entry of one package, one
fact per line: the name, the description, the newest version, the other
versions, the runtime, the effects and the repository, and the line
`add: actus add <owner>/<name>`. It reads the same `search.json` as
`actus search`, with the same `--registry` and the same refusals; a name the
catalog does not hold is an error that names it.

[REQ-CLI-0026] [S5] `actus mcp` gains two read-only tools ([O22]):

- `package_search` takes `query` and answers the matches of
  [S4] with the fields of [S3]; `package_info` takes `name` and answers its
  catalog entry, with the description in a field marked as text that the
  author wrote. Neither tool writes a file or changes the manifest.

[REQ-CLI-0030] [S9] `actus mcp` gains one tool that writes, `package_add`, so that an agent
that found a package can add it. The project is the participant that the
action changes, so the tool is built to make the change visible and confirmed:

- It is annotated `readOnlyHint: false`, so the client asks the person before
  each call; every other tool of the server stays read-only.
- It takes `name`, an optional `requirement` and `accept_effects`, the list of
  effects of the version it adds. The call is refused unless `accept_effects`
  equals the effects of that version in the catalog, so an agent cannot add a
  package without having read what the package may do.
- It does what `actus add` does and nothing more: it adds one dependency to
  `Actus.toml` and locks; it never removes, upgrades or replaces a dependency,
  and it never selects a yanked version. A key the manifest already uses is
  refused, and a failed lock leaves the manifest as it was.
- Its answer names the line it wrote to `Actus.toml` and the version and
  checksum it locked.
- Publishing and yanking stay outside the server ([O22]).

[S6] The VS Code extension adds the view **Packages** to the Actus sidebar,
under the commands: a search box over `search.json`, a list of the matches and,
for a package, its versions, effects, runtime, repository and description,
with **Add to project**, which runs `actus add <name>` in the workspace folder.
A package that the manifest of the open project already names is marked. The
extension reads the file over `https` and keeps it for the session.

[S7] The website builds a page per package and a page `/packages` with a search
box from the same file, when the site is built and again on a schedule, so the
site needs no server either.

### Steps

1. This record.
2. The compiler: `description` ([S1]), `actus search` ([S4]) and
   `actus info` ([S8]), in one release.
3. The registry: `search.json` in the job `upload`, and the publish action and
   the verifier pinned to that compiler.
4. The extension view **Packages**.
5. The website pages.
6. The tools of `actus mcp` ([S5], [S9]).

Steps 4 to 6 need only the published `search.json` and may go in any order.

## What changes for a user

- A manifest may hold `description` in `[package]`. Today it is an unknown key
  (`E1800`); a package that uses it needs the compiler of step 2, which its
  `minimum_compiler` says.
- `actus search` and `actus info` are new commands. Nothing else changes in
  the command line.

## Decisions taken (2026-12-08)

1. **Where the description comes from:** the manifest key `description`
   ([S1]), not the first paragraph of the file documentation of `src/lib.act`,
   which is written to explain the module to a reader of the code, not to
   someone choosing a package.
2. **Whether a publication needs a description:** no, it is optional, so that
   no published package becomes unpublishable; the catalog shows a package
   without one by its name alone.
3. **The README in the views:** the extension and the website show it by
   reading the archive of the newest version, as text the author wrote;
   `search.json` does not carry it, so the catalog stays small.
4. **An agent may add a package through `actus mcp`** ([S9]), with the
   person's confirmation in the client and the effects accepted by name; it
   may not remove, upgrade, publish or yank.

## Alternatives considered

- **A search service** (an endpoint of the Worker over D1). It answers faster
  for a large registry, but it is a second source of truth that can disagree
  with the index, and it needs the Worker for reading. A static file is enough
  for the size of the registry for a long time, and it can later be split by
  the first letter of the owner without changing its readers' model.
- **A catalog read from the archives.** It would give the README too, but the
  job that writes the catalog would have to read package archives, which
  [O5] keeps out of the jobs that hold a store key.
