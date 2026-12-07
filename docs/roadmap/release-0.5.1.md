# Release 0.5.1

A fix release for the package registry. The plans of
[release 0.5.0](release-0.5.0.md) are unchanged.

## Fixed

- An archive is fetched through the transport of the scheme of its own URL
  (REQ-PKG-0079, bug #198). With a `file://` registry whose `dl` is
  `https://`, as the registry's own check uses, `actus publish --package` of
  a second version no longer fails at the gate `interface` with "not a file
  URL".

## Documentation

- ADR-0143 decides direct publishing: `actus publish` through the registry
  service, `actus login`, and trusted publishing from GitHub Actions.
- The catalog entry of `E1021` names the unlabelled `print(x)` and `eprint(x)`.
