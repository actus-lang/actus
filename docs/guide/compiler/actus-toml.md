# `Actus.toml`

`Actus.toml` is the package manifest. It identifies the package, language
edition, source root, entry, runtime profile, target, and build settings.

A minimal application manifest has the package name, version, edition, source
root, and entry contract needed by the selected workflow. Runtime modules and
target settings are declared explicitly when the package uses them.

`kind = "library"` makes the package a library: its root file is `src/lib.act`
(inside the source root) instead of `src/main.act`, and it has no entry verb
(`entry` together with `kind = "library"` is an error). `kind` is `"program"`
by default; `entry` names the entry verb of a program. See ADR-0140.

Keep manifest settings aligned with source imports. A package cannot import a
runtime module that its selected profile does not provide. Unknown or
conflicting manifest fields are reported before source emission.

Use the compiler's manifest and configuration diagnostics rather than adding a
source-level workaround for a package setting error.
