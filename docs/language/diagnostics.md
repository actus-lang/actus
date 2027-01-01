# Actus Diagnostic Codes

Semantic diagnostics use stable `E####` identifiers. Messages may become
more descriptive, but a code keeps its meaning within an Alpha language
edition.

The catalog in [`diagnostics/`](diagnostics/) holds one entry per code, named
after it (`diagnostics/E1140.md`): what the code means, a program that
triggers it and the fix. The compiler's test suite builds every example and
checks the catalog against the registry of codes, so an entry cannot drift from
the compiler. Codes without an entry are listed in `diagnostics/missing.txt`
until their entry is written.

`actus explain E1140` prints an entry. The entries are embedded in the compiler
when it is built, so the command works offline and matches the compiler it
ships with; a retired code or a code in `missing.txt` has no entry.

Every diagnostic prints in one format, whatever finds it. A diagnostic that
points into a file is `<path>: error[E####] at line:column: message`. A
manifest error names the manifest (`Actus.toml`) and the line and column of the
key or value it is about, and `<path>: error[E####]: message` when the manifest
cannot say where. An error of the toolchain or the environment names no file:
`error[E####]: message`. The code belongs to the error, not to the mode, so a
manifest error has the same code with and without `--strict`. A finding that
fails the run is an `error`; strict mode makes every finding an error
(ADR-0041), and a `warning` never changes the exit status.

| Code range | Category |
| --- | --- |
| `E0001`–`E0002`, `E0024`–`E0028` | Lexer errors: unexpected character, unterminated string, unterminated doc string, invalid integer type, invalid hexadecimal literal, invalid float type, invalid string escape |
| `E0003`–`E0004` | Parser token and end-of-input errors |
| `E0005`–`E0009` | Parser declaration, keyword, and metadata errors |
| `E0010`–`E0023` | Parser target, metadata scope, contract, effect, capability, representation, and limit errors |
| `E0029` | Unknown name in `meta intrinsic("<name>")`; the language performs no action of that name (REQ-TYPE-0043) |
| `E0030` | Body on a verb marked `meta intrinsic`; the language performs it, so its declaration ends with `;` (REQ-TYPE-0044) |
| `E0031` | Type parameter with the name of a type of the language (REQ-TYPE-0066) |
| `E1001`–`E1028` | Bindings, ownership, calls, types, and returns |
| `E1029`–`E1033` | Struct declarations and initialization; `E1029` also a struct, an enum and a pack of which two have one name |
| `E1034`–`E1035` | A struct field changed through a view, or changed or moved while its struct is frozen |
| `E1094`–`E1096` | Struct field-role, frozen-field, and self-assignment rules |
| `E1037` | Invalid receiver: a `self` parameter whose type is not a declared struct |
| `E1040`–`E1079` | Enum patterns, roles, generics, packs, and arenas |
| `E1081`–`E1082` | Duplicate packed layouts and escaping loans |
| `E1083`–`E1099` | Bounded arrays, arenas, dynamic roles, and compile-time expressions |
| `E1100`–`E1108` | Module paths, facades, sibling visibility, and module I/O |
| `E1109` | Private module declaration or public-signature visibility violation; reached unqualified or qualified (`module::name`); the help names the cause: mark the declaration `open`, or, when it is already `open`, change `open unit x;` to `open x;` or add `open x;` in the named facade |
| `E1119` | Reference outside the hierarchical scope of its directory module |
| `E1137` | Facade opens one name both publicly and for its unit |
| `E1139` | `print(int:)`, `eprint(int:)`, or a `format:` print with `int:`, given an integer wider than 64 bits |
| `E1138` | Trapping `+`, `-`, `*`, `/` or a sign on integer literals overflows its type (`/` only for the minimum value divided by `-1`) |
| `E1140` | Arithmetic, bitwise or comparison operator given operands of different integer types |
| `E1141` | Call to a verb that returns nothing used where a value is needed (binding, assignment, argument, operand, condition, `return`, conditional value or field initializer); such a call is only valid as a statement of its own. Also an argument or a sub-pattern written for a payload slot of the type `Void`, which holds nothing, a place declared with the type `Void` (parameter, binding, struct field, constant or the elements of an array), and a place of that type read as a value (ADR-0154) |
| `E1142` | Assignment to a constant (`const`); constants are fixed at compile time, use an `erg` binding for a value that changes |
| `E1143` | Test layout violation (ADR-0121): a `tests` directory with a facade, a `src/tests` directory, a subdirectory inside a `tests` directory, or an `.act` file in a subdirectory of the project `tests/` |
| `E1144` | `meta test` verb in a production source file; move it to a file of the module's `tests` directory |
| `E1145` | Move of a field out of a `zero_on_drop` owner; the owner is zeroed as a whole, so a field cannot leave it |
| `E1146` | `meta copy` on a struct or enum with a field or payload that is not a copy type (ADR-0124) |
| `E1147` | `abs` struct field of a scalar type (`Int`, `Bool`, `Usize`, a fixed-width integer or a float) or of the type `String`; a value has no view, declare a plain field (ADR-0046, ADR-0156) |
| `E1148` | Struct field of an arena type that is not `erg`; a struct that holds an arena owns it (ADR-0130) |
| `E1149` | Field of an arena holder that holds a view of a value placed in the holder's own arena (ADR-0130) |
| `E1151` | Local binding declared with the `ins` role; `ins` is a loan for one call and is valid only on a parameter and at a call site, declare the binding `erg` (REQ-VIEW-0090) |
| `E1152` | Call written `receiver.verb(...)`, which does not call a verb; write `verb(self: ROLE receiver, ...)` with the role the signature declares (REQ-DIAG-0013) |
| `E1153` | Call `name(self: ROLE x, ...)` that more than one verb or role method takes: a verb and a role method, two roles that one type performs, or two roles that bound a generic receiver, each with that name; the message lists every candidate (REQ-TYPE-0012) |
| `E1155` | Unqualified name that two modules offer; the use is reported and both modules are named (ADR-0141) |
| `E1156` | Second `perform` of one role for one type, in one file or in two modules; the message names the role, the type and both places (REQ-TYPE-0028) |
| `E1157` | Drop contract of a type whose releases end an owner of the same type, directly, inside a holder, through a verb it calls or through another drop contract; the message names the type and the place (REQ-CLEAN-0052) |
| `E1158` | Import path segment that names a declaration or a file of the module before it, not a child module; the message names the kind and gives the selecting import or the qualified spelling (REQ-MOD-0015) |
| `E1159` | Import selection that names a declaration the module does not export, with a close exported name when there is one, or one declaration twice (REQ-MOD-0018, REQ-MOD-0019) |
| `E1160` | Value that makes a fresh owner (a buffer literal, an owned call result, a literal that owns a resource, or an `if` or `case` with a branch that makes one) written as an `abs` field of a struct literal, an `abs` enum payload or an element whose slot is written with `abs`; the holder only observes, so no participant would own it. So is a part of a new value whose end acts, `make().note`, because the whole value ends with the statement (REQ-VIEW-0127). Bind it to an `erg` binding first (REQ-VIEW-0098) |
| `E1163` | Receiver of a role declaration written with a type (`abs self: File`) instead of `self: Self`; the receiver of a role is any type that performs it, and a `perform` writes the type (REQ-TYPE-0032) |
| `E1164` | Argument of `box` that is not a struct literal or an array constructor; the value is written directly into the block, so it cannot be held anywhere first (REQ-STD-0019) |
| `E1165` | View as the type argument of `Boxed` (`Boxed[abs T]`); a box owns its contents (REQ-STD-0021) |
| `E1166` | Array constructor whose zeroed elements would hold a box without a block, an arena without storage, or a view of nothing; let each element hold an `Option` of it (REQ-STD-0021, REQ-OWN-0099, REQ-VIEW-0108) |
| `E1167` | Verb marked `meta intrinsic` outside the standard library (REQ-TYPE-0045) |
| `E1168` | Declaration of an intrinsic whose type parameters, parameters, result or attributes are not those of the action the language performs (REQ-TYPE-0046) |
| `E1169` | Drop contract performed for a type of the language, such as `Buffer`, `Array[T, N]`, `Option[T]` or `Boxed[T]`: the language says how its value ends, so the contract belongs to a struct that owns the value, or to the contents of the box (REQ-CLEAN-0094, REQ-STD-0025) |
| `E1170` | Type whose values would take more than 2147483647 bytes, the most that a value can take; the message names the type and its size (REQ-TYPE-0038) |
| `E1171` | Call in a generic verb that calls the verb again for ever larger types, so the program would need verbs without end (REQ-TYPE-0037) |
| `E1172` | `return` in a verb that declares no result, or `Void`: the verb hands nothing to its caller and ends at the end of its body; remove the `return` and choose what runs with `if` and `else` (REQ-OWN-0107) |
| `E1173` | Use of an owner after an `if` or a `case` that handed it over on one path and released it on another, in the explicit form or the short form: no path holds it there (REQ-OWN-0116) |
| `E1174` | View that is kept of an array field of a pack whose elements are bits of the storage and no array in memory, or of a part of a `repr(packed)` struct that can lie at an address that is not aligned for its type: in an `abs` binding, field or payload, as a `-> abs` result, by a `case` of the part, or by a call whose result can hold it; the message names the part and the pack or the struct (REQ-VIEW-0120) |
| `E1175` | Owner with a drop contract that ends without one of its parts: at the end of a scope, `return`, `?`, `break`, `continue`, `drop` or an assignment, in a value that nothing holds, or in the arm of a `case dat` that binds an owned payload; the message names the owner, the part and the type of the contract (REQ-CLEAN-0107) |
| `E1090` | Cast between types that are not both integer types |
| `E1091` | Integer literal in a cast is outside the range of the target type |
| `E1116`–`E1118` | Dynamic role dispatch and constant declaration validation |
| `E1110` | Deterministic native symbol or ABI collision across module implementations |
| `E1104` | Unknown sibling referenced by a module facade |
| `E1105` | Module source read failure or defensive module-source fallback |
| `E1106` | Duplicate declaration aggregated across module sources |
| `E1800`–`E1809` | Strict configuration and policy |
| `E1810`–`E1819` | Strict frontend validation |
| `E1820`–`E1829` | Strict semantic validation |
| `E1830`–`E1839` | Strict architecture validation |
| `E1840`–`E1849` | Strict documentation validation |
| `E1850`–`E1859` | Strict source-limit validation |
| `E1860`–`E1879` | Strict execution |
| `E1880`–`E1889` | Bundled toolchain and linker validation |
| `E1890`–`E1899` | Reserved expansion |

| Code | Description |
| --- | --- |
| `E1880` | Required bundled linker or compiler-rt component is missing |
| `E1881` | Selected linker identity or target does not match the bundled contract |
| `E1882` | Strict mode rejects a manually selected freestanding linker |
| `E1883` | A hosted Windows link found neither `LIB` nor the MSVC toolset and Windows SDK libraries |
| `E1801` | Package manifest name is not a valid or unique identity namespace |
| `E1820` | Strict mode: the short form of a conditional, in which an owner is handed over or released on one path and still held where another path ends; write `drop(name);` on that path (REQ-OWN-0117) |

Diagnostics are represented independently from terminal rendering. Every
diagnostic carries a source span, and the CLI renderer converts it to a
deterministic line-and-column message.

`E1110` is emitted when two module implementations claim one native symbol
with incompatible ABI contracts, such as different ownership roles. Verbs,
constants, structs, enums, packs and roles written in Actus do not collide: each
has its own identity and its own native symbols, and a type or role of one name
in two modules is two types or two roles (ADR-0141). The diagnostic includes the native symbol and both module
namespaces. A generic
type that renders with the same display text at two compiler boundaries is not
reported as an ABI collision unless the resolved native contracts actually
differ.

`E1119` is emitted when a spelling in a directory module names a declaration
of its unit that is not in that module's scope (ADR-0110): a declaration of a
sibling or cousin directory that the module does not import, a private
declaration of a child directory, or a name brought in only by an import of
another module of the unit, or by an import of another unit (`std` or a
dependency) written in another module. It is also emitted for a name that is reached
through an import of another unit's child module but is not exported by that
child. Imports are not inherited by child modules. The
diagnostic names the referencing module and, for an out-of-scope directory,
the `import { open <module> }` that brings the declaration into scope.

`E1137` is emitted when one facade opens the same sibling file or child
directory both with `open x;` and with `open unit x;` (ADR-0111). Keep one of
the two openings.

`E1143` is emitted for a test file or directory that is in the wrong place. Module
tests live in `src/<module path>/tests/*.act`, directly in that directory;
project tests live in `tests/*.act`, directly in that directory. A `tests`
directory is never a module, so it must not contain a facade `tests.act`, and
the root unit has no `src/tests` directory. The message names the file and,
for a file of the old mirror layout (`tests/<path>.act`), the module `tests`
directory it belongs in.

`E1144` is emitted when a `meta test` verb is declared in a production source
file, that is, anywhere under the source root outside a `tests` directory. The
message names the module's `tests` directory; the root unit has none, so its
logic moves into a module or is tested from `tests/` through what it opens.

`E1142` is emitted when an assignment, compound assignment, field assignment
or indexed assignment names a `const`. A constant is fixed at compile time and
is not a binding; declare an `erg` binding for a value that changes.

Several existing codes name their problem precisely rather than generically:

- `E1063` reports `` `if` condition must be `Bool`, found `T` `` for an `if` or
  `else if` condition, and `case guard must return `Bool`` for a case guard.
- `E1011` reports `cannot move frozen binding` when a binding with a live `abs`
  view is moved, and `cannot assign to frozen binding` when it is assigned to.
- `E1025` names `integer` as the expected operand type when an arithmetic,
  bitwise or shift operator is given a floating-point or `Bool` left operand
  (Actus arithmetic is integer-only), and never reports the same type as both
  expected and found. For the binding of a `for` over a range it also expects
  `integer`, and names a declared type or a type parameter that has the name
  of an integer type by its identity, such as `demo::Usize`.
- `E0009` is also reported for `while`, which is not an Actus keyword; the
  message names `loop`, `for` and `repeat`.

New diagnostics must use a new stable code, include a focused positive or
negative test, and document the code's category here. Strict-conformance codes
must remain inside the reserved `E1800`–`E1899` range and use the category
sub-range assigned above.

The documentation validator reports `E1840` for a missing or empty block on a
public declaration or on any private verb,
`E1841` for a missing contract section, `E1842` for an incomplete or
signature-restating summary, `E1844` for an ownership contradiction, and
`E1845` for a result guarantee that misrepresents implementation behavior.
Strict mode (`actus check`, `build` and `test` with `--strict`, for every
production source file of the package) currently enforces only `E1840`, `E1844`
and `E1845`. The content checks `E1841` and `E1842` are keyword based and not
reliable yet, so they are not reported by the CLI; they come with phase 56.
`E1843` is not
assigned and is not reported. Without `--strict` documentation is never checked.

The strict semantic check `E1820` (ADR-0153) is reported by `actus check` and
`actus build` with `--strict`, for every production source file of the package
and the entry file: a conditional that hands an owner over or releases it on one
path and leaves it held where another path ends is accepted without `--strict`,
where the owner is released at the end of that path, and in strict mode the
release must be written as `drop(name);`.

The source-limit validator measures code-bearing lines. Blank lines, Actus
`#` comments, and the `//` and `/* ... */` comments of Rust files do not count; inline
comments are ignored after the code on their line has been counted. Actus
triple-quoted `""" ... """` documentation blocks, single-line or multi-line, are
documentation and do not count either; code on the line of a closing `"""`
still counts. The strict commands measure the same files: every production
`.act` file of the package; a production file that does not lex or parse is
reported with its lexical or parse error in strict mode, not skipped. `E1850` is reported when a file exceeds the preferred
500 code-line size or `E1853` when a function exceeds the preferred 50
code-line size. These two are warnings in the report of `actus conformance`,
which does not fail the run, and errors under `--strict`.
`E1851` and `E1854` are strict split-required failures at 600 file lines and
60 function lines. `E1852` and `E1855` reject files above 800 lines and
functions above 80 lines respectively.

## Retired codes

A code the compiler can no longer emit is retired (ADR-0123). Its number stays
in the registry's `RETIRED` list and is never given to another diagnostic; it
has no catalog entry. The table names the code that reports the case now.

| Code | Former meaning | Reported now by |
| --- | --- | --- |
| `E1036` | Unknown method of a call written `receiver.name(...)` | `E1152` for the spelling itself; `E1069`, unknown verb, for `name(self: ROLE x, ...)` |
| `E1038` | Receiver of a method call whose type is not the type of `self` | `E1152` for the spelling itself; `E1025`, type mismatch for `self`, for `name(self: ROLE x, ...)` |
| `E1039` | Duplicate enum declaration found by semantic analysis | `E0005` for one file, `E1106` for two files of one module, `E1110` for two modules |
| `E1049` | Type of a pattern binding differs from the expected type | `E1048`; a binding takes the type of its payload, so only the pattern as a whole can differ from the subject |
| `E1064` | Binding used while an exclusive loan suspends it | `E1065` for a second use of the owner in the call that observes or lends it |
| `E1075` | Pack field with an access role other than `erg` or `abs` | `E0003`, from the parser |
| `E1080` | Malformed internal type name of a `for` range binding | `E1025`, the binding is not an integer type |
| `E1107` | Lexical failure with no error at a module boundary | The lexical error itself (`E0001`, `E0002`, `E0024`–`E0028`), with the path of the module file |
| `E1111` | One module owning two object units | None; a module that is imported more than once is loaded once |
| `E1150` | `if` or `case` value in a place or with a shape that code generation did not lower yet (ADR-0133) | None; every conditional value is accepted, in every expression position, including inside a branch of another conditional value |
| `E1154` | Call of a console verb that `std::io` no longer declares, and the unlabelled `print(x)` and `eprint(x)` (ADR-0084) | `E1021` for the unlabelled `print(x)` and `eprint(x)`, whose message names the labelled call and whose fix writes it; `E1069`, unknown verb, for `io::println(text: s)`, `io::print_int(value: v)`, `io::printb`, `io::printlnb`, `io::eprint`, `io::eprintln`, `io::eprint_int` and `io::flush()`, and for the same names called without a module path (`print_int(value: v)`, `printb(text: b)`); `E1012`, unknown parameter, for `print(text: s)` and `println(text: s)` |
