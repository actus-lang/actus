# Modules and facades

This category explains how Actus source files become modules, how canonical
facades define public boundaries, and how imports resolve.

- [Overview](overview.md)
- [Files and directories](files-and-directories.md)
- [Canonical facades](canonical-facades.md)
- [Public and private symbols](public-and-private-symbols.md)
- [Imports](imports.md)
- [Nested modules](nested-modules.md)
- [Module diagnostics](module-diagnostics.md)

External consumers should start with [Imports](imports.md). It documents the
qualified namespace, grouped import, alias, and unified `import { ... }`
forms. The `open` examples in [Canonical facades](canonical-facades.md) are
facade re-exports, not external consumer imports.

## Full reference

These pages hold the full rules:

- [Modules, imports, and facades](reference/17-modules-imports-and-facades.md)
- [Build manifests and runtime profiles](reference/21-build-manifests-and-runtime-profiles.md)
