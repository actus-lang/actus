# ADR-0106: Source Layout and Module Facades

## Status

Accepted.

## Context

The compiler source has grown through several valid feature additions, but a
few directories now contain both a module facade and implementation logic.
Some module names also describe implementation convenience rather than the
domain they own. This makes ownership of code, unit tests, and public exports
harder to audit.

## Decision

- A directory is a Rust module. Its root is `mod.rs`.
- `mod.rs` is a facade: documentation, `mod`/`pub mod` declarations,
  attributes, `use`, and `pub use` are allowed; implementation items belong in
  responsibility-specific files.
- `X.rs` and `X/` must not coexist. If `X.rs` has logic, that logic moves to
  a named responsibility file and `X/mod.rs` becomes the facade. An existing
  facade may become `X/mod.rs` directly.
- A submodule is created only when at least two files belong to the same
  domain family and their relationship is supported by imports or use sites.
  A one-file directory is not created.
- The following names are forbidden for Rust source files: `utils`, `common`,
  `helpers`, `misc`, `support`, `implementation`, `entry`, `core`, `base`,
  `impl`, and `stuff`. A file must not repeat its parent directory name, and
  Rust keywords are not used as file names.
- Private unit tests in `src/` live in `tests.rs` in the owning module
  directory. Integration tests remain in `tests/` and mirror the public
  module boundary. When one `tests.rs` would pass the file size cap, further
  test files named `<subject>_tests.rs` sit beside it.
- Inline `#[cfg(test)] mod tests { ... }` blocks are allowed in ordinary
  implementation files, following Rust convention. A separate `tests.rs` is
  used when tests are large or cover multiple files in one module. Inline
  tests are not allowed in facade `mod.rs` files.
- A module has one path. When a module moves, every `use` in `src` and in
  `tests` is rewritten to the new path, and the old path is not kept as an
  alias. A facade re-exports the items of its own module; moving files inside
  a module keeps the names its facade exports.
- The top of `src` holds module directories, `lib.rs`, `main.rs` and `bin/`.
  No other source file is placed directly in `src`.
- Siblings that share a first word form one module. The first word of a file
  or directory name is the text before its first underscore; a final `s` of
  that word is ignored, so `types` and `type_keys` share the word `type`.
  `mod.rs`, `tests.rs`, `lib.rs` and `main.rs` are not counted.
  - Two sibling directories never share a first word.
  - A file never shares a first word with a sibling directory: it belongs
    inside that directory.
  - Three or more sibling files never share a first word.

  The shared word becomes the name of the directory, and each file drops the
  word from its name.
- Two sibling files that share a first word are grouped in the same way when
  imports show that they are one family and their directory also holds other
  families. Otherwise they stay as they are until a third file arrives. This
  case is decided in review.
- A family is decided by imports and use sites, not by the name alone. Files
  that share a word but belong to different families go to the modules they
  belong to.
- When `X.rs` becomes the directory `X/`, its content moves to a file named
  after what it holds (`model.rs`, `command.rs`, `lookup.rs`), never to
  `X/X.rs`.
- This decision changes only source layout, module paths, and imports. Logic,
  ABI, diagnostics, snapshots, and command output must remain unchanged.

## Consequences

The migration is staged by module family. Each migration records the old to
new path map, preserves test names where possible, and verifies that source
logic is unchanged. The architecture conformance test uses an explicit,
shrinking allowlist for violations that exist before each migration PR. The
allowlist was emptied and removed in Phase 52 PR 10; all rules now apply
without exceptions.

The amendment of 2026-12 supersedes two statements of the Phase 52 record
(`docs/roadmap/phase-52-source-layout.md`): that public module paths are
unchanged, and that `build_graph.rs` and `packaging.rs` stay standalone files.
The architecture conformance test enforces the top-of-`src` rule and the
first-word rule without an allowlist.

