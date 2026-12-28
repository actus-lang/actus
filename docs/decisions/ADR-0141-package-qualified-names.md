# ADR-0141: Package-Qualified Names

## Status

Accepted. The owner took all eight decisions listed under "Decisions taken
(2026-12-05)". Steps 0 to 5 of the step plan are implemented and tested; no
step is open.
The rules are labelled [D1] to [D12]; each gets its `REQ-` identifiers in the
step that implements it. See "Implementation status" for what is done, with its
commits, rules and tests. Every "today" outcome below was produced by
`target/debug/actus` built at `1ccc03cd`, before step 0; the programs that
step 0 changed are marked. Every "proposed" outcome is derived from this
decision; the programs of steps 0 to 2 were run on both native backends when
those steps were committed.

## Context

### The rule today

ADR-0110 and `E1110` make a program one unit in which a declaration name is
unique, even across modules that are used with different qualifiers. Two
modules that export a verb, struct, enum or constant of one name collide, even
when the program never uses either of them unqualified, and even when the
second declaration is the program's own (`verb frame` in `main.act` and
`frame` in an imported module). Two **identical** declarations are accepted;
that exemption was written for `extern "C"` (one C symbol declared twice).

ADR-0139 (package registry, phase 1 limitations) accepts two packages from
different owners under two local names (REQ-PKG-0008, REQ-PKG-0038), but a
program that uses both is rejected as soon as both declare a verb `frame`. Its
limitations also say that the local name of a path dependency still names a
module of the package, while the local name of a registry dependency names the
package as a whole, and that package-qualified identities are planned in a
separate ADR. This is that ADR.

### Why ADR-0110 chose one name per program

The written reasons are thin; the decision is a guard that was kept.

- `E1110` was introduced by `cf3d241d` (Gate 20.4, 2026-09-29) as
  "deterministic native symbol collision across module implementations": when
  each module became its own native object, two modules defining one symbol
  would have reached the linker ambiguously. It was a guard against a link
  failure, not a language rule about names.
- ADR-0110 (section "Declaration identity") states the consequence and defers
  the question: "Within one program every declaration name is unique (E1106,
  E1110), so the unit path already identifies a declaration without ambiguity;
  the directory module is a scope attribute, not a part of the identity" and
  "A unit still rejects one declaration name in two of its directories; making
  names directory-scoped would change declaration identity and native symbols
  and needs a separate decision."
- ADR-0108 (canonical declaration identity) keeps the rule on purpose: "The
  E1110 namespace rule is unchanged. Relaxing or changing that rule is a
  separate language decision", and rejects keying codegen by the short name
  "because it makes codegen correctness depend on the E1110 namespace rule".
  ADR-0068 asks that "distinct declarations with the same source name must
  remain distinct" in the native symbol binding table, and allows the
  unique-source fallback only for one unambiguous symbol.
- ADR-0087 (qualified import namespaces) already says the call site should show
  which module owns a symbol, and that `a::name` is preferred to an `open`;
  nothing in it needs one name per program.
- ADR-0004 separates package, module and unit; none of the three is part of a
  declaration's name today.

What the code relies on (all at `1ccc03cd`):

- **Semantic keys are spellings.** `src/semantic/analyzer/state.rs` keeps
  `signatures`, `constants`, `struct_types`, `pack_types`, `enum_types` and
  `role_types` in `HashMap<String, _>` keyed by the name as the aggregated
  caller program spells it. Non-test references: `struct_types` 41,
  `enum_types` 48, `pack_types` 18, `role_types` 7, `signatures` 38,
  `constants` 12, across about 40 files. Type comparison is by normalized
  spelling; ADR-0108 deferred identity-based comparison ("PR B3").
- **The caller program flattens imports.** `src/modules/aggregation/declarations.rs`
  (`append_public_declarations`) appends the exported declarations of each
  imported unit to the caller program. A verb of a plain import becomes an
  `ExternalVerbDecl` named `binding::name` with `native_symbol = name`; an
  `open` import appends the bare name. Structs, enums, packs, roles and
  constants are appended with their bare name in both cases, so two exporters
  of `Header` put two `Header` into one map.
- **The merge.** The same function drops a candidate when
  `has_identical_imported_declaration` finds a declaration with the same
  `export_identity` (kind, name) whose formatted text is equal
  (`declarations_are_identical_without_spans`), and `validate_symbol_collisions`
  (`src/modules/aggregation/plan/validation.rs`) accepts identical records and
  extern records with an equal contract. That is the only reason identical
  declarations are accepted.
- **Native symbols are already module-qualified.** A verb of the program is
  `actus_root__verb_helper`; a verb of an imported module is
  `actus_mod_4_left__verb_size` (`ModuleNamespace::symbol_prefix`,
  `SymbolIdentity`, `src/modules/aggregation/identity.rs`,
  `src/codegen/symbols/model.rs`). The prefix is the module path, whose first
  segment is the local name of the dependency or a directory of the program,
  so it is unique in a build (REQ-PKG-0038). Only the entry verb (`main`, or
  the manifest `entry`) and `extern "C"` declarations keep a raw name. There is
  no `meta export` attribute at this commit.
- **The call site does not name the provider.**
  `src/codegen/shared_lowering/expression/calls/resolution.rs` and
  `scalar_external_symbols` look a callee up in `BackendSymbolBindings`
  (`src/codegen/symbols/bindings.rs`) with the namespace of the **caller's**
  unit (`actus_root`) and the source name. That key never matches a binding,
  which is registered under the provider's prefix, so resolution always falls
  back to `unique_source`: the source name has exactly one symbol in the whole
  program. This is the dependency on the E1110 invariant. `Perform`
  declarations already carry the provider namespace
  (`module_import_namespace`); verbs and constants do not.
- **Generic code matches the last segment.** `llvm_module_bindings_with_policy`
  (`src/cli/build/emission/llvm.rs`) registers a specialization under
  `specialized_full.rsplit("::").next()`. ADR-0108 says the last segment of a
  spelling never selects a verb; this place does, and would be ambiguous for
  two generic verbs of one name.
- **ADR-0108 identity is already package + module path + name.**
  `DeclarationIdentity::Declaration(DeclarationPath { package, module_path,
  name })` (`src/ast/decl/types/model.rs`), key `package::module::name`. The package
  of a module is `module_package_identity`: `std` for `std::*`, the first path
  segment when it is a dependency key (that is, the local name), otherwise the
  identity of the root package (`src/modules/package_sources.rs`). Identity is
  used for type resolution, generic caches, layout lookup, object dependencies
  and internal mangling. It is **not** the key of the semantic maps above, and
  it is not used by `validate_symbol_collisions` or by the symbol lookup of
  calls. So the gap between today and "package + module path + name" is not the
  identity value: it is that the three consumers that decide acceptance (the
  collision check, the semantic maps and the call-site symbol lookup) still use
  the bare name.
- **Tools.** The package interface of ADR-0139 already keys declarations by
  `kind module::name` (`src/packages/interface/model.rs`), so it is unaffected.
  The language server and the MCP `signature` tool find a declaration by
  comparing `name` with the spelling under the cursor
  (`src/lsp/editor/definition/lookup.rs`, `signature_help/lookup.rs`,
  `src/mcp/tools/signature.rs`); they do not compare identities.

### Bug #187 (identical declarations)

With two modules `left` and `right` that each declare an identical
`open verb size() -> Int`, `check --strict` passes and the build fails with
`undefined reference to size`, with the LLVM and the Cranelift backend alike.
Cause: validation accepts the identical pair (above), the verbs get two
different symbols (`actus_mod_4_left__verb_size`, `actus_mod_5_right__verb_size`),
the call site looks the name up through `unique_source`, the two symbols for
one name make `unique_source` drop the entry
(`BackendSymbolBindings::new_with_unique_source_policy`, `remove(&source)`),
and the lookup falls through to the raw spelling `size`. The program was only
sound while a name had one symbol, and the identical exemption broke that
without anyone noticing, because for a struct or an extern the merge is
harmless.

## The argument from the model

A `verb` is an action. The values that take part in it are participants, each
in a role that the signature of the verb declares (`erg`, `abs`, `ins`,
`dat`), and the call site writes the role again (`f(x: dat b)`), the way a case
ending marks a noun in a sentence.

An action also has someone who offers it. `wire_home` offers a `frame`; `wire_work`
offers another `frame`. They are two actions: they may have different
participants, different roles for the participants they share, and different
effects on each of them. A call that writes `wire_home::frame(length: abs n)`
names one action; its participants and their roles are then those of that
signature, and the compiler checks the role written at the call against it.

Why a name alone is not enough to decide: the role marker at the call site is
checked against a signature. If two actions can answer to `frame(x: dat b)`, one
of them taking `x` as `dat` (handed over, `b` moved) and the other as `abs`
(observed, `b` unchanged), then the state of `b` after the call (active or
moved) depends on which action is meant. The compiler would have to pick one to
know the state of a participant. So the property that must hold is not "there
is one declaration named `frame` in the program". It is "every call names one
action". Ambiguity is a property of a call that does not say which action it
means, not of two declarations existing.

Consequences for the model, in its own terms:

- Participants and roles do not change. No value, role or state is added or
  removed by this decision, and the same call has the same roles in the same
  states before and after (`length: abs 1` is observed and unchanged in both
  `frame`s). Scalars still carry no role (ADR-0126). This is a decision about
  how an action is named, not about who takes part in it.
- The name of an action is the one who offers it plus its name:
  package, module path, name. That is already the identity of ADR-0108.
- The qualifier belongs to the call site, as the role marker does. `a::f(x: dat b)`
  says who offers the action and what role `b` has in it.
- An `open` is a request to write the name without the qualifier. It is an
  offer the reader accepts for one name. When two opened offers carry one name,
  the call does not say which action is meant, and the error is at the call.
- Nothing is added to types: no reference type, no lifetime, no annotation. The
  qualifier is part of the name of the declaration, as a module path already is.

Comparison, not reason: Rust and Go resolve `a::f` and `a.f` the same way, and
Rust reports a glob-import ambiguity at the use, not at the import; C has one
flat link namespace and relies on prefixes. None of this decides the rules
below; the model above does.

No drift is reported: the decision keeps roles on participants, adds no type
syntax and describes actions by who offers them.

## Decision (proposed)

[D1] **Identity.** The identity of a declaration (verb, struct, enum, pack,
role, constant) is its package identity, its module path and its name
(ADR-0108, unchanged as a value). The package identity is the local name of the
package in the build (REQ-PKG-0038 makes it unique), `std` for the compiler
standard library, and the identity of the root package for the program's own
sources. It is the key of every table that today uses the bare name: the
semantic maps, the aggregated caller program, the collision check and the symbol
lookup of a call.

[D2] **Coexistence.** Two declarations of one name in different packages or
different modules may coexist, including a declaration of the program's own
module and one of an imported module. Inside one module (all files of one
directory) a name stays unique (`E1106`, `E1117`). A module's own declaration
never shadows an opened export of the same name (D4); the documentation advises
calling the verbs of other packages qualified.

[D3] **Qualified use.** `binding::name`, in value, call and type position,
names exactly one declaration: the one that `binding` reaches (ADR-0087; the
binding is unique per file, `E1115`). `E1119` still decides whether the name is
reachable through that binding.

[D4] **Ambiguous unqualified use.** An unqualified spelling that more than one
declaration reachable in the module can mean (through `open` or selecting
imports, or an own declaration and an opened one) is an error at that spelling.
The message names every candidate by package, module and name, and gives the
fix (`binding::name` for the intended one). It is reported by the scope check
(`src/modules/aggregation/scope/check.rs`, `check_name`, where the suppliers of
a name are already collected) before declaration annotation, like `E1119`, so
`check`, `build`, `test` and the language server agree. Having two candidates
without writing the name unqualified is not an error. Proposed code: `E1155`
("ambiguous unqualified name"; the next free code at this commit, decided by the
owner).

- [REQ-MOD-0007] An unqualified spelling of a verb or a constant that two offers
  can answer is `E1155` at the spelling, in the program's own file and in every
  module of a unit alike. The offers are a declaration of the module itself (an
  own declaration never hides an opened one) and the exports of the other units
  that an `open` import, or an import that selects the name, written in that
  module brings in. The message names every offering module and gives the
  qualified spelling of each. Two offers without an unqualified use, a plain
  import, and a qualified use are not errors. Two `extern "C"` declarations of
  one C symbol are one declaration and not offers. Structs, enums and packs are
  offers too (REQ-MOD-0012), and so are roles (REQ-MOD-0013).

- [REQ-MOD-0008] Two verbs written in Actus of one name in different modules or
  packages are two declarations, whatever their text. Neither is merged into the
  other and neither is rejected: each has its own native symbol, and a call names
  the one it resolves to. A verb of a module and a verb of the program itself
  coexist the same way. The stopgap REQ-MOD-0006 of ADR-0110 is retired by this
  rule.
- [REQ-MOD-0026] A call names one verb, and it is resolved in the module that
  writes it: an unqualified name is the verb that the module declares, opens or
  selects, and a path is the verb of the module that it leads to. A verb of a
  module that is imported as a namespace takes no part in an unqualified call,
  and no other verb of the same name answers for one that is not there. The
  signature of a verb names the types of the module that declares the verb,
  whichever program reaches it.
  (2026-12-10: the body of a verb of the program was also checked inside every
  module that the program imports, where an unqualified call found the verb of
  that module: `import { open a, m, }` with `a::go(x)` and `m::go(v)` made
  `go(x: 3)` an `E1012`. Such programs are accepted.)
  (2026-12-11: an alias names the module that it is written for, also when a
  module that is imported binds that name itself: with
  `import { fastlog as log, };` and a `fastlog` that imports a module `log`,
  `log::put(..)` called the `put` of `log`. What a module imports is no
  declaration of the program that imports the module: the program knows only the
  types and the roles, which a signature can name. An `open` import does not
  offer a private declaration, so a module that declares a `Cell` and opens
  another with a private `Cell` names its own, and `Option` is the one of the
  language beside a module with an `Option` that the program does not open. The
  files of a module and of its child modules are one unit, so two of them that
  bind one name to two modules are `E1115`: the calls of one of them reached the
  module of the other.)
- [REQ-MOD-0009] A C symbol has one meaning in a program. Two `extern "C"`
  declarations of one C symbol are one declaration only when their ownership
  roles, types and return type are identical; otherwise the program is rejected
  with `E1110`, naming the symbol and both modules. (Retired for structs, enums
  and packs by REQ-MOD-0011 and for roles by REQ-MOD-0013: they are two declarations;
  only a C symbol is rejected.)
- [REQ-MOD-0010] Two constants of one name in different modules or packages, or
  a constant of the program and one of a module, are two constants, whatever
  their value. An imported constant is a declaration of its provider: under a
  namespace it is `binding::NAME`, the initializer of an imported constant names
  the constants of its own module and never those of the program or of another
  module, and a name is looked up as written and never reduced to the member of
  another module. An opened constant keeps its bare name, and a bare name that
  the program or an earlier opened module already holds is not taken again (an
  unqualified use of it is `E1155`). A plain import brings no unqualified
  constant (REQ-MOD-0001). The bare member name is never a constant a program may write.
  Retired by REQ-MOD-0014 (step 3.7): the sentence that let a type or a pack
  offset find a constant of its own module by the bare member name when the
  declaration reached another program without its qualifier, and rejected it
  (`E1083`) when two constants shared the name. It was a limit of the phase
  before the type step, not a rule.

[D5] **Identical declarations are never merged.** Two declarations of a verb,
struct, enum, pack, role or constant in different modules are two declarations,
whatever their text. `has_identical_imported_declaration` and the identical
exemption of `validate_symbol_collisions` end for these kinds. A struct or enum
written twice is two types; `wire_home::Header` and `wire_work::Header` are not
interchangeable, and the mismatch is reported by the ordinary type rules.
Bug #187 is made a compile error at once by step 0 (the stopgap rule of ADR-0110:
identical verbs of two modules are `E1110`) and is removed
for good by D5 and D7 together.

- [REQ-TYPE-0025] A struct, enum, pack and role declaration carries the
  identity (package, module path, name) of the module that declares it, whatever
  binding, alias or facade reached it, and every position that names a type
  carries the identity of the declaration it names: field, payload, parameter,
  return and binding types, casts, generic arguments and bounds, struct
  literals, constructors, the enum of a variant pattern and the role of a
  `perform`. A spelling that no declaration answers carries the diagnostic
  identity `Unknown`; the compiler's own role `Drop` has no role type. This is
  step 3.1 of the type step and changes no outcome: it makes identity available
  to the later sub-steps of the type step (one spelling per identity and the
  coexistence of types of one name).

- [REQ-TYPE-0026] The name a type has in analysis, in code generation and in
  diagnostics is its bare name when the build holds exactly one struct, enum,
  pack or role of that name, and `<module path>::<name>` for each of them when
  two or more do. The program's own types (its root module) and a copy of a
  declaration into the program keep their bare name. (2026-12-10: a type with
  the name of a type of the language, such as `Buffer`, `Option` or `Boxed`, is
  always named by its module path, `<root>` for the program, because it is
  another type than the one the language declares; a message leaves `<root>::`
  out.) Two spellings of one
  declaration, a binding, an alias or a facade, are one spelling. Plan
  annotation writes this spelling into the declaration and into every use:
  field, payload, parameter, return and binding types, casts, generic
  arguments, constructors, struct literals, variant patterns and the role of a
  `perform`. The analysis and the layouts keep a spelling that is the name of a
  declaration of the program as it is written (`left::Header`), so two types of
  one name stay two types. (2026-12-11: a qualifier that named no declaration was
  dropped, and the name alone was looked up, so `io::Seeker` found the role
  `Seeker` of another module, and an instance of a generic verb took a type for
  another of its name. No path is cut down to its last name: a path that leads
  to no declaration is an error.) Steps 3.2 and 3.3 change no outcome,
  because no program can yet declare two types of one name (E1110); the later
  sub-steps accept them.

- [REQ-CG-0019] The object plan holds the struct, enum, pack and role
  declarations of a module by their identity: two types are two entries and one
  type is one entry, whatever the spelling plan annotation gave them, and a type
  that a module's imports export is found under the name its module wrote, not
  under its spelling. Step 3.4a changes no outcome, because no program can yet
  declare two types of one name; the object of a module that imports two modules
  with an identical enum holds both.

- [REQ-MOD-0014] A type position that names a constant (the capacity of an
  `Array`) and a pack field offset that names one take the value of the constant
  of the module that writes the name, found by identity in the scope of that
  module, never by a bare member name in the program that holds a copy of the
  declaration. The annotation folds the value into the position once, as if it
  had been written as a literal (an identity of kind `Const`); the initializer of
  the constant names the constants of its own module. A name that is no constant
  and a constant that has no value (a cycle, a call, a non-integer expression)
  stay as written, and whether the value is a valid capacity or offset is the
  analysis's question, as for a literal. The model argument: the capacity names
  a participant of the declaration (its module's constant), and the participant
  is the same one in every program that copies the declaration. A program that
  declares its own constant of the same name, and other modules that declare
  one, therefore change nothing (bug 193: a module's capacity or offset was read
  as the program's constant of that name).
- [REQ-CG-0020] A native symbol that names a struct, enum, pack or role that two
  modules declare (the target and the role of a performance, the vtable of a role
  for a type, the arguments of a generic instance) names it by its identity:
  `<package>::<module path inside the package>::<name>`, where `<package>` is the
  canonical identity of the package that holds the module (`<owner>/<name>` of a
  registry package, the manifest name of a path package and of the root package)
  and the alias a registry dependency was imported under is left out, as in
  REQ-CG-0018. The declaration identity of a type of a dependency names that
  canonical package, so two aliases of one package name one type. The local name
  an importer gave a package never changes a symbol, and a type with one
  declaration keeps its bare name in every symbol, so the symbols of such types,
  of the standard library and of programs without a shared name do not change.
  Step 3.6 changes no outcome of a program; it renames the symbols of the types
  that steps 3.4b and 3.5 let two modules declare.

- [REQ-MOD-0011] Structs, enums and packs of one name in different modules or
  packages, and one of the program together with one of a module, are two
  declarations whatever their text: neither is merged into the other and neither
  is rejected, and each keeps its identity in the caller, in the object of every
  module and in the layouts.
- [REQ-MOD-0012] An unqualified spelling of a struct, enum or pack that two
  offers can answer is `E1155` at the spelling, as for a verb or a constant
  (REQ-MOD-0007): the offers are a declaration of the module itself and the
  exports of the units that an `open` import, or an import that selects the name,
  brings in, and an own declaration never hides an opened one. The message names
  the offering modules and writes the qualified spelling of each.
- [REQ-TYPE-0027] Two types of one name in different modules or packages are
  two types, whatever their shape: a value of one is not a value of the other,
  and binding or passing it is the ordinary mismatch (`E1027`, `E1025`), which
  names the two types by their spelling (`wire_home::Header`, `wire_work::Header`).

- [REQ-MOD-0013] Roles of one name in different modules or packages are two
  roles whatever their text, and a `perform` and a `dynamic` parameter name the
  role by its identity: a copy of the `perform` of another module names its role
  and its target the way that module does, the dispatch tables are keyed by the
  spelling of the role (`Speaker`, or `wire_home::Speaker` when two modules
  declare one), and an unqualified role that two offers can answer is `E1155`
  (REQ-MOD-0012). One type may perform two roles of one name. This retires the
  role stopgap of `E1110`.

- [REQ-MOD-0027] A performance says what a participant does in a role. It
  belongs to the role and the type, whoever wrote it, so the program and every
  module know each performance that the program, its modules and its packages
  make of a role and for a type that they know, written with `open` or without:
  where a generic verb is given the type, by the call or by an argument, where
  the method is called and where the type is given for a `dynamic` participant.
  (2026-12-11: a performance without `open` was known only in its own module, so
  a type that a package performs a role for was `E1054`, `E1069` and `E1116`
  outside of the package.) An `open` performance is listed in the interface of
  its module.

- [REQ-MOD-0028] A generic verb is one action for the types that it is given, and
  it does not ask which module declares them: the module that declares the verb
  builds each instance, also for a private type of another module. The calls in
  its body mean what they mean in the module that writes them. A call
  `name(self: ROLE x, ...)` names the method of the role that bounds the type of
  `x`, also when the type performs another role with a method of that name.
  (2026-12-11: a private type stopped the build, or was taken for a type of the
  same name in the program, whose fields and drop contract then ran.)

- [REQ-MOD-0031] The place of a name says whether it names a type, a verb or a
  constant, and the name is looked up among the declarations of that kind alone.
  A type says what a participant is, a verb is the action it takes part in, and
  a constant is a value; a sentence never puts one where another stands. So a
  name written as a type is a struct, enum, pack or role, or the type of the
  language; a call names a verb, with written type arguments or without them;
  a capacity and a value name a constant. `Array[..]()` and `Arena[..]()`
  construct a participant and name no verb, and no verb has the name `Array` or
  `Arena` (REQ-TYPE-0092 in ADR-0134). The method of a role may have the
  name of an action of the language, such as `append`: the call that names its
  receiver with `self:` is the method, and has the result of the method.
  Declarations of two kinds may therefore share a name in one module, and a verb
  or a constant leaves a type of the language as it is, whichever module declares
  it. A name that two modules offer stays `E1155`, also when the two are of
  different kinds (REQ-MOD-0012). (2026-12-24: the three were looked up together.
  A verb or a constant named like a type, of the language or of the program, took
  the place of the type in an annotation, and a written generic call of a verb
  with an uppercase name was built as the instance of a type. 2026-12-25: beside a
  verb `Arena`, the value of `Arena[64]()` was taken for the result of the verb.)

[D6] **Native contracts keep their written name.** `extern "C"` declarations
name a C symbol, which has one meaning in the program. Two declarations of one C
symbol are one declaration only when their roles, types and return type are
identical (as today); otherwise `E1110`, with a message that says the C name is
shared and names both modules. This is the only remaining use of `E1110`; its
text and its catalog page are narrowed to it. A declaration written in Actus
never takes a C name.

[D7] **Symbols follow identity.** The native symbol of an Actus declaration is
derived from its canonical identity: the **canonical package identity**
(`<owner>/<name>` for a registry package, the manifest name for the root and for
a path package; `std` for the standard library), the module path inside that
package, and the name. It never contains the local alias a consumer chose in its
`Actus.toml`, so a symbol does not change when a consumer renames a dependency.
(Today the prefix is the module path as the consumer spells it, whose first
segment is the local alias; this changes in the verb step.) The entry verb keeps
its configured name. A call carries the symbol namespace of the
declaration it resolved to (as `Perform` does through `module_import_namespace`);
`unique_source` is not used to resolve a module verb or constant. A call whose
provider has no binding is an internal compiler error, never a raw name that
fails at link time. The generic specialization binding is keyed by identity,
not by the last segment of the spelling.

- [REQ-CG-0016] A call to a verb that another module unit defines names that
  unit: the declaration the caller sees carries the symbol prefix of its
  provider (`ExternalVerbDecl.provider_namespace`), and code generation takes the
  symbol the provider gave the verb. A source name that two units share never
  decides which unit a call means. A provider that has no symbol for the verb is
  a compiler error at code generation, never the raw source name left for the
  linker to reject. A declaration written as `extern "C"` has no provider: it
  names its C symbol.
- [REQ-CG-0018] The native symbol prefix of a module is
  `actus_mod_<package>[_<module path inside the package>]`, every part length
  delimited. `<package>` is the canonical identity of the package that holds the
  module: `std` for the standard library, `<owner>/<name>` of a registry package,
  the manifest name of a path package and of the root package. It is written with
  one injective encoding for every package: `_` is `_5f`, `-` is `_2d` and `/` is
  `_2f`, and every other allowed character stays as it is. Two different package
  identities therefore never share a prefix (`work/wire` is `work_2fwire`, a root
  package `work_2fwire` is `work_5f2fwire`, `app-main` is `app_2dmain`,
  `app_main` is `app_5fmain`); `std` has no character to encode. The path inside
  the package leaves out the key an importer gave the dependency: the key of a
  registry or a path dependency names the package as a whole (REQ-PKG-0070). A
  symbol therefore does not change when a consumer renames a dependency. The
  program's own root file keeps `actus_root`; an entry verb and an `extern "C"`
  name keep their written names. A program without a manifest has no package
  name, and its modules keep the prefix of their module path.
- [REQ-CG-0017] The native name of a generic specialization is built from the
  verb it specializes and the instance arguments, and the instance belongs to
  its verb by declaration identity. The spelling of the call that reached the
  instance (a qualifier, an alias, the last segment of the instance name) never
  names a specialization or selects its verb.

[D8] **One local-name rule for dependencies.** The key of a dependency in
`Actus.toml`, path or registry, names the package as a whole: `import <local>;`
reaches the library root of the package and `<local>::<module>` a module of it
(REQ-PKG-0008 for registry dependencies, extended to `path`). A path dependency
is a package with `[package] kind = "library"` and `src/lib.act` (ADR-0140);
there is no bridge for a path package that is not a library. The
standard library needs no entry: `runtime = "std"` supplies `std::<module>`
(`std` as a dependency key stays reserved, `E1800`).

- [REQ-PKG-0070] The key of a path dependency names the package as a whole, as the
  key of a registry dependency does (REQ-PKG-0008): `import <key>;` reaches the
  root file `lib.act` of the package, `<key>::<module>` a module of it, and the
  key is a valid module name (`E1800` at the dependency otherwise). The key is
  the name the importer gave the package; it never names a module of it, and no
  native symbol contains it (REQ-CG-0018, REQ-CG-0020). Retires the last
  sentence of REQ-PKG-0008. The library check of the package and
  the refusal of a path dependency on the compiler-owned standard library follow
  in the next steps. The registry side is unchanged: its package is checked when
  it is published (REQ-PKG-0062), and an archive without `lib.act` still fails at
  the import.
- [REQ-PKG-0071] A path dependency is a library package: `[package] kind =
  "library"` and the root file `lib.act` in its source root (ADR-0140), so that
  `import <key>;` has something to reach. A package that lacks either is `E1800`
  on `Actus.toml`, when the dependency graph is built: `check`, `lock` and the MCP
  `check` tool report it alike and `actus lock` writes nothing. The message names
  the key, the directory and what the package lacks, and does not bridge the old
  form (a module named like the key). The language server publishes no
  configuration failure on `Actus.toml` today, for this or any manifest error; its
  diagnostics for the importing file follow from the dependency not being loaded.
- [REQ-PKG-0072] The standard library of the compiler is no dependency of a
  manifest: a `path` dependency that points at it, under any key, is `E1800`, and
  `runtime = "std"` supplies `std::<module>`. The key `std` keeps its reserved
  message, which gains the same pointer.

[D9] **Diagnostics speak roles and actions.** `E1110` is narrowed to native
symbols (D6). `E1155` and `actus explain` describe the candidates as actions
offered by a package and module, and the fix as naming the action; they do not
use another language's terms. *Done:* the `E1155` message and its explain page
already speak this way (checked in 5.6); `E1110` was narrowed in 3.4b.

[D10] **Tools.** Hover, definition, signature help and the MCP `signature` tool
resolve by identity, and show the qualified name (`wire_home::frame`) when more
than one declaration of the spelling is in scope. *Done* in steps 5.1 to 5.5 and the
fixes after them; the rules follow.

- [REQ-DIAG-0016] A manifest or a lockfile that does not load is a failure of the
  analysis of the package of every document that belongs to it: the language
  server publishes it on the file that holds it (`Actus.toml` or `Actus.lock`),
  with the code `actus check` reports, and the documents of the package show no
  error that only follows from the dependencies that did not load (bug 194). The
  features that read other modules (hover and definition across modules,
  completion, the code lens) answer nothing while the configuration fails.
- [REQ-DIAG-0017] The language server analyzes a document as Actus source only
  when it is an `.act` file; a manifest, a lockfile or any other file a client
  sends gets no parse error.
- [REQ-DIAG-0018] The editor features that name a declaration resolve a place of a
  file to the declaration by its identity, from the programs the compiler
  annotated, and never by the spelling alone: the analysis of a package that checks
  holds an index of its structs, enums, packs, roles and verbs by identity (their
  file, the span of their name and their documentation) and of the places of every
  file that use them (a type position, a verb call, a struct literal). The place of
  a use is the name that is written there, with the module in front of it, and not
  the declaration or the type arguments around it. Two declarations of one spelling
  are two entries.
- [REQ-DIAG-0019] A use that several declarations answer has every candidate as its
  definition: Go to Definition on a name that two `open` imports offer answers each
  of them, and hover lists each offer with its module and the qualified spellings
  that say which one is meant. A name that has no one definition is not renamed and
  has no references.
- [REQ-DIAG-0020] A declaration whose name has a twin in the package is shown by its
  qualified name: `verb left::make(abs n: Int) -> left::Header`, `struct
  right::Header`. A declaration with no twin is shown as before.
- [REQ-DIAG-0021] Signature help of a call written after a module (`left::make(`)
  is the signature of the verb that the import bound as `left` exports, also while
  the text being typed does not parse (the imports of the program that last parsed
  are read). Its label and the types in it are qualified when the name has a twin
  in the package (`left::make(abs n: Int) -> left::Header`); otherwise they are
  plain. A call with no module before it is answered as before.
- [REQ-DIAG-0022] Member completion after `a.` offers the fields of the struct that
  the type of `a` names: for a type written after a module (`left::Header`) the
  struct that the import bound as `left` exports, for a type written alone the
  struct of the document and its sibling files, and when none of them declares it
  the struct that an `open` import exports. The detail of a field names the struct
  as written (`field of right::Header: ...`). The verbs that take such a struct as
  `self` are offered as a call qualified with the module when the type was.
- [REQ-DIAG-0036] The editor finds the callee of a call by the record that the
  analysis made of it (ADR-0148), and never by the name that the call writes. A
  verb of a module and the method of a role can have one name; which of them a
  call reaches depends on who performs the action. A call whose performer has a
  known type names the method that this type performs, and a call on a type
  parameter or a `dynamic` participant names the method as the role declares it.
  Definition, hover, signature help and the call hierarchy show exactly that
  callee. For a rename and for the references a method is one action, whoever
  performs it: its declaration in the role, each performance and each call of it
  are one name. The rename of a method needs every file that declares it to be
  open. The module in front of a name and `Self` lead to the declaration, but
  they are not its name: a rename leaves them as they are. The MCP tool `signature` lists the methods of roles beside the verbs of
  modules, each with its role and its performer.
- [REQ-DIAG-0037] A call without a record, in a text that does not check, outside a
  package or in a verb of another target, names every declaration that it can
  reach: a call that writes the participant `self` can name each method of that
  name that the file, the files of its module and the modules that it imports
  declare, beside the verb of that name. Definition, hover, signature help and the
  call hierarchy show all of them. No rename is offered while a place without a
  record can name the declaration or another one, and such a place is not among
  the references.

[D11] **Retired rule.** "A declaration name is unique in a program" (ADR-0110,
section "Declaration identity", and the E1106/E1110 wording around it) is
retired by this ADR. ADR-0108's sentence "The E1110 namespace rule is
unchanged" and the "Phase 1 limitations" of ADR-0139 are amended by reference.

[D12] **Compatibility.** Every program accepted today keeps its meaning, with
the exceptions of step 0 (identical declarations of two modules, accepted before,
are `E1110` until the verb and type steps) and: a program that relied on two identical type declarations being
one type (see "Programs whose outcome changes", P7) now has two types.
Programs rejected today by `E1110` between verbs, structs, enums, packs, roles
and constants of different modules are accepted if they name each use.

## Programs whose outcome changes

Each program is complete (all files). Common files for every project:
`Actus.toml` is

```toml
[package]
name = "<project>"
version = "0.1.0"
edition = "alpha"
entry = "main"

[build]
target = "host"
profile = "debug"
runtime = "std"
```

and `Actus.lock` is the one `actus new` writes (empty `package = []`). The
programs live in
`/tmp/claude-1000/-home-magradze-Projects-actus-project-actus/c8a2889a-70e6-4f7e-b861-48dc1e102532/scratchpad/pqn/<project>/`
(`run.sh <project>` runs `check --strict` and `run`).

### P1. Two modules with `frame`, both used qualified (project `s1`)

`src/main.act`

```actus
import wire_home;
import wire_work;

"""Calls the frame verb of each module by its qualified name and exits with their sum."""
verb main() -> Int {
    erg home: Int = wire_home::frame(length: abs 1);
    erg work: Int = wire_work::frame(length: abs 1);
    return home + work;
}
```

`src/wire_home/wire_home.act`

```actus
"""Facade of the wire_home module."""
open frame;
```

`src/wire_home/frame.act`

```actus
"""Frame of the home owner: prints a line and adds ten."""
open verb frame(abs length: Int) -> Int {
    println(string: "home frame");
    return length + 10;
}
```

`src/wire_work/wire_work.act` is the same facade with `wire_work`;
`src/wire_work/frame.act` prints `work frame` and adds twenty.

- Today, `check --strict` and `run`:
  `src/main.act: error[E1110] at 1:1: verb `frame` would collide between modules `wire_home` and `wire_work``, exit 1.
- Proposed: accepted. `run` prints `home frame`, `work frame`; process exit
  status 32 (11 + 21). Not executed.

### P2. The same two modules opened, unqualified `frame` (project `s2`)

Same `wire_home` and `wire_work` files as P1.

```actus
import { open wire_home, open wire_work };

"""Calls frame unqualified while two opened modules export a verb of that name."""
verb main() -> Int {
    return frame(length: abs 1);
}
```

- Today: the same `E1110` as P1, exit 1.
- Proposed: rejected at the call (D4), not at the declarations:
  ``src/main.act: error[E1155] at 5:12: `frame` names two actions: `wire_home::frame` (module `wire_home`) and `wire_work::frame` (module `wire_work`); write the one you mean, `wire_home::frame(...)` or `wire_work::frame(...)` ``.
  The same program with `import { wire_home, wire_work };` and no unqualified
  use is accepted. Selecting only one (`open wire_home` and plain
  `import wire_work`) is accepted and `frame` means `wire_home::frame`.

### P3. Identical `size` in two modules (project `s3`; `s3o`, `s3q` variants)

Step 0 changes the "today" outcome of P3 (and of P7, `s5`, and of any program
that declares an identical struct, enum or constant in two modules): after step
0 they are ``error[E1110] ... verb `size` would collide between modules `left`
and `right` `` at `check`, with the same text as for different declarations. The
"today" text below is the outcome at `1ccc03cd`.

`src/main.act`

```actus
import left;
import right;

"""Calls size through both modules and exits with the sum."""
verb main() -> Int {
    return left::size() + right::size();
}
```

`src/left/left.act`: `"""Facade of the left module."""` / `open size;`;
`src/left/size.act`

```actus
"""Size of one frame header in bytes."""
open verb size() -> Int {
    return 8;
}
```

`src/right/` is the same with `right` and an identical `size.act`.

- Today: `check --strict` passes (`checked ... successfully (strict)`), `run`
  fails: `error: cannot link `src/main.act`: linker `cc` failed with status 1:
  ... actus.module:(.text+0x2): undefined reference to `size'` (twice). The
  Cranelift backend fails the same way. Variant `s3q` (only `left::size()` is
  called, `right` is imported and identical) and variant `s3o`
  (`import { open left, open right }` and an unqualified `size()`) fail the same
  way at link time.
- Proposed: P3 is accepted; `run` exits with status 16. `s3q` is accepted, exit 8.
  `s3o` is rejected at the call with `E1155` naming `left::size` and
  `right::size`: identical text does not make them one action (D5). The program
  never reaches the linker in any case.

### P4. A struct, an enum and a constant of one name in two modules

P4a, project `s4a` (struct). `src/wire_home/header.act`:

```actus
"""Header of the home owner: a length."""
open struct Header {
    """Length of the frame in bytes."""
    length: Int,
}

"""Builds a home header."""
open verb home_header(abs length: Int) -> Header {
    return Header { length: length };
}
```

`src/wire_work/header.act` declares `Header { length: Int, flags: Int }` and
`work_header` returning `Header { length: length, flags: 3 }`; both facades are
`open header;` with a docstring. `src/main.act`:

```actus
import wire_home;
import wire_work;

"""Builds one header of each owner and returns the work flags."""
verb main() -> Int {
    erg home: wire_home::Header = wire_home::home_header(length: abs 1);
    erg work: wire_work::Header = wire_work::work_header(length: abs 2);
    return home.length + work.length + work.flags;
}
```

- Today: ``error[E1110] at 1:1: struct `Header` would collide between modules `wire_home` and `wire_work` ``, exit 1.
  (The same program with only `wire_home` checks and runs, status 1.)
- Proposed: accepted, exit status 6.

P4b, project `s4b` (enum): `wire_home::Kind { Data, Ack }`, `wire_work::Kind
{ Data, Ack, Nak }`, `main` binds `wire_home::Kind.Ack` and `wire_work::Kind.Nak`.
Today ``enum `Kind` would collide between modules ...``, exit 1. Proposed accepted, exit 0.

P4c, project `s4c` (constant): `open const LIMIT: Int = 10;` in `wire_home`,
`= 20` in `wire_work`, `main` returns `wire_home::LIMIT + wire_work::LIMIT`.
Today ``const `LIMIT` would collide between modules ...``, exit 1. Proposed accepted, exit 30.

### P5. A declaration of the program and one of an imported module (project `s9`)

```actus
import { open wire_home };

"""Frame of the program itself: adds one."""
verb frame(abs length: Int) -> Int {
    return length + 1;
}

"""Calls frame unqualified while the program and an opened module both declare it."""
verb main() -> Int {
    return frame(length: abs 1);
}
```

(`wire_home` as in P1.)

- Today: ``error[E1110] at 1:1: verb `frame` would collide between modules `<root>` and `wire_home` ``,
  exit 1. This is rejected even when `wire_home` is only imported with a plain
  `import` and `frame` is never used unqualified.
- Proposed: with the plain `import wire_home;` accepted; with `open wire_home`
  the unqualified `frame` is `E1155` naming `frame` of the program and
  `wire_home::frame`: an own declaration is one of the candidates and never
  shadows (D2, D4, decision 2).

### P6. Two `extern "C"` declarations of one C symbol (projects `s6`, `s6b`)

`src/left/bridge.act`: `open unsafe extern "C" verb shared_bridge(abs buffer: Buffer) -> Int;`;
`src/right/bridge.act`: the same with `ins buffer: Buffer`; facades `open bridge;`;
`main` is `verb main() -> Int { return 0; }` with `import left; import right;`.

- Today and proposed (D6): ``error[E1110] at 1:1: native symbol `shared_bridge` would collide between modules `left` and `right` ``,
  exit 1. Unchanged except for the narrowed explanation.
- With identical contracts (`s6b`, both `abs`): accepted today (exit 0) and
  proposed, one C symbol.

### P7. Two identical structs are two types (projects `s5`, `s5b`)

`wire_home` and `wire_work` each declare `open struct Header { length: Int }` and
a `*_header` verb. `s5` builds each header and uses it with its own qualifier:
accepted today (exit 3) and proposed (exit 3). `s5b`:

```actus
import wire_home;
import wire_work;

"""Stores a header built by the work module in a binding typed with the home Header."""
verb main() -> Int {
    erg mixed: wire_home::Header = wire_work::work_header(length: abs 2);
    return mixed.length;
}
```

- Today: accepted, exit 2 (the two `Header` were merged into one type).
- Proposed: rejected by the ordinary type mismatch (`wire_work::Header` where
  `wire_home::Header` is expected). This is the one accepted program that
  changes meaning (D12). The repository, std and the downstream application contain no such
  program (see Impact).

### P8. Path dependencies (projects `s7`, `s8`, `s10`, `s11`)

`s7`: two library packages `deps/wire_home` and `deps/wire_work` (each
`kind = "library"`, `src/lib.act` = `open <name>;`, module directory
`src/<name>/` as in P1), root manifest

```toml
[dependencies]
wire_home = { path = "deps/wire_home" }
wire_work = { path = "deps/wire_work" }
```

and the `main.act` of P1. Today: the `E1110` of P1, exit 1. Proposed: accepted,
as P1 (exit 32). With the same two packages as one registry dependency each, the
program is identical.

`s8` (new local-name rule, D8): package `wire` with `src/lib.act` (`open frames;`)
and module `src/frames/`, root `wire = { path = "deps/wire" }`, source
`import wire::frames;` and `frames::frame(length: abs 1)`.
Today: ``error[E1101]: module `wire::frames` is missing its canonical facade `deps/wire/src/wire/frames/frames.act` ``
(the key `wire` names the module `src/wire/`). Proposed: accepted, as it is for
a registry dependency today.

`s10`: `std = { path = ".../library/std" }` is rejected today
(`Actus.toml: error[E1800]: dependency alias `std` conflicts with the builtin standard library`)
and stays rejected. `s11`: `import std::path;` with **no** `[dependencies]`
passes `check --strict` today; this is the form the repository migrates to.

### Programs that stay rejected, and why

- P6 with different contracts: one C name, two contracts (D6).
- Two declarations of one name in one module (`E1106`, `E1117`): inside a module
  the unqualified name must mean one action.
- Two imports of one binding (`E1115`), two local names for two packages
  (REQ-PKG-0038), a name qualified through a binding that does not export it
  (`E1119`): unchanged.
- An unqualified use that two opened modules (or the program and an opened
  module) can satisfy (P2, P5, `s3o`): the call does not say which action it
  means (D4).
- A package key `std` or `builtin` (`E1800`, `E1801`): reserved identity.
- A path or registry dependency whose key names a package without
  `kind = "library"` and `src/lib.act`, once D8 applies: nothing for
  `import <local>;` to reach (decision 3, no bridge).

## Impact

### Compiler areas

- **Aggregation** (`src/modules/aggregation/declarations.rs`): append every kind
  of declaration under an identity-qualified spelling (as verbs already get
  `binding::name`), stop the identical-merge for verbs, structs, enums, packs,
  roles and constants (keep the extern-contract merge), and attach the provider
  symbol namespace to imported verbs and constants.
- **Collision check** (`plan/validation.rs`, `collision.rs`): keep only the
  native-symbol rule (D6). `ModuleError::SymbolCollision` and
  `diagnostics/renderer/module.rs` keep `E1110` for it.
- **Scope check** (`scope/check.rs`, `references.rs`): the ambiguity check D4,
  new `ScopeViolation::AmbiguousName` and `E1155` in
  `src/diagnostics/code/registry.rs` plus `docs/language/diagnostics/E1155.md`.
- **Semantic** (`src/semantic/analyzer/state.rs` and the 40 files that read
  `struct_types`, `enum_types`, `pack_types`, `role_types`, `signatures`,
  `constants`): key by identity or by the qualified spelling, and compare types
  by identity (the deferred ADR-0108 "PR B3"). This is the largest part and is
  its own step.
- **Code generation** (`src/codegen/shared_lowering/.../resolution.rs`,
  `declarations.rs`, `symbols/bindings.rs`, `cli/build/emission/llvm.rs`,
  `objects.rs`, `shared.rs`; Cranelift shares the same bindings): the call
  carries the provider namespace; remove the `unique_source` fallback for module
  items; specialization bindings keyed by identity.
- **LSP and MCP**: `definition.rs`, `signature_help.rs`, `hover/lookup.rs`,
  `completion*.rs`, `mcp/tools/signature.rs` resolve by identity.
- **Configuration** (D8): path-dependency key names the package;
  `module_package_identity` and `ModuleResolver` roots follow.
- **Package interface and registry**: no change (already `kind module::name`);
  `actus publish` keeps its gates.

### Migration (counts)

- Repository `Actus.toml` (root): five std path entries (`fs`, `io`, `process`,
  `path`, `charmap`). They were removed: `runtime = "std"` supplies
  `std::<module>`. Three `.act` sources of the repository imported those modules by
  their bare names and moved to `std::<module>` (`examples/console_application.act`,
  `examples/file_utility.act`, `tests/fixtures/applications/missing_file.act`; found
  by running `actus check` on all 214 `.act` files without the entries); the one
  `import io;` in `library/std/src/fs/locking.act` is a sibling module of std
  itself.
- `library/std`: 553 top-level declarations; the 7 names declared in more than
  one file are `extern "C"` declarations with equal contracts or
  target-scoped duplicates, and stay valid (D6). No source change.
- The downstream application (read-only): 293 `.act` files, one manifest with
  no `[dependencies]`; std is imported as `std::<module>` (61 `open std::io`,
  37 `open std::path`, 24 `open std::fs`, 20 `open std::time`, 4
  `open std::region`, 2 `open std::wire`, 2 `open std::string`, plus 4 plain
  `import std::...`); 1258 top-level declarations, **no duplicate name** and no
  `extern "C"`. Nothing in it changes outcome or needs migration.
- Tests with a path dependency: 17 inline lines in 11 files (`actus_dependencies.rs`
  4, `registry_resolution.rs` 3, `dependency_manifest.rs` 3, `cli_fix.rs`,
  `gate6_console.rs`, `cli_lockfile_policy.rs`, `lockfile_sha256.rs`,
  `registry_publish.rs`, `package_symbols_cli.rs`, `registry_lock_build.rs`,
  `configuration.rs` one each) and 4 table forms (`[dependencies.<key>]`) in
  `configuration.rs`. The fixtures that load the package became library packages
  (`kind = "library"` and a root file `lib.act`); the tests that only read the
  manifest did not change.
- Tests that mention `E1110`: 8 lines in `tests/modules/plan.rs`,
  `tests/modules/message_wording.rs`, `tests/module_file_check_cli.rs`,
  `tests/cli_mcp.rs`, `tests/private_qualified_verb_cli.rs`. Tests that accept
  identical declarations: `tests/module_diagnostics.rs`
  (`check_and_build_accept_identical_declarations_with_distinct_source_spans`,
  an enum and an extern; the enum becomes two types).
- Documentation: `docs/language/diagnostics/E1110.md` (the circle/square
  example becomes an accepted program; the extern part stays),
  `docs/language/diagnostics.md`, ADR-0110 (declaration identity,
  consequences), ADR-0108 (E1110 sentences), ADR-0139 (phase 1 limitations),
  `docs/guide/workflow/packages.md`, `docs/guide/modules/*`,
  `docs/guide/compiler/actus-toml.md`, `docs/language/alpha-user-guide.md`
  (path-dependency examples), and the website mirror.

### Step plan

0. **Stopgap, bug #187 (the stopgap rule of ADR-0110).** An identical verb of
   one name in two modules is `E1110` like a different one, because the link
   cannot tell the two apart; identical types stay merged until step 3, and
   `extern "C"` declarations with an equal contract stay one declaration.
   Retired by step 2. No existing test changes.
1. The owner accepts this ADR; its rules get `REQ-MOD-`/`REQ-CG-` identifiers in
   the steps below, each with a failing test first.
2. **Verbs and constants, generic verbs included** (D2, D3, D4, D5, D7 for verbs
   and constants): the call carries the provider's canonical namespace;
   `unique_source` is no longer used for module items; specialization bindings
   are keyed by identity (the `rsplit("::")` lookup is removed); the
   ambiguity check and `E1155`; the symbol prefix uses the canonical package
   identity; the stopgap rule of ADR-0110 is retired. Tests P1, P2, P3 and its variants, P4c, P5.
3. **Types** (D2, D3, D5, D7 for struct, enum, pack, role): identity-keyed
   semantic maps and layouts, identity-based type comparison (ADR-0108 "PR B3").
   P4a, P4b, P7.
4. **One local-name rule** (D8): configuration, `module_package_identity`,
   `kind = "library"` and `lib.act` for path packages, migration of the ten
   test fixtures, the root `Actus.toml`, and the documentation.
5. Tools (D10), documentation, `E1110` narrowed to native symbols, the catalog
   entry for `E1155`, amendments to ADR-0108, ADR-0110 and ADR-0139, and the
   traceability pass.

## Implementation status

Done (commit, content):

| Step | Commit | Content |
| --- | --- | --- |
| 0 | `1b788e2a` | The stopgap for bug #187: an identical verb of two modules is `E1110` (REQ-MOD-0006, ADR-0110). |
| 2.1 | `aafcb89b` | A call names the unit that defines an imported verb (REQ-CG-0016). |
| 2.2 | `2e6016e4` | Generic specializations are bound by the verb's identity (REQ-CG-0017). |
| 2.3 | `f4490972` | Module symbols name the canonical package (REQ-CG-0018). |
| 2.4 | `88a867f8` | An ambiguous unqualified name is `E1155` (REQ-MOD-0007). |
| 2.5 | `4997e0af` | Verbs of one name live in different modules; REQ-MOD-0006 retired (REQ-MOD-0008, REQ-MOD-0009). |
| 2.6 | `f92b90ba` | Constants of one name live in different modules (REQ-MOD-0010). |
| 2.7 | `87796bfb` | The documentation sweep: ADR-0108, ADR-0110, ADR-0139, the packages guide and this ADR. |
| 3.1 | `76bde908` | Type declarations and every type position carry identity (REQ-TYPE-0025); no outcome changes. |
| 3.2 | `8e251f81` | One program spelling per type identity (REQ-TYPE-0026); no outcome changes. |
| 3.3 | `8cb3d954` | The analysis and the layouts keep a declaration's own spelling (REQ-TYPE-0026); no outcome changes. |
| 3.4a | `a824a600` | The object plan holds types by identity (REQ-CG-0019); no outcome changes. |
| 3.4b | `68c5bd95` | Structs, enums and packs of one name coexist as distinct types; an unqualified use that two offers answer is `E1155` (REQ-MOD-0011, REQ-MOD-0012, REQ-TYPE-0027). |
| 3.5 | `36f1a8fd` | Roles of one name coexist; dispatch and performance symbols follow the spelling of the role and of the target (REQ-MOD-0013, REQ-CG-0012 amended). |
| 3.6 | `ed9ea736` | Symbols of types that two modules declare follow identity, never the local name of a package (REQ-CG-0020). |
| 3.7 | `a12bb907` | A capacity or a pack offset that names a constant takes the value of the constant of its own module; the bare-member lookup of REQ-MOD-0010 is retired (REQ-MOD-0014, bug 193). |
| 3.8 | `0b27a445` | Tools and documentation: hover on a qualified name follows its qualifier as definition does, tests for the language server and the MCP server on two names of one kind, and the sweep of ADR-0108, ADR-0110, `E1110`, `E1155` and the guides. Closes step 3. |
| 4.1 | `27b49a45` | The repository reaches std as `std::<module>` and its path fixtures are library packages; no outcome changes. |
| 4.2 | `6714981a` | The key of a path dependency names the package as a whole (REQ-PKG-0070); native symbols and type identities drop the key of every dependency. |
| 4.3 | `0ff243c2` | A path dependency is a library package and never the standard library of the compiler (REQ-PKG-0071, REQ-PKG-0072); the `E1800` page lists the messages. |
| 4.4 | `68d0ecf8` | Documentation, ADRs and traceability of step 4: the guides, ADR-0139 and ADR-0140, the migration counts of this ADR. |
| 5.1 | `bd36c477` | The language server publishes a manifest or lockfile failure on its file and drops the follow-on source error; it does not analyze non-Actus documents (REQ-DIAG-0016, REQ-DIAG-0017, bug 194). |
| 5.2 | `f4b711d2` | The package analysis holds an index of declarations by identity and of their uses, built from the annotated programs; no tool output changes (REQ-DIAG-0018). |
| 5.3 | `0ddef280` | Go to Definition and hover resolve through the identity index; a name that two opened modules offer has every candidate; a declaration with a twin is shown qualified (REQ-DIAG-0019, REQ-DIAG-0020). |
| 5.4 | `dad6722d` | Signature help of a call written after a module gives the signature of that module's verb, qualified when its name has a twin (REQ-DIAG-0021). |
| 5.5 | `7a97dbe5` | Member completion offers the fields of a struct that another module declares, by the module the type is written after or the `open` import that exports it (REQ-DIAG-0022). |
| fix | `5d7b3c66` | Bug fix of step 5: without an analysis, hover and definition of a name written after a module follow the qualifier and no longer show the file's own declaration of the name (REQ-DIAG-0019). |
| fix | `04a8fcc8` | Bug 195, a fix of step 2: an unqualified call names the program's own verb beside a plain import, never the verb of the module; a unit is validated without the root verbs that call a name it holds (REQ-MOD-0008). |
| 5.6 | this change | Documentation and traceability that close this ADR: the status, D9 and D10 marked done, the requirements table, the amendments of ADR-0019 and ADR-0127, the language-server guide. No code changes. |

Nothing is open. Steps 3, 4 and 5 are done. D9 was checked in 5.6: the `E1155`
message and `actus explain E1155` already name the candidates as declarations
offered by modules and write the fix as naming the module (`left::Header`), with
no term of another language, so no wording changed. D10 is done by 5.1 to 5.5.

Requirements implemented so far, each with its tests and the code that cites it
(`cargo test --test traceability` lists them; the retired REQ-MOD-0006 has none):

| Rule | Tests | Code |
| --- | --- | --- |
| REQ-MOD-0007 | 7: `tests/ambiguous_names_cli.rs`, `tests/identical_declarations_cli.rs`, `scope/ambiguity.rs` | `scope/check.rs`, `scope/ambiguity.rs` |
| REQ-MOD-0008 | 11: `plan/performance_context.rs`, `tests/identical_declarations_cli.rs`, `tests/module_file_check_cli.rs`, `tests/modules/plan.rs` | `codegen/shared_lowering/expression/calls/resolution.rs`, `declarations.rs`, `plan/performance_context.rs`, `plan/validation.rs`, `tests/identical_declarations_cli.rs`, `tests/module_file_check_cli.rs` |
| REQ-MOD-0009 | 2: `tests/identical_declarations_cli.rs`, `tests/modules/plan.rs` | `plan/validation.rs` |
| REQ-MOD-0010 | 8: `semantic/tests.rs`, `tests/identical_declarations_cli.rs`, `tests/module_constants_cli.rs`, `tests/modules/imports.rs` | `codegen/constants.rs`, `declarations.rs`, `plan/validation.rs`, `semantic/analyzer/constants.rs` |
| REQ-CG-0016 | 4: `shared_lowering/tests.rs`, `symbols/tests.rs`, `tests/modules/plan.rs` | `shared_lowering/declarations.rs`, `symbols/bindings.rs` |
| REQ-CG-0017 | 2: `codegen/generic/identity.rs`, `codegen/generic/tests.rs` | `generic/identity.rs`, `generic/verbs.rs` |
| REQ-CG-0018 | 6: `identity.rs`, `tests/package_symbols_cli.rs`, `tests/path_dependency_key_cli.rs`, `tests/registry_lock_build.rs` | `configuration/accessors.rs`, `configuration/dependencies/graph.rs`, `identity.rs`, `modules/package_sources.rs`, `modules/resolver.rs` |
| REQ-TYPE-0025 | 6: `tests/modules/type_identity.rs`, `tests/std_unit_roles_cli.rs` | `ast/decl/data.rs`, `ast/decl/top_level.rs`, `ast/pattern.rs`, `declarations.rs`, `registry/annotation/type_declarations.rs`, `registry/identity.rs`, ... |
| REQ-TYPE-0026 | 12: `codegen/shared_lowering/tests.rs`, `registry/annotation/type_declarations.rs`, `tests/qualified_dynamic_role_cli.rs` | `codegen/shared_lowering/layout/registry/program_layouts.rs`, `registry/annotation/callables.rs`, `registry/annotation/type_declarations.rs`, `registry/declarations.rs`, `registry/spelling.rs`, `semantic/analyzer/lifecycle.rs`, ... |
| REQ-TYPE-0027 | 4: `tests/type_coexistence_cli.rs` | `registry/spelling.rs` |
| REQ-TYPE-0028 | 6: `tests/duplicate_performance_cli.rs` | `diagnostics/renderer/codes/duplicate_performance.rs`, `semantic/analyzer/state.rs`, `semantic/errors/duplicate_performance.rs`, `semantic/roles.rs` |
| REQ-MOD-0011 | 14: `tests/lsp/shared_names.rs`, `tests/mcp_shared_names.rs`, `tests/module_file_check_cli.rs`, `tests/type_coexistence_cli.rs` | `lsp/editor/hover/lookup.rs`, `declarations.rs`, `plan/validation.rs` |
| REQ-MOD-0012 | 4: `scope/ambiguity.rs`, `tests/type_coexistence_cli.rs` | `scope/ambiguity.rs` |
| REQ-MOD-0013 | 8: `tests/duplicate_performance_cli.rs`, `tests/lsp/shared_names.rs`, `tests/mcp_shared_names.rs`, `tests/type_coexistence_cli.rs` | `codegen/shared_lowering/dynamic_dispatch.rs`, `plan/validation.rs`, `registry/annotation/type_declarations.rs`, `scope/ambiguity.rs` |
| REQ-MOD-0014 | 14: `registry/constant_value_tests.rs`, `semantic/tests.rs`, `tests/constant_identity_cli.rs`, `tests/lsp/shared_names.rs`, `tests/mcp_shared_names.rs` | `ast/constant_value.rs`, `registry/constant_values.rs` |
| REQ-CG-0019 | 1: `tests/modules/plan.rs` | `objects/types.rs` |
| REQ-CG-0020 | 9: `ast/decl/declaration_path.rs`, `ast/decl/interning.rs`, `tests/path_dependency_key_cli.rs`, `tests/type_symbols_cli.rs` | `ast/decl/declaration_path.rs`, `ast/decl/interning.rs`, `ast/decl/top_level.rs`, `ast/decl/types/model.rs`, `codegen/generic/type_names.rs`, `modules/package_sources.rs` |
| REQ-PKG-0070 | 9: `ast/decl/declaration_path.rs`, `tests/package_symbols_cli.rs`, `tests/path_dependency_key_cli.rs` | `ast/decl/declaration_path.rs`, `configuration/manifest/dependency_source.rs`, `registry/declarations.rs`, `unit.rs`, `modules/package_roots.rs`, `modules/package_sources.rs` |
| REQ-PKG-0071 | 6: `tests/path_dependency_library_cli.rs` | `configuration/dependencies/path_checks.rs` |
| REQ-PKG-0072 | 2: `tests/configuration.rs`, `tests/path_dependency_library_cli.rs` | `configuration/dependencies/path_checks.rs` |
| REQ-DIAG-0016 | 4: `tests/lsp/manifest_failure.rs` | `lsp/editor/package/failure.rs`, `project/check/document_analysis.rs`, `project/check/finding.rs` |
| REQ-DIAG-0017 | 1: `tests/lsp/manifest_failure.rs` | `lsp/editor/diagnostics.rs` |
| REQ-DIAG-0018 | 6: `lsp/editor/declaration_index/tests.rs` | `lsp/editor/declaration_index/entries.rs`, `lsp/editor/declaration_index/index.rs`, `lsp/editor/declaration_index/mod.rs`, `lsp/editor/declaration_index/use_sites.rs`, `lsp/editor/definition/lookup.rs`, `lsp/editor/package/analysis.rs` |
| REQ-DIAG-0019 | 8: `tests/lsp/identity_resolution.rs` | `lsp/editor/definition/lookup.rs`, `lsp/editor/definition/imports.rs`, `lsp/editor/hover/identity.rs`, `lsp/editor/hover/imports.rs`, `lsp/editor/hover/lookup.rs`, `lsp/queries/handlers.rs` |
| REQ-DIAG-0020 | 2: `tests/lsp/identity_resolution.rs` | `lsp/editor/declaration_index/index.rs`, `lsp/editor/hover/identity.rs` |
| REQ-DIAG-0021 | 5: `tests/lsp/identity_resolution.rs` | `lsp/editor/declaration_index/index.rs`, `lsp/editor/signature_help/imports.rs` |
| REQ-DIAG-0022 | 5: `tests/lsp/identity_resolution.rs` | `lsp/editor/completion/members.rs`, `lsp/editor/completion/imported_programs.rs` |

Every rule of D1 to D12 has its identifiers. A change to a rule above is
complete only with a test that cites it, as AGENTS.md says.

## Alternatives considered

- **Keep one name per program and mangle on collision.** Rejected: the call
  site still would not say which action is meant; the declarations would
  silently change meaning with the set of packages in the build.
- **Resolve `open` collisions by order or by "last import wins".** Rejected:
  adding an export to a dependency would silently change which action a call
  means, and the roles written at the call site would be checked against a
  signature the author did not choose (see the model argument).
- **Own declaration shadows an opened name** (Rust-like). Rejected by the owner
  (decision 2): the author may not know a name of the dependency, and adding an
  export would silently change what a call means.
- **Keep merging identical declarations.** Rejected for verbs: two identical
  verbs are two code copies with two symbols, which is bug #187. Harmless for
  `extern "C"` (kept, D6). For types it lets the text of a declaration, not its
  place, decide identity; ADR-0108 identity says otherwise.
- **Package owner in the source name** (`work/wire::frame`). Rejected by
  ADR-0139: the owner never appears in Actus source; the local name is the
  package's name in a build.
- **Keep the module-path prefix with the local alias.** Rejected by the owner
  (decision 7): a symbol would change when a consumer renames a dependency.

## Decisions taken (2026-12-05)

The owner accepted all eight recommendations.

1. **Ambiguity is a property of the call.** An unqualified use that two
   candidates can satisfy is `E1155` ("ambiguous unqualified name") at that use,
   not an error at the declarations or at the `open` (D4).
2. **No silent shadowing.** A module's own declaration and an opened module's
   export of one name make an unqualified use `E1155` too. The documentation
   advises calling the verbs of other packages qualified (D2, D4).
3. **Path dependencies follow the same local-name rule** and require
   `kind = "library"` and `src/lib.act`; there is no bridge (D8). The ten test
   fixtures with a path dependency are migrated to library packages.
4. **Identical structs and enums of two modules are two types.** P7 becomes a
   type mismatch (D5). Until the type step, step 0 reports them as `E1110`.
5. **Order.** First a stopgap that makes bug #187 a compile error now (step 0),
   then verbs and constants together with generic verbs, then types, then the one
   local-name rule.
6. **The code is `E1155`.**
7. **Native symbols carry the canonical package identity** (`owner/name` for a
   registry package, the manifest name for the root and path packages), never the
   local alias, so symbols do not depend on a consumer's naming (D7).
8. **Generic verbs are in the first verbs step.** The `rsplit("::")`
   specialization lookup in `llvm_module_bindings_with_policy` is fixed there and
   keyed by identity.

## References

- [ADR-0004: Package, Module, and Unit Boundaries](ADR-0004-package-module-unit-boundaries.md)
- [ADR-0068: Canonical Generic Type Identity](ADR-0068-canonical-generic-type-identity.md)
- [ADR-0087: Qualified Import Namespaces](ADR-0087-qualified-import-namespaces.md)
- [ADR-0108: Canonical Declaration Identity](ADR-0108-canonical-declaration-identity.md)
- [ADR-0110: Hierarchical Module Scope](ADR-0110-hierarchical-module-scope.md)
- [ADR-0139: Package Registry](ADR-0139-package-registry.md)
- [ADR-0140: Library Packages](ADR-0140-library-packages.md)
- [E1110](../language/diagnostics/E1110.md)
