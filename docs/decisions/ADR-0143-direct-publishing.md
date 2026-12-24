# ADR-0143: Direct Publishing

- Date: 2026-12-07
- Scope: `actus publish` sending a publication to the registry service,
  `actus login` and `actus logout`, the registry service at
  `registry.actus-lang.org`, trusted publishing from GitHub Actions, and how
  the service writes a publication into `actus-lang/registry-index`

## Status

Accepted. Takes effect in release 0.6.0. The owner took the decisions listed
under "Decisions taken (2026-12-07)". Step 2 (the service) is built in
`actus-lang/registry` (release v0.3.0); step 3 (the compiler) is implemented
in release 0.6.0: [P1]
to [P5] and [P16] have the identifiers below, in `src/packages/registry/service/`,
`src/cli/publish/service.rs` and `src/cli/login.rs`. The rules are labelled
[P1] to [P16]. A rule that the compiler enforces gets its `REQ-` identifier in
the step that implements it, as in ADR-0141 and ADR-0142. A rule that only the
registry repositories enforce is traced there.

Implementation note of step 3: `actus publish --package` without `--out` runs
the gates in a temporary directory outside the package and sends the index line
and the provenance record they produced, the same bytes `--out` writes; the
temporary directory is removed afterwards. The tests answer the `curl` of the
transport with a script of their own placed first on `PATH`; no test touches the
network. The wait of [P4] is 5 seconds between asks and 20 minutes in all.

This record refines phase 2 of ADR-0142: it replaces the website token of
[O19] by a sign-in from the command line ([P5]), keeps trusted publishing
[O20] ([P7]), and says how the service writes the index [O21]: as a pull
request of its GitHub App that merges itself when the check passes ([P10]).
The package pages and the website sign-in of [O17] and [O18] come later and
are not part of this record.

## Context

Since ADR-0142 step 5 the registry works: a version is published by a pull
request to `actus-lang/registry-index`, the check `verify` builds the package
again from its commit, a maintainer merges, and the job `publish` uploads the
archive. The author has to fork the index repository, copy the files that
`actus publish --package` wrote and open the pull request by hand. Package
managers that people know (`cargo publish`, `npm publish`) publish with one
command. The owner decided that Actus publishes with one command too.

The registry builds every archive from source with the pinned compiler
([O11]). The service runs on Cloudflare Workers, which cannot run a native
`actus`. So the build stays in GitHub Actions, and the service is a front door:
it proves who publishes and hands the publication to the same check and the
same jobs as today.

This is a toolchain and operations decision. It adds no participant, role or
state to an Actus program. It changes the command line: `actus publish
--package` sends the publication instead of only writing files, and two
commands are added.

## Decision

### The flow

1. Once per machine the author runs `actus login`, which signs in with GitHub
   ([P5]). In GitHub Actions no sign-in is needed ([P7]).
2. `actus publish --package <owner>/<name>` runs the gates as today and sends
   the publication to the service ([P3]).
3. The service proves the publisher ([P6], [P7]) and opens a pull request in
   the index repository as its GitHub App ([P10]).
4. The check `verify` runs on it as on every pull request, taking the
   publisher from the service ([P12]). When it passes, the pull request merges
   itself through the merge queue ([P11]), and the job `publish` builds and
   uploads the archive as today.
5. `actus publish` waits and prints the outcome ([P4]).

Nothing in the check, the rebuild or the upload changes. The pull request is
still the audit record ([O21]).

### The command line

[REQ-CLI-0018] [P1] `actus publish --package <owner>/<name>` runs the gates of ADR-0139 and
ADR-0142 unchanged and then sends the publication to the registry of `--to`
(the default registry without it). The publication is the index line, the
names file line and the provenance record that the gates produced; the archive
is not sent, because the registry builds its own ([O11]).

[REQ-CLI-0019] [P2] `actus publish --package ... --out <dir>` writes the files of a pull
request to `<dir>` as today and sends nothing. It is the way to publish to a
registry that has no service, and to look at a publication before sending it.

[REQ-PKG-0080] [P3] The publication is sent with `POST <service>/v1/publications` as JSON,
over the `curl` transport of REQ-PKG-0018 extended to a request with a body.
The whole request, the token included, is passed to `curl` through standard
input and the answer is read from its standard output: neither is on the command
line, where the process list would show it, or in a file, which a stopped command
would leave behind (ADR-0155). A header with a control character is refused
before `curl` starts, because a line feed in it would write a second header. The service
of a registry is named by an optional field `service` of its `config.json`
(compilers that do not know it ignore it, REQ-PKG-0015); a registry without it
cannot be published to directly, and `actus publish` says so and points to
`--out`.

[REQ-CLI-0020] [P4] After the service accepts the publication, `actus publish` asks
`GET <service>/v1/publications/<id>` until the outcome is known, at most for a
bounded time, and prints one of: published (the archive answers at its
download URL), refused (with each finding of the check, code and message), or
still running (with the address of the pull request, when the time is up).
`actus publish --no-wait` returns once the service accepted it.

[REQ-CLI-0021] [P5] `actus login [--registry <name or URL>]` signs in with
the GitHub device flow of the registry's GitHub App: it prints a code and the
address `https://github.com/login/device`, the person confirms in the browser,
and `actus` receives a GitHub user token. It sends that token once to
`POST <service>/v1/sessions`, which reads the numeric account id from GitHub
and answers with a registry token of its own.

[REQ-PKG-0081] [P5] `actus` keeps only the registry token, in
`credentials.toml` of the Actus home directory, readable by the user only,
keyed by the registry URL; the GitHub token is dropped.

[REQ-CLI-0022] [P5] `actus logout` deletes the registry token locally and
revokes it at the service.

[REQ-CLI-0028] [P5] `actus whoami [--registry <name or URL>]` prints whom the stored sign-in
of the registry belongs to and until when it is valid, from `credentials.toml`
alone, without the network: `<login> (github:<account id>) on <registry>,
valid until <date>`, or `expired on <date>`. Without a stored sign-in it says
`not signed in to <registry>` and exits with status 1. It never prints the
token.

### The service

[P6] The service is a Cloudflare Worker at `registry.actus-lang.org`, built
from `actus-lang/registry`. A registry token is 32 random bytes; the service
stores only its SHA-256 in Cloudflare D1, with the account id, the time it was
made and the time it expires (90 days). A request with a registry token
publishes as that account.

[P7] Trusted publishing: in a GitHub Actions workflow the step
`actus-lang/registry/actions/publish` asks GitHub for an OpenID Connect token
with the audience `registry.actus-lang.org` and sends it instead of a
registry token. The service checks its signature against the keys GitHub
publishes, the issuer, the audience and the expiry, and accepts it only when
the claims
`repository_id` and `repository_owner_id` equal the source binding and the
owner account of the package ([O6], [O8]) and the claim `sha` equals the
commit of the provenance record. No secret is stored on either side.

[P8] Before it opens a pull request the service checks what it can check
without building: the request is well formed, the publisher is the owner (a
user owner) or one of its publishers (an organisation, [O7]), the version is
not in the index yet, and no pull request for the same version is open. A
publication that fails here is answered at once with the reason.

[P9] The service limits how often one account publishes (per hour and per
day) and refuses a body above a fixed size.

### Writing the index

[P10] The service writes a publication as a pull request of its GitHub App to
the index repository. The branch is `publish/<owner>-<name>-<version>`; the
commit holds the appended index line, the names file and the provenance
record, and on a first publication the account and source records, which the
service writes from the GitHub API. The pull request body ends with one line
that names who published: `Publisher: github:<account id>` for a person
signed in with a registry token ([P5], [P6]), or
`Publisher: github-workflow:<repository id>` for a GitHub Actions workflow
([P7]), because trusted publishing proves the repository the workflow runs
in, not a person. The App has only contents and pull request
write access to the index repository; it holds no storage key and no bypass
of the repository rules.

[P11] The App puts the pull request into the merge queue. The repository
requires the merge queue with the check `verify`, so publications that arrive
at the same time are checked and merged one after another, each against the
index as it will be.

[P12] For a pull request whose author is the registry App, `verify` takes the
publisher from the `Publisher:` line instead of the pull request author; for
any other author it keeps the author ([O7]). A `github:` publisher is checked
as an author is ([O7]: the owner itself, or one of its `publishers`). A
`github-workflow:` publisher is accepted when its repository id equals the
source binding of the package ([O8]) and that repository belongs to the owner
account ([O6]); the `publishers` list does not apply, so an organisation
publishes from its own repository without listing anyone. Only the App can
author a pull request as the App, and the App writes that line only for a
publisher it proved ([P6], [P7]). A pull request by the App without that
line, or with a line in another form, is refused.

[P13] A publication by pull request by hand ([O10]) stays possible, so a
registry keeps working when the service is down. Both paths meet in the same
check and the same merge queue.

### Errors and the record

[P14] The service never changes the index except through a pull request, and
never writes the storage. If it is down, nothing published is lost; a
publication it accepted and could not finish is a pull request that can be
merged or closed by a maintainer.

[P15] The service logs each request with the account id, the package, the
version and the outcome, without tokens.

[REQ-CLI-0023] [P16] `actus publish` with `--offline` refuses to send and says that
publishing needs the network; with `--out` it works offline as today.

### Steps

1. This record.
2. `actus-lang/registry`: the Worker (sessions, publications, status), the
   OpenID Connect check, the App client, the `Publisher:` rule of `verify`,
   and the publish action `actus-lang/registry/actions/publish`. Tests with
   fakes.
3. Compiler: [P1] to [P5] and [P16] with their identifiers, tests and
   documentation, in a compiler release.
4. Owner: the GitHub App (device flow on, contents and pull requests write on
   `registry-index`), its install, the Worker secrets, D1, the host
   `registry.actus-lang.org`, the merge queue on `registry-index`.
5. A dry run: `magradze/greeting` 0.1.1 by `actus publish` and by the publish
   action, a refused one, and the re-run of `publish` that checks the R2 lock
   answer in the cloud.

## What changes for a user

- `actus publish --package` sends the publication and waits for the outcome,
  where before it only wrote files. `--out` keeps the old behaviour.
- `actus login` and `actus logout` are new.
- A package can be published from GitHub Actions without a stored secret.

## Decisions taken (2026-12-07)

1. The service writes a publication as a pull request of its GitHub App that
   merges itself through the merge queue when `verify` passes ([P10], [P11]).
2. Sign-in from the command line is the GitHub device flow; the website
   sign-in comes later ([P5]).
3. Trusted publishing from GitHub Actions is in the first version ([P7]).
4. The service runs at `registry.actus-lang.org` ([P6]).
5. A workflow publication names the repository, `github-workflow:<repository
   id>`, not a person; `verify` checks it against the source binding ([P10],
   [P12]).

## Alternatives considered

- **The service commits to `main` directly.** Faster, but the App would need
  a bypass of the repository rules and `verify` would not see the
  publication. Rejected for [P10].
- **The service builds the archive.** A Worker cannot run `actus`; a build
  service of our own is a server to run and secure. Rejected; the build stays
  in GitHub Actions ([O11]).
- **A token made on the website ([O19]).** Needs the website and its sign-in
  first. Replaced by the device flow ([P5]); the website can add token
  management later.
- **Keeping the GitHub user token locally.** It expires after hours and its
  refresh needs the App secret. Rejected for the registry token of [P5].
- **The API on `packages.actus-lang.org/api`.** That host is the R2 bucket's;
  a Worker route on it mixes the read path with the write path. Rejected for
  [P6].
