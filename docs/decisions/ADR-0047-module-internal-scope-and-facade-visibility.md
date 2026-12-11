# ADR-0047: Module-Internal Scope and Facade-Bounded Visibility

- Status: Implemented
- Date: 2026-09-29
- Scope: Actus module aggregation, semantic visibility, code generation, and
  standard-library implementation boundaries

## Context

Actus modules use a named facade as their public gateway. A directory module
contains one facade file and responsibility-specific sibling `.act` files. A
sibling declaration may be used by another declaration in the same module,
but only declarations deliberately exposed through the facade are part of the
module's external API.

This contract is especially important for the standard library. Public
wrappers such as `std::io` and `std::fs` must expose typed Actus operations,
while their implementation may depend on unsafe C-ABI bridges. The bridge is
an implementation detail: it may use raw pointers, platform statuses, or
backend-specific representations that must not become ordinary application
APIs.

The current aggregation model parses the facade and siblings into one
`Program`, computes the facade exports, and then flattens the selected
declarations into the importing program. That representation has two invalid
outcomes:

1. If private declarations are included, an importing program can call an
   internal helper or raw runtime bridge directly.
2. If private declarations are removed before semantic analysis, an exported
   wrapper can no longer resolve the private bridge used in its own body.

The failure is architectural, not a missing `open` keyword. Filtering names
after flattening cannot represent both the module's complete implementation
scope and its restricted external interface. Removing raw bridges from the
source is also not acceptable: the typed wrapper still needs a real runtime
boundary, and a facade must not become a collection of declarations that only
compiles in isolation.

The compiler therefore needs a first-class distinction between a module's
internal compilation unit and its public import interface.

## Decision

### Baseline recorded before implementation

Before the new module-unit boundary is implemented, the compiler has two
partial views of a module. The resolver discovers a canonical facade and its
siblings in deterministic order. `parse_module` parses the selected sources,
checks duplicate declaration identities, and flattens all declarations into a
single `Program`; this is the scope currently used for internal semantic
analysis. Consequently, an exported wrapper can resolve a private helper or
runtime bridge from an opened sibling.

`exports_module` independently computes the facade-facing export list by
requiring an opened sibling and an `open` declaration. `resolve_imports` then
copies only those exported declarations into the importing `Program`,
deduplicating repeated module paths. This protects current external lookup
from ordinary closed declarations, but it does not preserve a first-class
module implementation alongside its public interface. The missing distinction
is the architectural gap addressed by the following decision.

Gate 20.0 records this behavior with positive and negative fixtures in
`tests/modules/baseline.rs`. No compiler implementation is considered
complete until the later gates replace this flattened dual use with an
explicit internal compilation unit and importer-facing interface.

### Gate 20.1 representation

The first implementation step introduces `ModuleUnit` as a responsibility-
specific aggregation object. It contains a resolver-derived `ModuleIdentity`,
ordered `ModuleSource` records for the canonical facade and opened siblings,
the complete internal `Program`, and a separate `ModuleExports` table. Each
source record retains its path, facade/sibling identity, and parsed program;
the identity also contains a normalized source-path key for deterministic
repeated loads. Existing parsing and import behavior remains unchanged while
later gates migrate semantic analysis and code generation to this boundary.

Gate 20.2 makes the internal semantic analyzer consume that implementation
program directly. Private helpers and unsafe runtime bridge declarations are
therefore resolved within the module unit, while the public export table stays
out of the internal namespace. Unresolved internal references fail before
code generation. Cyclic importer graphs remain an interface-resolution
concern for the next gate and are not treated as sibling-scope declarations.

Gate 20.3 adds importer-side visibility validation before semantic analysis.
Calls to closed helpers or raw runtime bridges, construction of closed struct
types, and exported signatures that mention private types or role bounds are
rejected with stable `E1109` diagnostics that identify the module and canonical
facade. The compilation-unit loader validates nested generic and result
positions before exposing the public interface.

### 1. Introduce a module compilation unit boundary

Module aggregation shall produce a logical module unit with at least these
responsibilities:

- retain the facade and all selected sibling sources with source provenance;
- retain the complete declaration set needed to analyze the module internally;
- compute a separate public export table from the facade's explicit exports;
- preserve module identity for diagnostics, caching, semantic analysis, and
  code generation;
- expose only the public export table to importing programs.

The exact Rust data structure is an implementation detail, but the boundary
must be explicit. A single flattened `Program` must not be used as both the
module implementation and the external interface.

### 2. Define the internal module scope

The internal scope contains declarations from the module facade and the
sibling files that the facade opens. Declarations in that scope may refer to
one another according to normal Actus declaration and phase rules.

This scope is used to:

- resolve public wrapper bodies;
- resolve private helpers and unsafe runtime bridges;
- validate types, ownership roles, cleanup, and calls;
- record source spans and declaration provenance;
- prepare the complete implementation unit for code generation.

Internal visibility does not make a declaration public. It only defines what
the module implementation may use while it is compiled as a unit.

### 3. Define the public facade interface

The public interface contains only declarations explicitly exported by the
facade contract:

- a sibling is externally eligible only when the canonical facade opens it;
- a declaration is externally eligible only when it is itself `open` under
  the applicable Actus declaration rules;
- a declaration marked `open` in the facade file itself is exported exactly
  like an `open` declaration of an opened sibling, and a single-file module,
  whose file is its own facade, exports its `open` declarations;
- declarations not present in the public export table are not visible to an
  importing source file;
- an `open unsafe extern "C"` bridge is implementation-private by default;
  it does not become a public Actus operation merely because its declaration
  has an ABI boundary;
- typed public wrappers remain public when the facade explicitly exports them.

The interface must carry enough signature information for caller-side type
checking, ownership-role checking, generic checking, and documentation/LSP
features. It must not carry private implementation bodies into the caller's
namespace.

### 4. Separate module analysis from importer analysis

The compiler shall analyze a module unit in two related but distinct views:

1. Analyze the module implementation against its complete internal scope.
2. Analyze the importing source against the module's public interface only.

An imported public declaration may be called, typed, borrowed, moved, or
matched according to its public contract. Its body is not re-resolved against
the caller's scope. Private names referenced by that body are satisfied by
the already-validated module implementation unit.

This preserves the one-directional compiler pipeline:

```text
lexer -> parser -> ast -> semantic -> codegen
```

Module aggregation supplies compilation units and interfaces; it does not
move ownership checking into the parser or make code generation repair an
invalid semantic scope.

### 5. Make private access a deterministic semantic error

An importing program that names a private module declaration must be rejected
before code generation. The diagnostic must identify:

- the requested symbol;
- the imported module;
- the fact that the symbol is not exported by the canonical facade;
- the public facade or exported replacement when one exists.

The implementation allocates the stable module-visibility diagnostic `E1109`
immediately after the resolver/source range (`E1100`–`E1108`). The code
must be represented in the diagnostic model independently from terminal
rendering and must be deterministic across CLI and LSP consumers.

The compiler must reject direct access to private helpers, raw C-ABI bridges,
private types, and private constants. It must not silently promote them,
duplicate them into the facade, or defer the failure to linking.

### 6. Emit the module implementation, not the private interface

Code generation shall receive the validated module implementation unit. It may
emit the internal functions, declarations, and bridge references required by
public wrappers, while the importer receives only the public interface.

The C ABI remains a runtime boundary, not an Actus visibility escape hatch:

- raw bridge symbols keep their documented ABI and status contracts;
- typed Actus wrappers translate raw statuses into `Result` or other public
  types before crossing the library API boundary;
- code generation must not expose a private bridge as an application-level
  declaration merely because a linker symbol exists;
- duplicate implementation emission must be prevented when several callers
  import the same module.

### 7. Apply the rule consistently to tooling

The same two views apply to language tooling:

- completion and hover outside a module show only public facade exports;
- definition lookup resolves public symbols to their exported declaration and
  may follow the implementation body only as an internal navigation result;
- completion and definition lookup inside a module may include private
  siblings and bridges where the source location has internal access;
- semantic tokens must not classify a private bridge as a public standard
  library API in an importing file;
- unsaved overlays must rebuild the affected module unit and its interface
  deterministically.

### 8. Test-only internal friend scope (superseded by ADR-0121)

This section is superseded by ADR-0121: module tests live in a `tests` directory
next to their module, project tests see only open declarations, and `--mirror`
is removed.

`meta test` is a test-runner capability, not a production visibility escape
hatch. A test file under a mirrored `tests/<path>.act` location may be paired
with `src/<path>.act` or its canonical facade. During test compilation the
runner adds the selected test declarations to that module's implementation
program, so the test can exercise private helpers without adding `open`
exports or public imports. The resulting test artifact is temporary and does
not alter the module's public export table or ordinary importer analysis.

The runner supports Rust-style focused selection: a positional substring
filter, `--module`, `--file`, `--exact`, and `--list`. `--mirror` validates the
tests-to-source correspondence explicitly. Filters only select discovered
tests; they never alter semantic visibility or production code generation.

### 2026-12-09: a private type written through its module (bug #247)

A file that imports module `m` without `open` writes the declarations of `m`
through its namespace, `m::Secret`. When `Secret` is not exported, the
qualified spelling was not recognised as the private type: the check compared
`m::Secret` with the private name `Secret` and let it pass, and name
resolution then reported an unknown type (`E1023`), or in some places an
unrelated error: a cast target `E1090`, a pattern `E1048`, a role bound or a
`perform` header `E1056`. The unqualified spelling `Secret` was reported as
private (`E1109`). The participant is the same declaration in both spellings,
so the rule cannot depend on the spelling.

[REQ-MOD-0020] A struct, enum, pack or role that an imported module does not
export is rejected with `E1109`, with the same message, whether it is written
unqualified or through the importer's namespace for that module (`m::Secret`,
or `q::Secret` under `import m as q`), in every type position: the declared
type of an owner or of a loop binding, a parameter, a return type, a field, a
variant payload, a generic bound, a type argument of a generic call, a cast
target, a struct literal, a variant pattern and a `perform` header. A type argument of a
constructor target is rejected with `E1109` when it is written through the
importer's namespace. A qualifier that is not the importer's namespace for that
module is left to name resolution.

The code of these rejected programs changes to `E1109`; for the declared type
of an owner the location moves from the type to the statement, where the
unqualified spelling is reported. In the type arguments of a constructor
target, `Option[m::Secret].None` and `Result[Int, m::Secret].Ok(1)`, only the
qualified spelling is checked: the unqualified `Option[Secret].None` was never
checked there and may name the importer's own `Secret`, so it keeps its
current result. No program changes from accepted to rejected or back.

### 2026-12-09: the importer's own declaration of a private name (bug #254)

A file that declares `enum Secret` and imports a module `m` with a private
`Secret` wrote `Secret.Mine` and was rejected with `E1109`: the check compared
every unqualified name with the private names of `m`, without asking which
declaration the name resolves to. A plain import binds only the namespace
`m` (REQ-MOD-0001), so the unqualified `Secret` takes part in the action as the
importer's own value of its own type; the private declaration of `m` never
takes part.

[REQ-MOD-0021] An unqualified name of a struct, enum, pack, role or constant
that the importer declares itself names that declaration, and is never
reported as a private declaration of an imported module (`E1109`), even when
that module has a private declaration of the same name. The name of a type of
the language is such a name of every program. A name written through
the importer's namespace for the module, `m::Secret`, names the module's
declaration and stays `E1109` under REQ-MOD-0020, as does an unqualified name
that the importer does not declare.

Newly accepted: a file that declares its own type or constant of the name of a
private declaration of a module it imports, and uses it unqualified, in an
expression (`Secret.Mine`, `Hush { a: 1, }`, `K`), a declared type, a
parameter, a return type, a field, a variant payload, a variant pattern, a
generic bound or a `perform` header. Such a file was rejected with `E1109`.
Where the program is wrong for another reason, it now reports that reason: a
cast `1 as Secret` is `E1090` and a range binding `for erg i: Secret in ..` is
`E1025`. No program changes from accepted to rejected.

## Invariants

1. A facade is the only external gateway to a directory module.
2. Sibling declarations share an internal module scope, not the caller's
   scope.
3. Only explicit facade exports cross the module boundary.
4. Public wrapper bodies resolve private dependencies inside their own module
   unit.
5. Private names cannot be called, imported, constructed, or used in public
   signatures by external source files.
6. Visibility is decided during semantic analysis, never inferred or repaired
   by code generation.
7. Module diagnostics retain source provenance and are independent of their
   renderer.
8. Raw C-ABI status values do not leak through typed standard-library APIs.
9. Repeated imports produce deterministic interfaces and do not duplicate
   generated implementation symbols.
10. The rule applies equally to ordinary modules, standard-library modules,
    overlays, tests, and LSP analysis.
11. Test-only internal access is available only through the test runner's
    mirrored compilation path and never through ordinary imports.

## Compatibility and migration

Existing public Actus APIs remain compatible when their declarations are
already exported through the canonical facade. The migration changes only
incorrectly exposed implementation details:

- direct application calls to private bridges become explicit compiler
  errors;
- standard-library wrappers keep their public signatures and gain a valid
  internal resolution context;
- no C ABI symbol needs to be renamed solely because its Actus declaration
  becomes private;
- source files that intentionally need a raw bridge must use an explicitly
  accepted interop API rather than relying on accidental module flattening.

The Alpha compatibility policy treats accidental private-symbol access as an
invalid program, not as a supported public API. Documentation and migration
notes must identify the typed facade operation that replaces each rejected
raw bridge use.

## Alternatives considered

### Export every parsed declaration

Rejected. It makes unsafe runtime bridges and implementation helpers public,
leaks raw statuses and backend details, and violates the facade contract.

### Remove private declarations before analyzing the module

Rejected. Public wrappers then cannot resolve their legitimate internal
dependencies, producing false semantic errors or encouraging duplicated
facade declarations.

### Hide names by prefix or filename convention

Rejected. Names such as `actus_*` and file placement are not a visibility
model. They are brittle, cannot express future module APIs, and would put
semantic policy into ad-hoc string matching.

### Solve the problem only in the LSP or CLI

Rejected. Visibility is a compiler semantic rule and must be enforced for
every frontend, build mode, test runner, and code-generation entry point.

### Duplicate private bridge declarations in each public wrapper

Rejected. It creates multiple sources of truth, risks ABI drift, and hides the
actual module boundary instead of representing it.

## Implementation gates

1. **Module unit representation:** add internal declaration storage, public
   interface storage, source provenance, and deterministic module identity.
2. **Internal semantic scope:** analyze facade and opened siblings together so
   private helpers and runtime bridges resolve correctly.
3. **Public import interface:** import only exported signatures and preserve
   ownership, generic, and result contracts without importing private bodies.
4. **Visibility diagnostics:** add accepted and rejected cases for private
   calls, private types, and private signature leaks.
5. **Implementation code generation:** emit internal dependencies once and
   validate link symbols without exposing them to callers.
6. **Standard-library migration:** make `std::io`, `std::fs`, and `std::path`
   pass through typed public wrappers while raw bridges remain internal.
7. **LSP and regression matrix:** update completion, hover, definition,
   overlays, CLI checks, application tests, and documentation tests.

## Acceptance criteria

The ADR is implemented when all of the following are true:

- an exported standard-library wrapper compiles while using a private bridge;
- an external source file cannot call that bridge directly;
- a private helper cannot leak through a public signature;
- facade exports remain callable with correct ownership and error contracts;
- code generation emits the required implementation exactly once;
- CLI, native execution, LSP, and negative semantic tests agree on visibility;
- source limits, formatting, Clippy, tests, and documentation checks pass;
- the corresponding Phase 19 visibility checkbox is marked only after these
  tests provide real evidence.

## References

- `AGENTS.md`, Actus module facade and one-directional pipeline rules
- ADR-0018, module and facade architecture
- ADR-0022, typed runtime and C-ABI boundaries
- ADR-0041, strict Actus conformance
- ADR-0045, Alpha core and application readiness
- `src/modules/aggregation/parsing.rs`
- `src/modules/aggregation/exports.rs`
- `src/modules/aggregation/analysis.rs`
- `tests/modules.rs` and `tests/applications.rs`
