# ADR-0142: Registry Operations

- Date: 2026-12-06
- Scope: the repositories, trust boundaries, owner identity, provenance,
  archive storage and publishing workflow of the package registry of ADR-0139,
  and the path from its phase 1 to phase 2 (trusted publishing, sign-in and
  package pages)

## Status

Proposed. The owner took the decisions listed under "Decisions taken
(2026-12-06)". Implementation status: step 2 of "Steps" is implemented in the
compiler: [O8] as REQ-PKG-0073 and REQ-PKG-0074, [O9] as REQ-PKG-0075,
REQ-PKG-0076 and REQ-PKG-0077, and the archive test of [O12] as
REQ-PKG-0078. Step 3 is implemented in `actus-lang/registry` (the verifier,
the rebuild, the upload over a list of stores, the copy job, their actions and
the templates and operations guide for the index repository), with its own
tests. Steps 4 and 5 and phase 2 are not implemented. The rules are labelled
[O1] to [O22]. A rule that the compiler
enforces gets its `REQ-PKG-<NNNN>` identifier in the step that implements it,
as in ADR-0141. A rule that only the registry repositories enforce is verified
by the tests of those repositories and is traced there; it gets no identifier
in the compiler's trace, because the registry service is not part of the
qualified tool.

This record amends ADR-0139 in three places, each marked there: the pull
request of a publication carries no archive ([O10]), there is no GitHub
release copy of the archives, and the upload is built for a second,
independent store that is added later ([O14]), and the index repository is
joined by a code repository ([O1], [O2]).

## Context

ADR-0139 decided the index format, resolution, the cache, the gates of
publishing and the compiler side of the registry. It left the index
repository, its CI and the hosting at `packages.actus-lang.org` to be set up
outside the compiler. This record decides how.

The goal is that phase 1 (publishing by pull request) is built so that phase 2
(direct uploads with trusted publishing, `actus yank`, `actus login`, package
pages) only adds to it. Nothing of phase 1 is to be rebuilt for phase 2: the
storage layout, the identity of an owner, the binding of a package to its
source and the audit record stay the same.

This is a toolchain and operations decision. It adds no participant, role or
state to an Actus program. Two parts change what the compiler accepts, both in
the manifest and in `actus publish`, not in Actus source: the manifest key of
[O8], which a manifest may hold from then on, and the git rules of [O9], which
refuse a publication that is refused nowhere today. Both are
listed under "What changes for a user" and are shown to the owner before they
are implemented.

## Decision

### Two repositories: data and code

[O1] `actus-lang/registry-index` holds data only:

- `config.json`, `index/<owner>/<name>` and `owners/<owner>` of ADR-0139;
- `accounts/<owner>`, the identity of an owner ([O6]);
- `sources/<owner>/<name>`, the source binding of a package ([O8]);
- `provenance/<owner>/<name>/<version>.json`, the source of a published
  version ([O9]);
- the workflow files that call the actions of `actus-lang/registry`,
  `CODEOWNERS` and a `README`.

It holds no script and no program code. Its history is the audit record of
ADR-0139: who published what, when, from which commit.

[O2] `actus-lang/registry` holds the code: the verifier of a publication pull
request, the uploader, the backup job and, in phase 2, the service of [O18] to
[O21]. It has tagged releases. The workflows of the index repository use its
actions by full commit hash; moving the pin is a reviewed pull request to the
index repository.

Reason: data and code change at different rates, by different people, under
different permissions. Publications are pull requests from anyone; code
changes are maintainer work. Mixing them puts code commits into the audit
record and lets a publication pull request touch the code that checks it. The
phase 2 service lands in `actus-lang/registry` without moving anything.

### Trust boundaries

[O3] The jobs that check a pull request are untrusted. They run on the
`pull_request` event with `permissions: contents: read`, hold no secret, and
never run on `pull_request_target`. A job that holds a secret never consumes
an artifact that a pull request job produced.

[O4] Publishing after a merge is two jobs, both only on a push to the
default branch. The job `rebuild` holds no secret: it builds every new
version again from its recorded commit ([O11]), which runs the package's own
tests, and hands the archives to the next job as a workflow artifact. The job
`upload` runs in a protected environment that holds the storage key, which can
write the registry bucket and nothing else. It runs no package code and no
compiler: it uploads an archive only when its `sha256` equals the merged index
line, so the bytes are the ones the reviewed line names whoever built them. It
uses nothing that a pull request job built.

[O5] The default branch is protected: no direct pushes, required checks, a
merge queue. `CODEOWNERS` requires a maintainer's review for `.github/`,
`config.json`, `accounts/` and `sources/`, so a change of a workflow, of an
identity or of a source binding is always seen by a person.

### Owners are numeric GitHub accounts

[O6] An owner name of ADR-0139 ([R3]) is a GitHub user or organisation name,
and names can be renamed and later taken by another account. So the registry
binds each owner to the numeric id of its account in `accounts/<owner>`:

```json
{"id":1234567,"kind":"user","provider":"github"}
```

Every record of the registry (an index line, a provenance, account or source
record) is compact JSON on one line with its keys in alphabetical order and a
newline at the end, so a record has exactly one byte form.

The record is written by the first publication of the owner, from the GitHub
API, and reviewed under [O5]. A later publication whose account id differs
from the record is refused: the name was renamed or recreated. The identity is
the pair of provider and id, so a second provider can be added later without
changing a record.

[O7] A user owner publishes when the author of the pull request has the id of
the record. An organisation owner lists the ids of the accounts that may
publish for it in its record (`"publishers": [...]`); the first list is set in
the review of its first publication, and every change of the list is reviewed
under [O5]. Phase 2 adds trusted publishing ([O20]), where the organisation is
proven by the repository the workflow runs in.

### A package is bound to its source

[O8] The manifest of a package that is published to a remote registry names
its source:

```toml
[package]
name = "wire"
version = "1.2.0"
repository = "https://github.com/work/wire"
```

[REQ-PKG-0073] `repository` is exactly
`https://github.com/<account>/<repository>`: the account is ASCII letters,
digits and single hyphens, does not start or end with a hyphen, and has at most
39 characters; the repository name is ASCII letters, digits, `.`, `_` and `-`,
and is not `.` or `..`; there is no trailing slash, `.git` suffix, query or
fragment. A malformed value is `E1800` that names the key and the form.

[REQ-PKG-0074] `repository` is optional for `check`, `build` and the local
registry, and required by the gate `manifest` of `actus publish --package`.
The manifest does not name the directory of the package inside the repository: `actus publish` reads it from
git ([O9]), so it cannot be written wrong.
The registry requires that the account of the repository has the id of the
package owner ([O6]), so a package of `work` is built from a repository of
`work`. The first publication of a package records the repository id (the
numeric one, which survives a rename) in `sources/<owner>/<name>`; later
versions must come from the same repository, and moving a package to another
repository is a reviewed change of that file.

Reason: the binding of a package to its repository is what phase 2 trusted
publishing checks ([O20]), and the package pages link to it. Writing it in a
pull request text would leave it out of the data and would have to be redone.

[O9] `actus publish --package` records the commit it publishes. It runs `git`
(as a child process without a shell, as the `curl` transport of REQ-PKG-0018
does) to read the commit of `HEAD` and the directory of the package relative
to the root of its work tree. It refuses, before any other gate writes
anything:

- [REQ-PKG-0075] a package that is not inside a git work tree, or whose git
  cannot be started, or that has no commit: the registry builds only from
  a recorded commit, so a publication without one would be refused later, and
  the author is told now that publishing needs a git repository and a commit;
- [REQ-PKG-0076] a file that the archive holds and that is untracked, ignored,
  or different from `HEAD` in the work tree or the index, with the list of
  those files (package-relative, `/` separators, sorted). A file the archive
  does not hold may change freely.

There is no option that skips these rules. The local `actus publish` without
`--package` does not read git and is unchanged. The gate is `source`, right
after the manifest gates, and `git` runs with every `GIT_*` environment
variable removed.

[REQ-PKG-0077] The publication writes
`provenance/<owner>/<name>/<version>.json` to its output directory, one JSON
object on one line with the keys in alphabetical order and no space after `:`
or `,`, followed by a newline:

```json
{"commit":"<40 hex digits>","directory":"libs/wire","repository":"https://github.com/work/wire","tag":"libs/wire/v1.2.0"}
```

The tag is `v<version>` for a package at the root of its repository, and
`<directory>/v<version>` for a package below it, the form Go uses for modules
below the root of a repository, so several packages can share one repository
without two of them wanting one tag. `directory` is empty at the root. The
registry checks that the tag exists and names the
commit. The commit, not the tag, is what the registry trusts, because a tag can
be moved.

### What a pull request carries, and what the registry builds

[O10] A publication pull request carries the index line, the names file and the
provenance record that `actus publish --package` wrote. It carries no archive;
a pull request that adds a file outside `index/`, `owners/`, `accounts/`,
`sources/` and `provenance/` is refused. The archive stays in the output
directory for the author to inspect.

A pull request that changes no path below those five directories is not a
publication but a maintenance change (a workflow, the pin of
`actus-lang/registry`, `stores.json`, the README): the check passes it with no
lookup and no rebuild, and a maintainer reviews it before the merge. A pull
request that changes both records and other files is refused. (Added in
actus-lang/registry v0.1.2, after the dry run of step 5 found that the
required check blocked every maintenance change.)

[O11] The registry builds every archive itself. The verifier checks out the
recorded commit and runs `actus publish --package` with the registry compiler
([O15]) on it. The index line it writes must equal the line of the pull
request, byte for byte; on a difference the verifier names the field and the
expected value. The job `rebuild` of [O4] does the same again after the
merge, and the job `upload` checks that each archive's `sha256` equals the
merged line before it uploads. What is
published is always what the registry built from public source.

[O12] The archive format is a frozen contract. The archive is deterministic
(REQ-PKG-0057, REQ-PKG-0067), and rebuilding an old version must give the same
bytes years later. A change of the archived file set or of the header layout
is a new archive format with its own version, never a silent change.

[REQ-PKG-0078] A test of the compiler pins the bytes of the archive of a fixed package by its checksum.

### Storage

[O13] The registry is served at `packages.actus-lang.org` from Cloudflare R2
through its custom domain; the `r2.dev` address is off. The upload job writes
the archive first and the index and names files after it, so an index never
names a missing archive. It never overwrites an archive: a bucket lock rule
keeps every object under the archive prefix for good. Archives are served as
immutable with a long cache lifetime; index and names files with a short one.

[O14] The upload job writes every archive to a list of stores named in one
place of the index repository, each a store with the S3 interface, which R2
has. The registry opens with one store, R2 with its bucket lock ([O13]); no
paid second store is run yet. A second store with an independent provider and
independent credentials is added later by adding it to the list and running
the copy job of `actus-lang/registry` once, which copies every archive that
the index names and checks each `sha256`; the upload code does not change.
When it is added, the preferred store is Backblaze B2 with Object Lock in
compliance mode, in its own account. Until then the protection is the bucket
lock, and rebuilding from source ([O11]) for the archives whose source still
exists. The repair procedure (rebuild the storage from the index repository and
the stores) is written down and run once before the registry opens. This
replaces the GitHub release copy of ADR-0139: one release per published
version does not scale, and a source repository can be deleted by its author,
so rebuilding from source alone is not a backup.

### The registry compiler

[O15] The index repository pins one Actus release, by version and `sha256`,
in one place; the verifier and the upload job use it. `config.json` names it in
an extra field, which compilers ignore (REQ-PKG-0015), so a publisher can see
which compiler the registry builds with. Moving the pin is a reviewed pull
request and never changes a published line.

### Merging

[O16] In phase 1 a maintainer approves every publication, under required checks
and the merge queue. Merging without a person later is a change of branch
protection for pull requests that only add to the files of the author's own
owner, not a change of code.

### Phase 2: package pages, sign-in and direct publishing

[O17] The package pages are static. The service generates them from the index
repository and the archives (the description, the versions, the public verbs
with their role signatures, the effect set) and serves them from Cloudflare,
where `actus-lang.org` runs. Reading a page or searching needs no sign-in.

[O18] Sign-in is with GitHub only, through the user authorisation of a GitHub
App owned by `actus-lang`, asking for the identity of the user and nothing
else (no repository access). The service runs as a Cloudflare Worker in
`actus-lang/registry`. It keeps sessions in signed, `HttpOnly`, `Secure`,
`SameSite=Lax` cookies and its own records in Cloudflare D1. A signed-in user
is the account id of [O6]; there are no Actus passwords and no second user
database.

[O19] `actus login` is the fallback for publishing without CI: a signed-in
user creates a token on the site, scoped to one owner, with an expiry. The
service stores only a hash of it.

[O20] Direct publishing uses trusted publishing: a GitHub Actions workflow
sends its OpenID Connect token, and the service accepts it when the
`repository_id` and `repository_owner_id` claims equal the binding of [O8] and
the identity of [O6]. No secret is stored on either side.

[O21] The service writes the index through the index repository, as commits of
its GitHub App, and the upload job of [O4] stays the only writer of the
storage. A direct publication and a yank in phase 2 are therefore in the same
audit record as a phase 1 pull request.

[O22] Agents use the registry through the compiler's own MCP server,
`actus mcp`, not through a separate service. Its registry tools wrap the
commands that already exist: searching, the facts of a package (versions,
owner, effects, public verbs with their roles), `actus add`, `actus lock
--upgrade`, and preparing a publication with `actus publish --package`. A
tool never publishes or yanks: both act outside the project and cannot be
undone, so a person confirms them. Text that a package author wrote (a README,
a docstring) is returned marked as data, apart from the facts the compiler
computes. A static registry cannot list its packages, so the job `upload`
also writes a search catalog, `search.json`, from the index; its form, and the
tools, are decided in their own record before they are built.

### Steps

1. This record (no code).
2. Compiler: [O8], [O9] and the archive test of [O12], with their
   `REQ-PKG` identifiers, tests and documentation, in a compiler release.
3. `actus-lang/registry`: the verifier, the upload job over a list of stores
   and the copy job of [O14], with tests against a local `file://` registry
   and two local stores.
4. `actus-lang/registry-index`, the R2 bucket, its lock rule, the custom
   domain and branch protection, set up by the owner from a written
   procedure. The second store is not set up in this step.
5. A dry run: a test package of the owner published end to end, then removed
   from the index before the registry opens. The repair procedure of [O14] is
   run once.

Phase 2 ([O17] to [O22]) starts after the registry is open.

## What changes for a user

- A manifest may hold `repository` in `[package]`. Today it is an unknown
  field (`E1800`). A package that uses it needs the compiler release of step
  2, which its `minimum_compiler` says (REQ-PKG-0069).
- `actus publish --package` without `repository` is refused at the gate
  `manifest`. Outside a git work tree it is refused, and in a work tree with
  uncommitted changes to archived files it is refused with the list of those
  files. The local `actus publish` without `--package` is unchanged.

## Decisions taken (2026-12-06)

1. Two repositories: `actus-lang/registry-index` for data and
   `actus-lang/registry` for code ([O1], [O2]).
2. The source of a package is in its manifest (`repository`), bound to the
   repository id at the first publication, and the commit is recorded
   ([O8], [O9]).
3. Owners are numeric GitHub account ids ([O6]).
4. The registry builds every archive from public source and stores it in R2
   with a bucket lock ([O10], [O11], [O13]).
5. A maintainer approves publications in phase 1, with automation as a later
   change of branch protection ([O16]).
6. The registry compiler is pinned by version and checksum ([O15]).
7. Sign-in is GitHub through a GitHub App, run on Cloudflare, with no
   third-party sign-in service ([O18]).
8. The manifest names only `repository`; the directory of the package comes
   from git, and the tag is `v<version>` or `<directory>/v<version>` ([O8],
   [O9]).
9. `actus publish --package` outside a git work tree is refused at once, with
   no option to skip it ([O9]).
10. No paid second store is run yet. The upload works over a list of stores so
    that one can be added later without a code change, Backblaze B2 with
    Object Lock being the preferred one ([O14]).
11. Publishing after a merge is a job without secrets that rebuilds and a
    job with the storage key that only checks checksums and uploads ([O4]).
12. Agents reach the registry through `actus mcp`; publishing and yanking
    stay with a person ([O22]).

## Consequences

- Publishing needs a public GitHub repository and a tag. This is a narrower
  door than uploading an archive, and it is the one phase 2 keeps.
- What a consumer downloads was built by the registry from a known commit, so
  the source of every archive can be checked by anyone.
- A pull request's line must equal the registry's line. An author on Windows
  whose git checkout converts line endings gets a different `sha256` and is
  told the expected line; the fix is an `.gitattributes` rule, which the
  publishing guide shows.
- GitHub is the only identity provider and the only place source is read from.
  The records name the provider, so adding another later changes no record.

## Alternatives considered

- **One repository for data and code.** A publication pull request could
  change the checks it runs under, and code commits enter the audit record.
  Rejected for [O1], [O2].
- **The source in the pull request text.** It is not data, and trusted
  publishing needs the binding anyway. Rejected for [O8].
- **A manifest key for the directory of the package in its repository.** One
  more thing to write, and one that can be written wrong, for a fact git
  already knows. Rejected for [O8].
- **An option that publishes from outside git or from a changed work tree.**
  The registry cannot build what no commit holds. Rejected for [O9].
- **Owners by user name.** A renamed name can be taken by another account.
  Rejected for [O6].
- **The author's archive in the pull request.** Binary files in the audit
  record, and the published bytes would be the author's, not the registry's.
  Rejected for [O10], [O11].
- **Archives as GitHub release assets as the second copy.** One release per
  version, under the same provider as the source. Rejected for [O14].
- **A paid second store from the first day.** A cost before there is anything
  to protect; the list of stores makes adding it later a configuration
  change. Deferred under [O14].
- **Firebase Authentication, Auth0 or a similar service for sign-in.** A
  second user database and a second vendor for an identity that is a GitHub
  account in any case. Rejected for [O18].
- **Merging without a person from the first day.** The checks have not met
  real publications yet. Rejected for [O16].
