# ADR-0135: `actus fix`

## Status

Accepted.

## Context

ADR-0127 gives a diagnostic structured fixes. A fix has an `applicability`,
`safe` or `review`, and edits that a tool can apply without recomputing
offsets; a `safe` fix "cannot change what the program means", and "tools
apply only `safe` fixes automatically". `actus check --format json` and the
language server's quick fixes show them, but no command applies them. An
agent or a person has to apply each edit by hand and run `check` again.

Two things make that slow:

- The semantic phase reports one error per run. A project with twenty sites
  of the same mistake needs twenty runs of `check`, one fix each.
- The rules that remove a form of the language (E1151, the hand-over role of
  REQ-OWN-0078, the receiver role of ADR-0134) are introduced together with a
  safe fix, so that the code that used the old form moves to the new one
  mechanically. That migration needs a tool that applies every safe fix of a
  whole program.

Some fixes touch more than one place. The fix of E1151 replaces `ins` by
`erg` at a local declaration; a call that passed that binding without a role
relied on the old inference of an `ins` local and must now write `ins`, or
the program is rejected again (E1016) after the first fix.

## Decision

`actus fix` applies the safe fixes of a whole program, in rounds, until none
is left.

### The command

[REQ-CLI-0001] `actus fix [file.act] [--strict] [--dry-run] [--format
<human|json>]` checks the program the way `actus check` with the same
arguments does and applies its `safe` fixes. It never applies a `review` fix;
it lists each one with its diagnostic, so a person or an agent decides.

[REQ-CLI-0002] The program is fixed in rounds. A round checks the program,
takes the safe fixes of its diagnostics in the order of their first edit
(source path, then span start), applies every fix whose edits overlap no edit
taken before it in the round, and starts the next round. The rounds end when
a check reports no diagnostic with a safe fix, when a round applies nothing,
or after 1000 rounds, which is reported as an error. The result does not
depend on the order of files on disk or of hash tables.

[REQ-CLI-0003] The rounds work on overlays (ADR-0127): no file is written
while they run. When they end, every changed source file is written once,
each through a temporary file in its directory that replaces it, so a
failure leaves every file as it was or as the tool wrote it, never partly
written. If a round fails internally, nothing is written.

[REQ-CLI-0004] With `--dry-run` nothing is written. The command prints a
unified diff of every file that would change, in path order, and the
diagnostics that would remain.

[REQ-CLI-0005] `actus fix` writes only `.act` sources of the program it
checks, inside the project directory; it never writes `Actus.lock`, the
manifest or a file outside the project. Besides `actus fmt`, it is the only
command that writes Actus sources.

[REQ-CLI-0010] `actus fix` never writes a source of the standard library or
of a dependency recorded in `Actus.lock`, even when a diagnostic there has a
safe fix: it lists that fix with its file and leaves the file unchanged. Those
sources belong to another project, which fixes them itself.

[REQ-CLI-0006] The exit status is 0 when the program checks without a
diagnostic after the fixes (or would, with `--dry-run`), and 1 when a
diagnostic remains; the remaining diagnostics are printed as `actus check`
prints them, after the summary of the fixes applied. A usage error exits as
other commands do.

[REQ-CLI-0011] The human output ends with the list of the files that were
changed (or would change, with `--dry-run`), in path order, each with the
number of fixes applied to it.

[REQ-CLI-0007] With `--format json` the result is one JSON document on
standard output, in the conventions of ADR-0127 (snake_case,
`schema_version`): the rounds, every applied fix with its code, title and
edits, the review fixes left, the files changed (or that would change), the
diff with `--dry-run`, and the remaining diagnostics.

### Fixes that touch several places

[REQ-CLI-0008] A safe fix may carry edits in several places of the program,
in one or several files; `actus fix` applies them as one unit, all or none,
under the edit rules of ADR-0127.

[REQ-CLI-0009] The fix of E1151 is such a fix: it replaces `ins` by `erg` at
the local declaration and writes `ins` at every call in the binding's scope
that passed the binding without a role and relied on the old inference of an
`ins` local, so the fixed program checks without a second round.

### What stays outside

`actus fix` does not reformat; it writes the edits of the fixes and nothing
else, and `actus fmt` stays a separate step. It does not apply `review`
fixes; a later flag may, after its own decision. Actus programs embedded in
Rust test strings or in Markdown are not part of a program it checks, so a
migration moves them with a script.

## Consequences

- A migration that comes with a safe fix is one command: `actus fix` on the
  project, after `actus fix --dry-run` to read the diff.
- The language server keeps offering the same edits as quick fixes; the
  command and the editor apply the same fixes.
- ADR-0134 (the receiver's role at the call site) migrates with `actus fix`.

## Alternatives Considered

### `actus check --fix`

Rejected. `check` never writes (bug #139 made that a rule); a flag that makes
it write would break the rule for one spelling of the command.

### Collect every diagnostic in one run

Rejected for now. The semantic phase stops at the first error by design, and
changing that touches every analysis. Rounds reach the same end state with
the existing phase, at the cost of more checks.

### Apply review fixes with a flag now

Rejected. A review fix changes behaviour; applying it in bulk would need its
own decision about what a tool may change without a person.
