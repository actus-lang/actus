# Canonical facades

The canonical facade is the source file that has the same name as its module
directory. It is the only external gateway to that directory module.

A facade can expose sibling declarations with extensionless `open` declarations:

```actus compiles
open frame;
open checksum;
```

A facade of a directory module should hold only re-exports, but a declaration
written in the facade file itself is exported when it is marked `open`, exactly
like an `open` declaration of an opened sibling. A single-file module is its
own facade, so its `open` declarations are exported without any `open <file>;`.

A declaration that is not exposed remains private to the module's internal
scope. The compiler resolves sibling discovery and facade exports
deterministically and rejects duplicate or unknown exports.

The facade form of `open` is distinct from an external import. Consumer code
must write `import { open module };` when it wants unqualified access. A plain
`import module;` binds the module namespace and is used with qualified names
such as `module::verb(...)`.

When a public child module is needed, expose that child through the parent
facade. External code then uses the parent path and does not depend on the
child's internal filesystem location.
