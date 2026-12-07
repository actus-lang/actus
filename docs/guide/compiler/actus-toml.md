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

## Package keys

`[package]` has these keys: `name`, `version`, `edition`, `entry`, `kind`,
`source_root`, `source_limits`, `minimum_compiler` and `repository`.
`repository` is the source repository of the package, written exactly as
`https://github.com/<account>/<repository>`, with no trailing `/` and no
`.git`. It is optional, and `actus publish --package` needs it. A value in any
other form is `E1800`. `minimum_compiler` is the
lowest compiler version that builds the package. `actus publish --package`
writes it to the index line, and a package without it records the version of
the compiler that publishes. The key `[package] dependencies` no longer exists:
write dependencies in `[dependencies]`.

## Dependencies, registries and vendoring

A dependency is a table whose key is its local name, the name that source
imports:

```toml
[dependencies]
frames = { package = "work/wire", version = "^1.0", registry = "work", effects = ["allocation"] }
board = { path = "../board" }

[registries]
work = "https://packages.example.com"

[vendor]
directory = "vendor"
```

- `package` is the full name `<owner>/<name>` and needs `version`, a
  requirement such as `^1.0`, `~1.2`, `=1.2.3` or `>=1.2, <2`. `registry` names
  an entry of `[registries]`; without it the dependency comes from the default
  registry, `https://packages.actus-lang.org`. `effects` lists the effects the
  dependency may perform.
- `path` is a local library package (`kind = "library"` and a root file
  `lib.act`), relative to the manifest. It excludes `package`, and `registry`
  and `effects` do not apply to it. Its key names the package as a whole, as the
  key of a registry dependency does, and must be a valid module name.
- `[registries]` maps a name to a base URL that starts with `https://` or
  `file://`.
- `[vendor]` names the directory, relative to the manifest, that holds the
  archives of the lockfile. `actus vendor` writes the table.

[Packages and the registry](../workflow/packages.md) describes version
requirements, resolution, effects, vendoring and publishing.

Keep manifest settings aligned with source imports. A package cannot import a
runtime module that its selected profile does not provide. Unknown or
conflicting manifest fields are reported before source emission.

Use the compiler's manifest and configuration diagnostics rather than adding a
source-level workaround for a package setting error.
