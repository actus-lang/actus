# Complete reference details

This page preserves the complete technical detail for this source section. The shorter handbook pages explain the subject first in everyday language.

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

### Semantic model

The facts behind `actus/semanticModel` (bindings with ownership and access
state, borrows, loans, cleanup, literals, packs, serializations, declarations
and target capabilities) are compiler-owned: `SemanticFacts::collect` in
`src/semantic/facts/` builds them as typed values with byte spans, and carries
no protocol type. The language server only renders them, adding LSP ranges and
JSON, so another front end reads the same facts without touching `src/lsp/`.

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
