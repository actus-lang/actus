# Imports and module namespaces

Imports resolve through canonical facades. An import never grants access to a
private sibling or bypasses a parent facade. The preferred form binds a module
namespace explicitly, so the owner of each symbol remains visible at the call
site:

```actus compiles file=src/main.act
import config;

verb main() -> Int {
    return config::MAX_VALUE;
}
```

```actus file=src/config/config.act
"""The largest value that a reading may have."""
open const MAX_VALUE: Int = 100;
```

For nested application modules, keep the complete canonical path at the import
site and use the final path segment as the local namespace:

```actus fragment
import app::persistence::manifest;
import app::persistence::cache;

manifest::ManifestDescriptor;
cache::PageCache;
```

If two imported paths end in the same module name, assign explicit namespace
aliases:

```actus fragment
import app::persistence::cache as persistence_cache;
import other::cache as other_cache;

persistence_cache::PageCache;
other_cache::Cache;
```

## Import forms

The compiler accepts one import item or a unified import block. A plain import
binds the final module segment as a local namespace:

```actus fragment
import driver::i2c;

i2c::write(...);
```

Grouped imports are equivalent to separate namespace bindings and are useful
when several child modules come from one parent:

```actus fragment
import driver::{i2c, uart};

i2c::write(...);
uart::send(...);
```

An `as` clause aliases a module or namespace binding. It cannot rename an
individual verb, type, constant, enum variant, or field:

```actus fragment
import telemetry::uart as telem_uart;

telem_uart::send(...);
```

The complete form places all external imports in one block. `open` is allowed
there when an external consumer intentionally needs selected public
declarations in unqualified scope:

```actus fragment
import {
    driver::{i2c, uart},
    telemetry::uart as telem_uart,
    open sensors::imu,
    config { MAX_SPEED, MIN_VOLTAGE },
};
```

`driver::{i2c, uart}` creates the local namespace bindings `i2c` and `uart`.
Every name inside `::{...}` is a module, like every other segment of a path.
The alias applies only to the imported namespace. Grouped items are checked
independently, including their local names and source spans.

## Selecting declarations

A path names modules only. A declaration of a module is picked with braces
after the module, not with another `::` segment:

```actus compiles file=src/main.act
import { greeting { hello } };

verb main() -> Int {
    return hello(times: 2);
}
```

```actus file=src/greeting/greeting.act
"""Returns the number of greetings, one for each time."""
open verb hello(erg times: Int) -> Int {
    return times;
}
```

The selecting import brings `hello` into the unqualified scope of the file;
`greeting::hello(...)` also works. The exports of `greeting` that it does not
select are not reachable through this import at all: neither `wave(...)` nor
`greeting::wave(...)` names a declaration. Select every declaration the file
uses, or import the module with a plain `import greeting;` and qualify. A
selection can name only what the
module exports, and each name once; `import { greeting { helo } };` is
`E1159`, and the message offers `hello` when it is the one close name.

Writing the declaration as a path segment, `import greeting::hello;`, is
`E1158`: the message says that `hello` is a verb of `greeting`, not a module,
and gives the selecting import above. A file of a module is not a module
either: when `greeting` keeps `hello` in `greeting/words.act`,
`import greeting::words;` is `E1158` too, because the declarations of the file
belong to `greeting`. A segment that names nothing in the module is `E1100`.

## `import` and `open` scopes

In external consumer code, standalone `open module;` is not valid. Write
`import { open module };` instead. A plain `import module;` creates a namespace
binding; it does not inject the module's declarations into the surrounding
scope. This holds in every module, not only in the root module: an unqualified
spelling that only a plain import could supply is rejected with `E1119` in a
module of a package, and the message names the two fixes, `a::name` (preferred)
or `import { open a };`. A selecting import such as `import { a { name } };`
brings only the selected names into the unqualified scope.

Directory facades are a separate scope. Inside a canonical facade, `open`
remains the declaration used to re-export public declarations from sibling
files:

```actus compiles
open reader;
open writer;
```

This facade syntax is not an external consumer import and remains valid for
every public re-export. External qualified lookup always uses the imported
namespace and never depends on ambient facade state.

Within a nested module tree, an implementation consumer must use the complete
canonical import path when it depends on a sibling module. Do not use a
standalone `open sibling;` as a consumer import. Keep that form only in the
canonical parent facade when the sibling is intentionally re-exported:

```actus fragment
import parent::child;

child::validate(...);
```

If two sibling paths have the same final segment, alias both namespace
bindings explicitly:

```actus fragment
import parent::child as local_child;
import other::child as other_child;
```

For example, a consumer that uses declarations owned by three nested modules
declares those namespaces explicitly:

```actus fragment
import {
    parent::contract,
    parent::pipelines::direct,
    parent::transport::format,
};

contract::ReportFileError;
direct::run_metrics_to_report(...);
format::file_record_length(...);
```

This is the canonical consumer form. It replaces consumer-side `open
contract;`, `open direct;`, and `open format;`; it does not require changing
the implementation logic or making private verbs public. `open` remains
appropriate for declarations inside a canonical facade and for an explicit
`open` item inside a unified external import block.

## Binding and resolution rules

- Every path segment is resolved through the corresponding canonical facade.
- A child without its required canonical facade cannot be imported directly.
- Private declarations and filesystem paths are never importable.
- Repeating a local import binding is an error, including repeating the exact
  same path. Different paths may not share a final namespace or alias.
- An alias is a namespace alias only; it does not rename declarations.
- Qualified lookup is deterministic and independent of declaration order in the
  consuming file.

When migrating a consumer, change the consumer-side `open`, which ADR-0087
rejects for an external consumer:

```actus fragment
open config;
MAX_SPEED;
```

to a canonical namespace import:

```actus fragment
import parent::child;
child::MAX_SPEED;
```

If a consumer intentionally needs selected unqualified declarations, use the
explicit grouped form only at that boundary:

```actus fragment
import { open parent::child };
MAX_SPEED;
```

If an import fails, check the module directory, canonical facade filename,
facade export, declaration visibility, and package source root in that order.
Do not duplicate the implementation or add an unrelated wrapper to hide a
facade error.
