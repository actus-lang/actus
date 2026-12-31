# LSP and editor behavior

This page holds the full detail of its subject. The shorter handbook pages explain the subject first in everyday words.

## LSP and editor behavior

The compiler-backed LSP supports a workspace/document model with versioned
overlays and module-aware analysis. An agent changing language syntax must
consider all of the following, not only compiler acceptance:

- diagnostics and source spans;
- hover and semantic model data;
- completion and signature help;
- definition/navigation;
- rename and open-document overlays;
- semantic tokens;
- code lenses;
- formatting and idempotence;
- cancellation, stale versions, and invalid ranges;
- URI normalization across platforms;
- malformed JSON-RPC and missing documents without process termination.

Unsaved source must be analyzed consistently with the current in-memory
workspace. A new syntax is not complete if the LSP treats it as invalid,
reorders its docstrings, or reports stale module interfaces.

### Package analysis

A document that is part of a package is analyzed the way `actus check <file>`
analyzes it: the same module plan, the same hierarchical scope validation and
the same semantic analysis, inside one compilation session whose files are the
open documents. The editor therefore reports the diagnostics of the command
line (same codes, messages and spans), placed on the file that holds each one;
the document itself gets the error at the import declaration through which a
failing file is reached. Every analysis of an open document publishes its list
for that document, empty when there is nothing to report. The analysis is kept
per document for one state of the workspace, and the diagnostics, the semantic
model and the memory graph of a document version share it (ADR-0127).

### Definition and completion in a package

Go to Definition looks a name up in this order: a parameter or local binding
in scope (declared before the use), a top-level declaration of the same file
(visible in the whole file, so a verb declared below its call site is found),
a declaration of a sibling `.act` file of the same directory module (no import
is needed, ADR-0018), then the imports. A local binding in scope wins over a
top-level declaration of the same name. For a package that checks, the sibling
declarations are the declaration facts of the analysis `actus check` runs; for
a package that does not, the files of a module directory are read and only
names and ranges are taken from their syntax.

Two modules can each declare a struct, a role or a constant of one name
(ADR-0141). Go to Definition on `left::Header` or `right::LIMIT` goes to the
declaration of the module the qualifier names, and an unqualified name inside a
module file is the declaration of that module. A name that two `open` imports
offer has both declarations as its definition, hover lists each offer with the
qualified spellings that say which one is meant, and such a name is not renamed and
has no references. A declaration whose name has a twin in the package is shown by its
qualified name in hover (`verb left::make(abs n: Int) -> left::Header`); a unique name
is shown as written. Member completion offers the fields of a struct declared in
the program or in a sibling file of the directory, and of a struct that an import
exports, by the module the type is written after (`left::Header`) or the `open`
import that exports it.
The MCP tools `check`, `signature` and `binding_state` report each module's own
types (`left::Header`, `right::Header`).

Signature help of a call written after a module (`left::make(`) is the signature of
that module's verb, qualified like the hover when the name has a twin, also while the
call is being typed. A call with no module before it that the analysis judged shows the
method or the verb that it names; a call that is still being typed shows the verb of
the file and each method of that name.

When the package checks, the analysis keeps an index of its declarations and of the
places that use them, and definition and hover read it, so two declarations of one
name are never mixed up. When the package does not check there is no index, and the
answer comes from the names in the file and its imports: a name written after a
module is still that module's declaration and never the file's own declaration of
the same name. The verbs that take a struct of another module as `self` are offered
after `x.` as a call qualified with that module (`left::read(self: abs x, )`).

A verb of a module and the method of a role can have one name (`bump(self: ins c)` can
reach either). The analysis records what each call names, by the type of the participant
that performs the action, and the editor reads that record: definition, hover, signature
help and the call hierarchy show the one callee. A rename of a method, and its references,
take the method as one action: its declaration in the role, every performance and every
call of it, and never the verb of the same name. Every file that declares the method has
to be open. Without a record (the package does not check, the file has no package, the
verb is for another target) such a call shows the verb and every method that it can
name, and no rename is offered that could change the wrong one (REQ-DIAG-0036,
REQ-DIAG-0037).

A failure of `Actus.toml` (a dependency key that is no module name, a path
dependency that is no library) or of `Actus.lock` (out of date) is published on
that file, as `actus check` and the MCP `check` tool report it, and the documents
of the package show no error that follows from it. Hover, definition and
completion across modules answer nothing until the configuration loads. The
server analyzes only `.act` files as programs.

Completion is requested by the first letter of a type and by `:` and `.`.
While the line being typed does not parse (`adapters::`, `erg x = foo`), the
program is read without that line, and when that fails too, the program the
document last parsed to is used for names only, never for positions. Local
bindings and parameters of the verb around the cursor come from the facts of
the package analysis (with their role, type and state), or from the analysis of
the document alone, or, last, from the syntax as bare names. After
`namespace::` only the public items of that import are offered. After `Enum.`
the variants are offered. After `x.` the fields of the struct that `x` is are
offered, and the verbs whose `self` parameter takes the type of `x`: accepting
one replaces `x.` with the call in the one form of ADR-0134,
`verb(self: ROLE x, )`, with the role the signature declares. The methods of a
`perform` or `role` block are not offered yet.

### Semantic model

The facts behind `actus/semanticModel` (bindings with ownership and access
state, views, loans, cleanup, literals, packs, serializations, declarations
and target capabilities) are compiler-owned: `SemanticFacts::collect` in
`src/semantic/facts/` builds them as typed values with byte spans, and carries
no protocol type. The language server only renders them, adding LSP ranges and
JSON, so another front end reads the same facts without touching `src/lsp/`.
For a document of a package the facts come from the analysis of the package
(the one `check` runs), split to the document's file; a package that does not
check answers `state: "invalid"` with a `reason` naming the first failure.
The `type` of an entry of `literals` is the type of the value that the literal
hands over: a literal without a suffix takes the type of the place that receives
it, so the `1.5` of `erg x: f32 = 1.5;` is an `f32` (ADR-0127).

### Memory graph

`actus/memoryGraph` builds `nodes`, `edges` and `transitions` from the same
facts. Every binding node has `scalar` (`true` for a scalar type, which has no
ownership state). `transitions` lists, per binding and in binding order, the
declaration entry (`source: "semantic-analysis"`) and then one entry per event
of the ownership history in the order the compiler recorded them
(`source: "ownership-history"`, ADR-0128). An event entry has `node`, `kind`
(`moved`, `dropped`, `reinitialized`, `frozen`, `released`, `loaned`,
`returned`, `restored`, `joined`), `from` and `to` (`{ownership, access}`),
`range` (UTF-16 LSP range of the cause) and `cause`, an object with a `kind`
(for example `datArgument`, `view`, `loan`, `branchStart`) and the names it
involves (`callee`, `parameter`, `borrowId`, `loanId`, `holder`, `construct`).
For `erg data` moved by `take(bytes: dat data)`:

```json
{"node":"binding:2","kind":"moved","from":{"ownership":"Active","access":"Mutable"},"to":{"ownership":"Moved","access":"Mutable"},"range":{"start":{"line":5,"character":24},"end":{"line":5,"character":28}},"cause":{"kind":"datArgument","callee":"take","parameter":"bytes"},"source":"ownership-history"}
```

The cleanup nodes stay the compiler's cleanup plan (`actions`). A document
that has no analysis answers `transitions: []`.

### Quick fixes

The server offers the fixes of `actus check --format json` as `quickfix` code
actions (ADR-0127). They come from the same compiler functions, so the person
in an editor gets the fix an agent gets: one code action per fix, titled like
the fix, with an edit on the document and the diagnostic it answers. A fix
whose applicability is `safe` is marked preferred; a `review` fix is offered
but never preferred, because it changes behavior or removes code.

The fixes are recomputed from the open document's text on every request, so
unsaved edits are what a fix sees, and edit ranges are in UTF-16 units like
every other response. A request with `context.only` that does not name
`quickfix` gets no quick fixes. In a package, a fix needs the declaration it
names (a struct, an enum, a verb) in the document itself; a declaration that
lives in another file of the package gets the diagnostic without a fix.
