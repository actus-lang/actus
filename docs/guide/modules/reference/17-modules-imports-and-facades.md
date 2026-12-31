# Modules, imports, and facades: complete rules

This page holds the full detail of its subject. The shorter handbook pages explain the subject first in everyday words.

## 17. Modules, imports, and facades

### 17.1 Importing

Use extensionless canonical module paths. A plain import creates a local
namespace binding; it does not inject the facade's declarations into the
consumer's unqualified scope:

```actus compiles
import std::io;
import std::path;

verb path_of(dat raw: Buffer) -> Result[path::Path, path::PathError] {
    return path::path_from_posix(storage: dat raw);
}

meta effect("filesystem", "blocking")
verb read_one_line(ins line: Buffer) -> Result[Int, io::IoError] {
    return io::read_line(buffer: ins line);
}
```

An `open` entry in a unified import block imports the canonical facade and
makes all of its public declarations available unqualified:

```actus compiles
import {
    open std::io,
    open std::fs,
    open std::path,
};
```

A consumer opens a module only this way. A standalone `open std::io;` after
`import std::io;` is not valid for an external consumer (ADR-0087): `open`
written as a declaration of its own belongs to a facade, where `open name;`
re-exports a sibling of that facade.

An entry without `open` keeps namespace-only behavior, including inside the
unified block:

```actus compiles
import {
    std::io,
};

meta effect("filesystem", "blocking")
verb read_one_line(ins line: Buffer) -> Result[Int, io::IoError] {
    return io::read_line(buffer: ins line);
}
```

Specific public declarations can be selected without opening the complete
module:

```actus fragment
import {
    reports::contract {
        AdapterEnvelope,
        validate_adapter_envelope,
    },
};
```

Selected names must be declarations exposed by the module facade. Private
declarations cannot be made public by listing them in an import.

Grouped imports and aliases are also valid:

```actus fragment
import {
    driver::{i2c, uart},
    telemetry::uart as telem_uart,
};
```

`driver::{i2c, uart}` creates the local namespace bindings `i2c` and `uart`.
An `as` clause aliases a module or namespace only; it cannot rename an
individual declaration. Repeated local bindings are rejected.

The package/build configuration resolves the module package. Do not hard-code
an absolute host path to `library/std` in application source.

### 17.2 Canonical facades

A directory module has one facade whose filename matches the directory:

```text
library/std/src/io/io.act
library/std/src/fs/fs.act
library/std/src/path/path.act
```

The facade re-exports siblings with extensionless `open` entries:

```actus compiles
open stdin;
open write;
open error;
```

Sibling files share internal module scope. External users see only declarations
exposed through the canonical facade. Direct sibling bypasses, missing
facades, duplicate declarations, and malformed exports must be rejected.

An opened facade re-exports every declaration whose declaration-level
visibility is `open`, not only verbs. This includes constants, structs, packs,
serializable declarations, enums, roles, performances, external verbs, and
opened child-module exports. Consumers must not list those declarations one by
one when importing the complete facade; importing the canonical facade is
sufficient. Selective imports may list individual public declarations.
Declarations without
`open` remain implementation-private and do not cross the facade boundary.

### 17.3 Package configuration facade

`src/config/config.act` is the reserved package configuration facade when a
package uses source-level configuration:

```actus compiles
# src/config/config.act
open values;

# src/config/values.act
open const DEFAULT_THRESHOLD: u8 = 30u8;
```

Normal package code consumes it through `import config;`. Configuration files
are compile-time-only and may contain typed constants plus supporting
type-level declarations, but they must not import application, runtime,
hardware, or standard-library modules, and must not declare verbs, external
verbs, roles, or performances. The canonical facade controls visibility;
private constants and direct child-module imports remain unavailable.

Use `Actus.toml` for package, build, target, and runtime configuration. Do not
put mutable runtime state or deployment settings in `src/config`. The compiler,
formatter, LSP, test runner, and native backend must all resolve this facade
through the same module boundary.

#### 17.3.1 Configuration constants in native modules

Configuration constants remain compile-time values after they cross the
facade boundary. Native lowering must resolve them in the same public export
namespace used by semantic analysis; replacing them with source-level
literal workarounds is incorrect.

The native object plan must collect compile-time constants from the full
transitive canonical-facade dependency graph. Only public exports may enter
the imported object program; private constants and facade-bypass declarations
remain unavailable. Constants must be materialized before native identifier
lowering and must never become runtime storage or native ABI symbols.

This contract also applies through nested module facades. A child module may
import the package configuration facade and use its public constants when the
final native object is emitted for the parent module. The compiler must carry
the constant into the corresponding module object before native semantic
analysis and lowering.

Package constants may be used in all supported compile-time expression
contexts, including:

- scalar initializers and assignments;
- struct and pack literals;
- predicates, `case` guards, and conditional expressions;
- array capacities;
- indexed expressions and layout-related values.

A constant identifier is not a runtime binding and has no ownership state.
Using a constant as an `erg` field or aggregate initializer value must not
attempt to move, observe, or drop a runtime owner. Constants remain typed and
range-checked during semantic analysis, then are inlined or otherwise
materialized before native lowering.

When changing package configuration or module aggregation, verify the full
boundary rather than only source checking:

```sh
actus check --strict
actus build --strict --emit obj
actus build --strict --emit exe
actus test --strict
```

At least one regression test must cover a constant imported through a nested
facade and used in an aggregate initializer or predicate. The test should
verify native execution, not only semantic acceptance.

#### 17.3.2 Native dependency closure

Native emission starts from the requested entry verb or public facade roots
and computes a deterministic transitive closure of Actus verbs. Reachable
private helpers are emitted in their owning object; unreachable private verbs
are omitted. Generic verbs are specialized before declaration and lowering,
and concrete instances retain deterministic names across root-to-module
linker bindings.

The closure includes nested blocks, conditional expressions, indexed places,
method/performance calls, aggregate return dependencies, and external bridge
declarations. Built-in constructors and runtime intrinsics are not Actus verb
bodies. An unresolved native dependency fails closed at the originating call
span and identifies both the caller and missing helper; it must not be hidden
until linking.

Object builds, executable builds, and the test runner use this contract.
For imported module objects, native roots come from the resolved facade export
set, including concrete generic instances when available; they must not be
inferred from source-limit metadata or from a declaration's local `open` flag.
Formatter and source-limit checks remain independent of native reachability.
Changes to call collection, generic specialization, module facades, or symbol
bindings require semantic, native, and multi-object regression evidence.

#### 17.3.3 Shared resolution boundaries

`actus check --strict` and the LSP use the shared module/facade semantic
resolution contract. They must resolve sibling declarations, nested facades,
visibility, and public exports consistently, but they intentionally stop before
native code generation.

`actus test --strict`, object builds, and executable builds use the shared
native dependency-closure contract described above. They must start from the
same selected public roots, materialize the same reachable private and generic
dependencies, and preserve the same symbol and diagnostic identity across
surfaces. Do not implement a separate dependency scanner for one command or
force semantic-only commands to invoke code generation.

### 17.4 Visibility

`open` on a declaration or sibling export is the Actus visibility mechanism.
There is no other word for it, and there are no header files. A field has no
visibility of its own; it follows the declared facade and type contract.

This rule has two scopes. In external consumer code, `open` is an import item
inside `import { ... };`. In a canonical directory facade, `open sibling;`
remains the public re-export declaration. Facade re-exports are not external
consumer imports and remain valid for every public child or sibling export.

The public surface is transitive through canonical facades:

```text
app/app.act                open runtime;
app/runtime/runtime.act    open fabric;
app/runtime/fabric.act     open struct Fabric;
```

An external `import app;` can use the opened `Fabric` declaration through the
facade chain. It does not need a separate import for `fabric` or a separate
import for each opened declaration. This applies equally to opened verbs,
enums, structs, packs, constants, roles, performances, serializable
declarations, and external verbs.

### 17.5 Hierarchical facades

When a module grows beyond a single responsibility, use nested canonical
facades instead of making implementation files independently importable:

```text
src/control/control.act
src/control/runtime/runtime.act
src/control/runtime/safety.act
```

`control.act` may contain `open runtime;`, and `runtime.act` may contain
`open safety;`. External code imports only `control`. Every child directory
must contain a matching `<directory>/<directory>.act` facade. Child siblings
share internal scope, while only declarations explicitly opened through the
facade chain are public.

Application code usually imports the parent, `import control;`. It may also
import an opened child directly, `import control::runtime;`, when every facade
from `control` down to `runtime` opens the next directory (ADR-0110). The
import binds to the owning unit `control` under the name `runtime`, and only the
child's exports are reachable through it; the child is not loaded as a second
unit, so its declarations keep one identity. A child directory that a facade
does not open is rejected with `E1108`, a path segment that is not a child
directory with `E1158` or `E1100`, and a name the child does not export with
`E1119` (`runtime::name`) or `E1159` (a selection). Implementation files such
as `import control::runtime::safety;` and facade filenames such as
`import control::runtime::runtime;` are not modules and cannot be imported.
Keep the hierarchy target-neutral and responsibility-oriented; filesystem
enumeration must never silently widen the public namespace.
