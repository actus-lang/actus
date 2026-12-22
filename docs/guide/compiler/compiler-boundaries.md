# Compiler boundaries

Some behavior is implemented in the language, some in the standard library,
and some in the compiler or target runtime. Keep those responsibilities
visible.

Do not assume unsupported syntax such as unbounded loops, async execution,
closures, macros, an unbounded heap, or a target-specific runtime merely
because a design document mentions it. Do not use a future keyword in a current
example.

When a required capability is missing, record the exact diagnostic and identify
the parser, AST, semantic, codegen, runtime, tooling, and test work required.
The source program should remain an honest representation of the intended
contract while the capability is being designed.

## Project check

The project check lives in `src/project/check/`, independent of any front end.
It takes a request (the input, strict mode and unsaved files as source
overlays), loads the configuration under the `Require` lockfile policy, checks
the entry file or module in a compilation session and, in strict mode, the
package sources. It returns the findings in report order and can build the JSON
`check` document. `actus check` renders that outcome for the terminal and
`actus mcp` will return the document; neither has its own check logic, and
`src/project/check/` depends on neither `src/cli/` nor `src/mcp/`.

## Project fix

`actus fix` (ADR-0135) is built the same way. `src/project/fix/` runs the
project check in rounds on source overlays, applies the `safe` fixes of each
round, and returns an outcome: the fixes applied per round, the review fixes
and the fixes in sources it may not write, the changed files, the diff and the
remaining findings. It writes the changed `.act` files once, at the end,
through a temporary file in the same directory, and only inside the project:
never the standard library, a dependency recorded in `Actus.lock`, the lock or
the manifest. It never prints; `src/cli/fix/command.rs` and `src/cli/fix/report.rs`
render the outcome, and `src/project/fix/` depends on `src/project/check/`, not
on a front end.

The same module reads the semantic facts of a whole package. A facts request
(the input and the source overlays) loads the project exactly as a check does
and keeps the semantic models of the validated plan instead of discarding them;
`validate_compilation_plan` and the facts share one analysis path. The result is
one `FileFacts` per source file, with every span local to its file's text, or the
findings a check would report when the project does not load or analyze. A
`ProjectFacts` also answers which bindings are in view at a 1-based line (and
optionally a 1-based column) of one file, given by path. A binding is in view
when its declaration starts at or before that place inside its scope, which is
the smallest block scope the analyzer recorded around it (a verb parameter's is
the verb). Each one reports its name, role, type, declaration with line and
column, and its ownership and access state at that place with the event that
caused it (ADR-0128): the analyzer records, for each binding, the ordered events
that change its state (a move with the construct that caused it, a drop, a
freeze or release by a view, a loan and its return, a restore at the start of a
branch, a join after a construct), and the state at a place is the state after
the last event that starts at or before it. A value moved on line 5 is owned on
line 4 and moved on line 6, and the else branch of an `if` whose then branch
moved the value sees it owned. The history is only recorded: the analyzer never
reads it, and in a debug build every analysis checks that replaying it ends in
the state the model records.
