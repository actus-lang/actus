# Phase 58: Native C Interoperability with Actus Guarantees

## Status: Planned

Step 1 of the order below (building C and exporting headers) is planned for
0.9.0. Steps 2 to 5 are planned for 0.10.0, after MIRA (ADR-0148), because the
generated safe layer builds on the ownership and cleanup it decides.

C has the largest body of systems libraries there is: SQLite, zlib, libcurl,
OpenSSL, CMSIS and vendor HALs, flight-control and sensor drivers. A systems
language that wants an ecosystem has to use them without asking anyone to
rewrite them, and has to let a C project move to it one file at a time.

Actus can already call C, but only by hand and only narrowly:

- **Every foreign verb is written by hand.** `unsafe extern "C" verb ...;`
  (ADR 0001) declares one symbol at a time. Nothing reads a C header, so a
  binding can drift from the library it describes and nobody notices.
- **The ABI is tiny.** `Int` as `int32_t` (ADR-0022) and `Buffer` as an
  opaque pointer.
  Strings, structs, pointers to structs, callbacks, enums, error codes and
  out-parameters have no representation.
- **Ownership stops at the boundary.** A C handle comes back as an opaque
  pointer. Nothing says which function releases it, so the cleanup rules of
  ADR-0125 cannot reach it, and a leak or a double close is the programmer's
  problem again.
- **C sources cannot be built.** A package cannot carry `.c` files, so a C
  library must be prebuilt for every target by other tools, which is hardest
  exactly where Actus is meant to run: freestanding Cortex-M targets.
- **C cannot call Actus easily.** ADR-0038 (header export) is proposed but
  not implemented, so a C project cannot adopt Actus gradually.

Zig made C interoperability natural: it reads headers and compiles C. It does
not make C safe, because Zig has no ownership. Actus can do both: read C as
naturally as Zig, and then hold C libraries to the same ownership, cleanup,
effect and audit rules as Actus code. Every gain must keep what makes Actus
fit for aviation work: nothing hidden, every boundary visible, every claim
checked or listed for review.

## Principles

1. **Natural to use.** A C header is imported, not transcribed. A C library
   is built by `actus build` for any target Actus supports.
2. **Two layers.** What comes from a header is the *raw* layer: exact C
   types, callable only inside an explicitly marked unsafe boundary. Ordinary
   Actus code uses the *safe* layer, which follows every Actus rule.
3. **Contracts, not guesses.** C does not say who owns a pointer, which
   function releases it or what an error code means. The programmer states
   it once, in a contract, and the compiler derives the safe layer from it.
   Nothing about ownership is inferred from names or conventions.
4. **Every trust boundary is listed.** A contract is a claim the compiler
   cannot prove about C code. Actus makes every such claim visible, tests it
   where it can, and lists it for review (`actus audit`, also through MCP).

## Goals

1. **Build C sources (`zig cc` equivalent).** A package lists C sources and
   include paths in `Actus.toml` (for example a `[c]` table with `sources`,
   `include`, `defines`). `actus build` compiles them with the bundled clang
   for the active target, Cortex-M included, and links them with the Actus
   objects. Flags are explicit and recorded; no host compiler or environment
   variable is read implicitly. The lockfile records the hashes of the C
   sources it built.

2. **Export Actus to C (finish ADR-0038).** `actus build --emit header`
   writes a deterministic `.h` for the package's exported verbs, packs and
   `repr(C)` types, with the manifest ADR-0038 describes. A C project can
   replace one file with an Actus module and keep building. Roles appear in
   the header as comments and as `const` where they map to it.

3. **Import C headers (the raw layer).** `import c "sqlite3.h";` (exact
   syntax decided in the ADR) reads the header with the bundled clang and
   presents functions, structs, unions, enums, constants and typedefs as an
   Actus module with exact C types (`c_int`, `c_size_t`, pointers, fixed
   arrays, function pointers). Translation is deterministic and cached by
   header hash.
   - Object-like macros that are constants are translated. Function-like
     and other macros that cannot be translated soundly are listed by name in
     a diagnostic, never silently dropped or guessed.
   - Raw verbs can be called only inside a marked unsafe boundary (an
     `unsafe` block or a module declared unsafe). Strict mode requires every
     raw call to sit in a verb with a structured contract docstring.

4. **C contracts and the generated safe layer.** A contract file next to the
   import, or `meta c_contract(...)` lines, states for each function what the
   header cannot:
   - the role of each parameter (`abs`, `ins`, `dat`, `erg`) and of
     out-parameters (`out x: erg Handle`);
   - which type is a resource handle and which function releases it
     (`release: sqlite3_close`);
   - how failure is reported (`returns_error: "!= SQLITE_OK"`, `errno`,
     `null`), and the error enum it maps to;
   - pointer and length pairs that form one buffer;
   - nullability (`Option`), lifetime of returned views (`view of: db`);
   - effects (`filesystem`, `allocation`, `blocking`, `network`).
   From the contracts the compiler generates the safe layer: every handle is
   a non-copy struct whose `perform Drop` calls the release function; error
   codes become `Result`; nullable pointers become `Option`; buffers become
   `abs Buffer` / `ins Buffer` views; returned views are tracked like any
   view (ADR-0046, #106). ADR-0124, ADR-0125 and ADR-0126 then hold for the C
   library as they do for Actus code: a handle moves, is never copied
   silently, and is released exactly once on every exit.
   Functions without a contract stay raw.

5. **Effects across the boundary.** A raw C call carries the effect
   `foreign` until its contract declares its real effects. Strict mode and
   `meta effect` budgets reject an undeclared foreign effect, so C code cannot
   bypass the effect system. Stack budgets (`meta stack_limit`) treat a C
   function without a declared stack bound as unbounded.

6. **`actus audit`.** One command lists every trust boundary of a package,
   machine-readably (`--format json`) and for people:
   - every raw C call and where it is;
   - every contract and the claims it makes (roles, release function, error
     mapping, effects, stack bound);
   - every untranslated macro and every C function used without a contract;
   - every `unsafe` boundary in Actus code and every `meta limitless`;
   - which claims are covered by a contract test and which are not.
   The report is deterministic and can be kept as a certification artifact.

7. **Audit through MCP.** `actus mcp` gains an `audit` tool that returns the
   same document, plus queries an agent needs to review a boundary: the
   contract of a C function, the raw declaration it came from, the safe
   verb generated from it, and the call sites of a raw verb. An agent can then
   find every boundary and weak point of a project, propose a missing
   contract or a contract test, and check a fix with `check` — through the
   same read-only server, writing nothing.

8. **Contract tests.** For each contract with a release function, the
   compiler can generate a native test that opens and releases the handle on
   every path (success, each error, early return) and runs under a memory
   checker on both back ends. A contract with no test is shown as untested by
   `actus audit`.

9. **First real library: SQLite.** A first-party `actus-sqlite` package built
   only with goals 1, 3, 4 and 8: SQLite's amalgamation compiled by
   `actus build`, its header imported, one contract file, and a safe API of
   connections, prepared statements and transactions — all `Drop` types. It
   is the measure of the design: if it needs hand-written glue, the design is
   not finished.

## Order

Each step is its own ADR and its own PR.

1. Goals 1 and 2: building C and exporting headers. Small, useful at once,
   and they make mixed C and Actus projects possible.
2. Goal 3: the raw import.
3. Goals 4 and 8: contracts, the generated safe layer and contract tests.
   This is where Actus goes beyond Zig.
4. Goals 5, 6 and 7: foreign effects, `actus audit`, and the MCP audit tool.
5. Goal 9: `actus-sqlite` as the acceptance project.

## Exit criteria

- A package with C sources builds for the host and for a Cortex-M target with
  the bundled toolchain only, reproducibly.
- A C program links a header emitted from an Actus package and calls it.
- `sqlite3.h` imports; every macro not translated is listed by name.
- `actus-sqlite` exposes a safe API generated from contracts; its native
  tests open, use and close connections and statements on every path with no
  leak and no invalid free under valgrind on both back ends.
- A raw call outside an unsafe boundary, a foreign effect not declared, and a
  handle used after release are each rejected with a catalog code and a
  checked example.
- `actus audit` and the MCP `audit` tool list every boundary of
  `actus-sqlite`, with the contract tests that cover them.

## Related

ADR 0001 (C FFI boundary), ADR-0038 (C header export, proposed),
ADR-0027 and ADR-0125 (cleanup), ADR-0046 (views), ADR-0124 (explicit
copies), ADR-0126 (scalars are values), ADR-0127 (machine-readable output and
the agent protocol), phase 57 (formal model).
