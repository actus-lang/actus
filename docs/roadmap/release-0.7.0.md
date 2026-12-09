# Release 0.7.0

Release 0.7.0 makes packages findable and manageable from the command line and
from agents (ADR-0144, ADR-0145), and fixes two scope bugs of calls through a
role. The plans of [release 0.5.0](release-0.5.0.md) are unchanged.

## Finding packages (ADR-0144)

- `[package] description` in `Actus.toml`: one line of 1 to 200 characters,
  optional (REQ-PKG-0082). `actus publish --package` writes it to the index
  line (REQ-PKG-0083).
- The registry writes `search.json`, its catalog, after every change of the
  index. `actus search <words>` lists the packages whose name or description
  holds every word, matches in the name first (REQ-CLI-0025).
  `actus info <owner>/<name>` prints the catalog entry of one package and the
  `actus add` line (REQ-CLI-0027).
- `actus mcp` gains `package_search` and `package_info` (REQ-CLI-0026), and
  `package_add`, the one tool that writes: it adds a dependency as
  `actus add` does, only after the person confirms it in the client and only
  when the call names the effects of the version it adds (REQ-CLI-0030).

## Signing in and yanking (ADR-0143, ADR-0145)

- `actus whoami` prints whom the stored sign-in belongs to and until when it
  is valid, without the network (REQ-CLI-0028).
- `actus yank <owner>/<name>@<version> [--undo] [--reason <text>]` yanks a
  version through the registry service, or takes the yank back
  (REQ-CLI-0029). Only a signed-in person who may act for the owner can yank;
  a workflow cannot. A yanked version is not selected by a new resolution, and
  a lockfile that names it still builds.

## Fixed

- The call graph of `meta bounded` and `meta stack_limit` holds, for each call
  `name(self: ...)`, an edge to the verb or the role method the call resolves
  to, and to no other declaration of that name (REQ-EFF-0004, bug #162).
  Programs that were refused because of an edge their call could not take are
  accepted.
- A free verb with a `self` parameter that a module reaches only through a
  plain import, or only through the import of another module, is no longer
  callable unqualified because a role declares a method of the same name
  (REQ-MOD-0004, REQ-MOD-0005, bug #177). Such a call is `E1119`; a call that
  resolves to the role method is unchanged.

## Tests

- The release order of the elements of an array, last element first, is
  checked on both back ends (REQ-CLEAN-0033).

## Not in this release

- `raw_slice` still cannot be built (bug #161). The result of `raw_slice` needs
  rules for its role and state, for the owner while it is alive, and for its
  bounds before it gets a native lowering; they are decided in their own
  record.
- A `meta bounded` or `meta realtime` verb whose call has the name of the verb
  itself is still treated as recursion even when the call resolves to a role
  method.
