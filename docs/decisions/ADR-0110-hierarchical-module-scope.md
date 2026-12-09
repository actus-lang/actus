# ADR-0110: Hierarchical Module Scope

## Status

Accepted.

## Context

ADR-0018 makes a directory one module whose direct `.act` files share one
scope, and makes a nested directory a separate module. The compiler did not
enforce the second half: a unit merged its facade, its siblings and every
child directory opened by a facade into one flat program, so any file of the
unit could name any declaration of any directory of the unit, private
declarations of unrelated directories included.

The flat program also had no notion of which unit owns a directory. An
import written inside a unit that named one of the unit's own directories,
such as `import { pkg::runtime }` in `pkg/runtime/training/helper.act`,
loaded `pkg::runtime` a second time as an independent unit. That unit held
only the `pkg::runtime` subtree, so a declaration it used from a sibling
directory (`pkg::layout`) was missing and resolution failed with an
unrelated diagnostic (`E1052`, the R2 reproduction of Phase 53).

## Decision

### Scope of a directory module

Every source file belongs to exactly one directory module: the unit's own
facade and siblings belong to the unit's module path, and the files of an
opened child directory belong to that child's module path. A directory is
part of its unit when it is the unit root or when its parent is part of the
unit and the parent's facade opens it. Directories that no facade opens are
not compiled into the unit.

An unqualified spelling in module `M` may name a declaration `D` of the same
unit only when one of these holds:

1. `D` is declared by `M` (any file of the directory, private included);
2. `D` is declared by an ancestor of `M` (private included), as Rust lets a
   child module use the private items of its ancestors;
3. `D` is exported by a child directory that `M` opens, where a directory
   exports the `open` declarations of the sibling files its facade opens and,
   recursively, the exports of the child directories its facade opens; or
4. [REQ-MOD-0003] an `open` or selecting import written in a file of `M` names a module `Q`
   of the unit and `D` is exported by `Q`, or `Q` is `M` or an ancestor of
   `M` and declares `D`.

Sibling and cousin directories therefore require an explicit import, and a
child directory's private declarations are not visible to its parent.

A qualified spelling `binding::name` in `M` uses a binding introduced by an
import written in `M`. When that import names a module of the same unit, the
same rule 4 decides whether `name` is reachable through it.

[REQ-MOD-0005] Imports are not inherited: an import written in a file of module
`P` does not bring names into a child of `P`, whatever it imports. A name
supplied only by an import of another module of the unit is rejected, and so is
a name supplied only by an import of another unit (`std` or a dependency) that
another module of the unit writes (bug #183, 2026-12-04 (b) below).

Directory files share one scope as ADR-0018 already requires; this decision
does not add imports between files of one directory.

### Imports of the unit's own modules

An import that names the unit's own module path or one of its member
directories binds to the unit that already compiles that module. It never
loads a second unit. An `open` or selecting import contributes no
declarations, because the unit already holds them, and only takes part in the
scope rule above. A namespace import introduces `binding::verb` aliases to
the unit's own verbs that the imported module declares or exports, so a
qualified call compiles to the unit's own definition. Two imports of one unit
that bind one name to different modules are an `E1115` import binding
collision.

### Imports of another unit's child module

An import written outside a unit that names one of the unit's child
directories, such as `import pkg::store::cache`, binds to the owning
unit, which is the shortest ancestor of the path that resolves as a module
with a facade. Every facade from the owning unit down to the child must open
the next directory; otherwise the import bypasses a facade (`E1108`). The
import becomes a binding of the owning unit under the same name, and only the
child's exports are reachable through it: a namespace import accepts
`cache::name` only for an export of the child, an `open` import selects
exactly the child's exports, and a selecting import may select only those.
Anything else is `E1119`. The child is never loaded as a unit of its own, so
its declarations keep one canonical identity (ADR-0108) and one copy of their
code. In a test plan, friendship granted to a child module extends to its
owning unit.

Amended on 2026-12-08 (below): a selection of a name that the child does not
export is `E1159` (REQ-MOD-0018), and `cache::name` for a name it does not
export stays `E1119`. A path segment that is not a child directory is `E1158`
or `E1100`, and `E1108` is kept for a child directory that a facade does not
open (REQ-MOD-0015, REQ-MOD-0016, REQ-MOD-0017).

### Declaration identity

Canonical declaration identity (ADR-0108) keeps the owning unit's module
path. Within one program every declaration name is unique (`E1106`, `E1110`),
so the unit path already identifies a declaration without ambiguity; the
directory module is a scope attribute, not a part of the identity. Native
symbols, object ownership and the memoized frontend queries of ADR-0109 are
unchanged.

Amended by ADR-0141 (2026-12-05): the rule that a name is unique in a whole
program no longer holds for verbs and constants. Two modules, or a module and
the program, may declare a verb, a constant, a struct, an enum, a pack or a role of
one name; each has its own native symbol, value or type, a qualified use names one,
and an unqualified use that two of them can answer is `E1155` (REQ-MOD-0007,
REQ-MOD-0008, REQ-MOD-0010, REQ-MOD-0011, REQ-MOD-0012). A name stays unique
inside one module (`E1106`, `E1117`). Only an `extern "C"` declaration of one C
symbol still needs one meaning in a program (`E1110`); roles follow the rule of the
other declarations (REQ-MOD-0013).

### Diagnostic

`E1119` reports a reference outside the hierarchical scope of its module. The
message names the referencing module, the spelling, and the cause:

- declared by a module that is not in scope, with the import that brings it
  into scope (`import { open <module> }`);
- private to a child module, with the facade change that exports it; or
- imported by another module of the unit, because imports are not inherited.

The check runs once per compilation plan after every unit is loaded, before
declaration annotation, so `actus check`, `actus build`, `actus test` and the
language server report the same diagnostic.

## Consequences

- Module boundaries inside a unit are enforced instead of documented only.
- Sources that relied on the flat unit scope need imports between sibling
  directories, and a parent that used a private declaration of a child must
  export it. Ancestor declarations remain usable without imports.
- An import of a module of the same unit no longer creates a duplicate unit,
  so declarations of sibling directories are always resolved in the complete
  unit (fixes Phase 53 R2).
- An import of another unit's opened child no longer loads a second unit
  that duplicates the child's declarations and code.
- A unit still rejects one declaration name in two of its directories; making
  names directory-scoped would change declaration identity and native symbols
  and needs a separate decision. (ADR-0141 took that decision for verbs,
  constants, structs, enums, packs and roles.)

## 2026-12-04: a plain import opens nothing

Bug #176. Rule 4 above and ADR-0087 already decide what a plain import does:
`import { a };` binds the namespace `a` and nothing else, and only an `open` or
selecting import of `a` brings the exports of `a` into the unqualified scope.
The compiler enforced this in the root module only (an unqualified call there
is `E1069`). In every other module of a unit an unqualified spelling of an
export of `a` resolved after a plain import, as if `import { open a };` had
been written, and the program built and ran.

This module-visibility rule involves no role decision: no participant, role
or state changes, and only the set of names a module may write unqualified is
enforced.

- [REQ-MOD-0001] A plain `import { a };` brings no unqualified name into the
  scope of the module that writes it, in the root module and in every other
  module alike. It binds the namespace `a`; `a::name` stays valid.
- [REQ-MOD-0002] An unqualified spelling of a declaration that only a plain
  import could supply is `E1119` at the spelling, reported before declaration
  annotation like the other `E1119` causes. The message names the referencing
  module, the spelling and the exporting module, and gives the two fixes:
  `a::name` (preferred by ADR-0087) or `import { open a };`. A selecting
  import supplies only the names it selects; every other export of the module
  stays qualified.
- Rules 1 to 4 of the scope list are unchanged (rule 4 is REQ-MOD-0003): the
  same module, an ancestor, an opened child, and an `open` or selecting import
  still bring names into the unqualified scope.
- [REQ-MOD-0004] A call that passes `self` to the name of a role method is
  dispatched by the role of the receiver (REQ-OWN-0079), not by an import, so
  it is not a reference that a plain import must supply. The check skips such a
  call when a role of the plan declares a method of that name; the root module
  already behaved this way. Changed on 2026-12-08 (bug #177, below): the
  call is skipped only when it resolves to a role method.

The sources of this repository that relied on the hole are migrated by
qualifying the spelling with the module binding.

## 2026-12-04 (b): imports of an ancestor are not inherited either

Bug #183. REQ-MOD-0005 already said that imports are not inherited, but the
scope check enforced it only for imports of modules of the same unit. A plain
`import std::io;` written in a file of module `p` let a file of the child
module `p::c` call `buffer_size(...)` unqualified: `check`, `build` and `run`
accepted it. The unit is analyzed as one program in which the imports of all
its modules are merged, so the names of the imported unit resolve in every
module of the unit; the scope check is the only gate. It looked at the imports
written in the referencing module (REQ-MOD-0001, REQ-MOD-0002) and, for
`open` and selecting imports, at those of other modules, but not at a plain
import of another module.

Participants and roles do not change: no value, role or state is involved,
only which module may write a name unqualified. The module that uses a name
writes the import, the way a sentence carries its own case endings.

- REQ-MOD-0005, extended: an unqualified spelling in module `M` of a name that another
  unit exports is in scope only through an `open` or selecting import written
  in a file of `M` (rule 4). When the only import that could supply it is
  written in another module of the unit, whether a plain, an `open` or a
  selecting import and whether it names the unit's own module, `std` or a
  dependency, the spelling is `E1119` with the not-inherited cause, naming the
  importing module and the two fixes: write `import { std::io }` in `M` and
  qualify (`io::buffer_size`, preferred by ADR-0087), or `import { open std::io }`.
  The root module and every other module follow the same rule, and so does the
  language server, which runs the analysis of `actus check`.

## 2026-12-05: identical declarations are not merged (stopgap)

Bug #187. `E1110` said that two identical declarations of one name in two
modules are accepted, a rule written for `extern "C"` (one C symbol declared
twice). The compiler applied it to every declaration, so two modules that each
declared an identical `verb size` passed `check --strict` and the build failed
with `undefined reference to size`: the two verbs have two native symbols
(`actus_mod_4_left__verb_size`, `actus_mod_5_right__verb_size`; since ADR-0141
the prefix also names the package, `actus_mod_3_app_4_left__verb_size`), the call site
finds a module verb by its source name alone, and one name with two symbols has
no entry.

The verb is an action offered by two modules, and the call does not say which
one it means; identical text does not make two actions one. ADR-0141 gives
every call the declaration it names. Until its verb step lands, the stopgap
makes the failure a compile error. No participant, role or state changes: the
programs that change outcome were rejected at link time before.

- [REQ-MOD-0006, retired by ADR-0141] Stopgap. A verb that two different
  modules declare was `E1110` even when their text was identical. ADR-0141
  (REQ-MOD-0008) replaced it: verbs of two modules coexist, each with its own
  native symbol. The text below the identifier is what the stopgap said. Only
  `extern "C"` declarations of one C symbol with identical roles, types and
  return type were one declaration (now REQ-MOD-0009), and identical structs,
  enums, packs, roles and constants stayed accepted and merged.

Amended by ADR-0141 steps 2 and 3: identical structs, enums, packs, roles and
constants are no longer merged. Two of one name in two modules or packages are
two declarations (REQ-MOD-0010, REQ-MOD-0011, REQ-MOD-0013), an unqualified use
that two modules offer is `E1155` (REQ-MOD-0007, REQ-MOD-0012), and `E1110`
remains for a C symbol only. The language server and the MCP server answer from
the declaration of the module the file or the qualifier names; hover follows the
qualifier as definition does (ADR-0141 step 3.8).

## 2026-12-08: the resolved callee decides a role dispatch

Bug #177. REQ-MOD-0004 was decided before types are known: the check skipped
every unqualified call that passes `self` when any role of the plan declares a
method of its name. A free verb with a `self` parameter exported by a unit
that a module imports without `open` could therefore still be called
unqualified when its name equals a role method, as if `import { open a };`
had been written; `check`, `build` and `run` accepted it.

The call `say(self: abs note)` is one action, and the participant in the
`self` role decides which verb performs it: the verb or role method whose
`self` parameter takes the type of `note` (REQ-TYPE-0012). When that is a role
method, the role of the receiver answers and no import is involved, so the
plain import has nothing to supply. When that is the free verb `say` of `a`,
the call names a declaration of `a` like any other unqualified spelling, and a
plain import binds only the namespace `a`. No participant, role or state
changes; only which declaration the spelling names is read from the resolved
call instead of from the names of all roles.

- REQ-MOD-0004, changed: a call that passes `self` and resolves to a role
  method (REQ-TYPE-0012) is a role dispatch and is not a reference that a
  plain import must supply. A call that resolves to a free verb exported by a
  unit that the module imports without `open` is `E1119` with the plain-import
  cause (REQ-MOD-0002), whatever role declares a method of the same name. The
  call is decided when the plan is analysed, after the analysis of its unit
  has resolved it; a call that the analysis does not reach (a verb left out
  for the target) reports nothing.
- REQ-MOD-0005, changed: the not-inherited check decides a call that passes
  `self` the same way. A call in module `M` that resolves to a role method is
  a role dispatch and needs no import. A call that resolves to a free verb
  exported by a unit that only an import written in another module of the
  unit supplies is `E1119` with the not-inherited cause, whatever role
  declares a method of the same name: the module that calls the verb writes
  the import, as for every other unqualified spelling.

## 2026-12-08: an import path names modules; a selection names exports

Bug #214 and the import diagnostics. An import introduces the participants of
the actions a file writes, by name. Its path reaches a module, the place where
declarations live; its selection, `import { tools { one } };`, picks the
declarations of that module that take part. The path and the selection
answer two different questions, and only a module can answer the first.

Two kinds of source named nothing that can take part. `import tools::one;`,
where `one` is a verb that `tools` exports, wrote a declaration where the path
needs a module; `import local::parts;`, where `parts.act` is a file of module
`local`, wrote a file. Both were rejected, but as `E1108` (a facade bypass that
did not happen) or `E1101` (a missing facade), so the message did not say what
was meant. A selection that named a declaration the module does not export,
`import { tools { nothing } };`, or one declaration twice,
`import { tools { one, one } };`, was accepted without a word: the name took
no part in anything, and the reader of the file was told that it did.

No role or state of a participant changes. The rules decide only which names
an import can introduce; the program is rejected when the import names
something that cannot take part, and the diagnostic says what was meant.

- [REQ-MOD-0015] Every segment of an import path after the module it starts
  from names a child module directory of the module before it. A segment that
  names a declaration that module exports is `E1158`; the message names the
  kind of the declaration (verb, external verb, struct, enum, pack, role,
  constant) and gives the two fixes, the selecting import
  `import { tools { one } };` and the qualified spelling `tools::one`. A
  segment that names a file of the module is `E1158` too; the message says
  that the declarations of the file belong to the module and that the module
  is what to import. This holds for a package, a module of the program and a
  standard-library module alike.
- [REQ-MOD-0016] A segment that names no child module, no file and no
  exported declaration of the module before it is `E1100`, and the message
  names the module and the segment: module `tools` has no child module or
  declaration `nothing`.
- [REQ-MOD-0017] A segment that names a child module directory that the facade
  of its parent does not open with `open child;` stays `E1108`, including a
  child opened with `open unit child;` only (ADR-0111). The message says that
  the child exists, names the facade and gives the fix, `open child;` in that
  facade.
- [REQ-MOD-0018] A selection, in a plain or an `open` import, names only
  declarations that the selected module exports. Another name is `E1159`,
  whose message names the module and the name and, when exactly one exported
  name is close to it, offers that name. This holds for a package, a module of
  the program, a standard-library module and a child module of another unit;
  the last was `E1119` before and is `E1159` now. In a test plan, a selection
  from a friend module may name its private declarations, as before.
- [REQ-MOD-0019] A selection that names one declaration twice is `E1159`.

Every program that this section rejects with `E1158`, `E1100` or `E1108` was
rejected before; only the code and the message change. The programs that
REQ-MOD-0018 and REQ-MOD-0019 reject were accepted before.
