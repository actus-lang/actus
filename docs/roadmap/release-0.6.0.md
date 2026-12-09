# Release 0.6.0

Release 0.6.0 publishes a package with one command (ADR-0143, step 3). The
plans of [release 0.5.0](release-0.5.0.md) are unchanged.

## Direct publishing (ADR-0143)

- `actus login [--registry <name or URL>]` signs in with GitHub through the
  device flow. The service named by the `service` field of the registry's
  `config.json` gives the client id of its GitHub App and exchanges the GitHub
  token for a registry token of its own. Only the registry token is kept, in
  `credentials.toml` of the Actus home, readable by its owner only
  (REQ-CLI-0021, REQ-PKG-0080, REQ-PKG-0081).
- `actus logout` revokes the registry token at the service and removes the
  local entry, also when the service refuses the revocation (REQ-CLI-0022).
- `actus publish --package <owner>/<name>` without `--out` runs the gates,
  sends the index line and the provenance record to the service and waits for
  the outcome: `published` with the archive address, `refused` with each
  finding, `failed`, or the pull request address after 20 minutes.
  `--no-wait` returns once the service accepted the publication
  (REQ-CLI-0018, REQ-CLI-0020).
- `--out` writes the files of a publication and sends nothing; `--offline`
  without `--out` is refused (REQ-CLI-0019, REQ-CLI-0023).

## Changed

- `actus publish --package` has no default output directory any more: the
  form without `--out` publishes through the service (REQ-PKG-0051). A
  registry without a `service`, such as a `file://` registry, is published to
  with `--out`.

## Not in this release

- The website documentation of `actus login` and the direct form of
  `actus publish`.
