# ADR-0145: Yanking a Published Version

- Date: 2026-12-08
- Scope: `actus yank`, the yank endpoint of the registry service, the pull
  request kind `yank` of the check `verify`, and what the job `publish` does
  with it

## Status

Proposed. It builds the yank that ADR-0139 [R2] defines and ADR-0142 left to
phase 2, on the service of ADR-0143. The rules are labelled [Y1] to [Y7]. A
rule that the compiler enforces gets its `REQ-` identifier in the step that
implements it; a rule that only the registry enforces is traced there. The
owner took the decisions listed under "Decisions taken (2026-12-08)".

## Context

A published version is never changed or deleted ([R2] of ADR-0139). An owner
can still say that a version should not be chosen any more, because it has a
bug or was published by mistake: the version is **yanked**. A new resolution
does not select it, but a lockfile that names it still builds, and its archive
stays where it is. The index line carries the flag `yanked`, and the compiler
already honours it ([R2], REQ-PKG-0020). What is missing is a way to set it:
today only a pull request by hand that edits the line, which `verify` treats
as a publication and refuses.

This is a registry and toolchain decision. It adds no participant, role or
state to an Actus program. Yanking changes which version a new resolution
chooses; it never changes a program that is already locked.

## Decision

### The command

[REQ-CLI-0029] [Y1] `actus yank <owner>/<name>@<version> [--undo] [--reason <text>]
[--registry <name or URL>] [--no-wait]` asks the service of the registry to
yank that version, or with `--undo` to take the yank back. `--reason` is
written into the body of the pull request, for the record, and nowhere else;
the index line gets no new key. It needs the sign-in of `actus login`
(ADR-0143 [P5]); `--offline` is refused. It prints `accepted` with the address
of the pull request and waits for the outcome as `actus publish` does
(ADR-0143 [P4]): `yanked <owner>/<name> <version>` (or `unyanked`) once the
pull request is merged, `refused` with each finding, or the address when the
time is up.

A yank is always the decision of a person. The tools of `actus mcp` never yank
([O22] of ADR-0142), and a workflow token of trusted publishing (ADR-0143
[P7]) cannot yank: only a registry token of `actus login` can.

### The service

[Y2] `POST <service>/v1/yanks` takes `{"name": "<owner>/<name>", "version":
"<version>", "yanked": true}` (or `false` for an undo), and optionally
`"reason": "<text>"` of at most 500 characters, with a registry token. A
workflow token of trusted publishing is refused (`NOT_A_PERSON`).
The service refuses with a code and a message, before it opens anything, when:

- the version is not in the index (`VERSION_NOT_FOUND`);
- the account of the token may not act for the owner of the package: it is
  neither the owner account (a user) nor a publisher that the owner lists (an
  organisation), the same rule as for publishing ([O7] of ADR-0142)
  (`NOT_OWNER`);
- the line already has that value of `yanked` (`ALREADY_YANKED`,
  `NOT_YANKED`);
- a pull request for the same version is open (`PULL_REQUEST_OPEN`);
- the rate limit of ADR-0143 is reached (yanks count with publications).

Otherwise it opens a pull request of its GitHub App that changes exactly that
line, ends the body with `Publisher: github:<account id>`, asks for auto-merge
and answers 202 with its number. `GET /v1/publications/<number>` answers its
state, as for a publication.

### The check

[Y3] `verify` knows a third kind of pull request, `yank`, beside
`publication` and `maintenance`: a pull request whose only change is one line
of one file `index/<owner>/<name>`, where the line before and after are equal
in every key except `yanked`. It passes when the publisher (the author, or the
`Publisher` line of a pull request of the App) may act for the owner of the
package, by the rule of [O7] of ADR-0142: the owner account itself, or a
publisher that an organisation lists; a workflow never. It builds nothing: the archive does not change. A pull request that
changes `yanked` together with anything else is refused, so a yank can never
carry a publication or an edit of another line.

### The jobs after the merge

[Y4] The job `publish` sees an index change with no new version: it builds
nothing and uploads no archive. It writes the changed index file to the
storage, so that readers of the registry see the yank, and the catalog of
ADR-0144 is written again, so the version leaves or returns to `versions` of
`search.json`.

### What a yank does to a user

[Y5] Nothing in the compiler changes. A new `actus lock` or `actus add` does
not select a yanked version; a lockfile that names it still builds; an
`actus lock` that moves away from it says so ([R2] of ADR-0139).

### Steps

1. This record.
2. The registry: the endpoint of [Y2], the kind `yank` of [Y3] in `verify`,
   and [Y4] in the job `publish`, with their tests; a release of
   `actus-lang/registry`, and the index repository pinned to it.
3. The compiler: `actus yank` of [Y1].

## What changes for a user

- `actus yank` is a new command. A version can be yanked, and the yank taken
  back, without a pull request by hand.

## Decisions taken (2026-12-08)

1. **A yank can be taken back** (`--undo`), because a yank by mistake would
   otherwise hide a good version for good; the archive and the line never went
   away, so taking it back changes only the flag.
2. **Only a signed-in person may yank** (registry token), never a workflow, so
   that a compromised workflow can publish at most a new version and never hide
   the good ones. The person is the owner account, or for a package of an
   organisation a publisher that the organisation lists, the same people who
   may publish it.
3. **A reason is optional** (`--reason <text>`) and goes into the body of the
   pull request only; the index line gets no new key.

## Alternatives considered

- **Yank by deleting the line.** It would break every lockfile that names the
  version and the immutability of [R2]. Refused.
- **A yank that the service writes directly to the index, without a pull
  request.** It would leave the audit record of [O21] of ADR-0142 and need a
  second writer of the index. Refused.
