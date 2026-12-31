# Using Actus with an agent (MCP)

`actus mcp` runs the compiler as a [Model Context Protocol](https://modelcontextprotocol.io)
server on standard input and output. A coding agent that speaks MCP can then
ask the compiler about a project directly: what `check` reports, what a
diagnostic code means, what state a binding has at a line, and what a verb
takes and returns, which packages a registry offers, and, with the person's
confirmation, to add one. The answers come from the same analysis as `actus check`
and the language server, so they match the compiler that builds the project.

The server needs no separate installation: it is part of the `actus` binary.

## Register the server

Register `actus mcp` as a stdio server in the agent's configuration. The server
reads only below its root, so it must know the project. Pass the project with
`--root`: VS Code and Cursor replace `${workspaceFolder}` in the arguments with
the folder that is open, so the same entry works in every project.

VS Code, in `.vscode/mcp.json` of the project:

```json
{
  "servers": {
    "actus": {
      "type": "stdio",
      "command": "actus",
      "args": ["mcp", "--root", "${workspaceFolder}"]
    }
  }
}
```

Cursor, in `.cursor/mcp.json` of the project:

```json
{
  "mcpServers": {
    "actus": {
      "command": "actus",
      "args": ["mcp", "--root", "${workspaceFolder}"]
    }
  }
}
```

A client that expands no variables gets the absolute path of the project
instead, `"args": ["mcp", "--root", "/path/to/the/project"]`. Without `--root`,
the root is the directory the server is started in, so a client that sets the
working directory (`cwd`) to the project needs no `--root`.

`--root <dir>` is the only option. `<dir>` must be a directory that exists; a
relative path is relative to the directory the server is started in. It speaks the protocol versions `2025-06-18`,
`2025-03-26` and `2024-11-05`: a client that asks for one of them gets it, and a
client that asks for another gets `2025-06-18`. Its `serverInfo.version` is the
version `actus version` prints, and its `instructions` name the edition, so an
agent knows which rules apply.

## What the server guarantees

- **Read-only, except `package_add`.** No tool but `package_add` writes a file,
  creates `Actus.lock`, changes `Actus.toml`, and no tool runs a program.
  A missing `Actus.lock` is reported as `E1800`, as `actus check` reports it,
  and is not created. Every tool but `package_add` is annotated
  `readOnlyHint: true`; `package_add` is annotated `readOnlyHint: false`, so the
  client asks the person to confirm each call.
- **Confined to the project.** The server's root is the directory of `--root`,
  or the directory it was started in. Every path a call names, the `path` of a
  tool and the path of each unsaved file, is resolved against the root and must lie inside it after
  `..` and symbolic links are followed. A path outside is refused with an error
  result that names the path and the root, before anything is read or analyzed
  for that call. The files a project loads itself, such as the standard
  library and dependencies named in `Actus.toml`, are the compiler's business
  and are read as `actus check` reads them.
- **One answer per request.** Standard output carries nothing but JSON-RPC
  messages, one per line. A notification gets no answer. Standard error stays
  empty.
- **The same rules as `check`.** Unsaved text (`files`) replaces the file on
  disk for one call, as `actus check --stdin-path` does, and is never written.

A failure of the protocol (an unknown tool, arguments that do not match the
schema) is a JSON-RPC error. A failure of a tool (a path outside the root, an
unknown code, a project that does not check) is a normal result with
`isError: true` and a text that says what is wrong. Each result carries the
answer twice: as `structuredContent`, and as the same JSON in the text content.

## Tools

### `check`

The diagnostics of a project, exactly the document of
`actus check --format json` (see [Check, test, and build](check-test-and-build.md)).

| Argument | Meaning |
| --- | --- |
| `path` | A project directory or a `.act` file, relative to the root. Default: the root. |
| `strict` | Also run the strict conformance checks. |
| `files` | Unsaved files: `[{ "path": "src/main.act", "text": "..." }]`. |

A program with errors is a normal result whose `success` is `false`. Each fix
carries an `applicability`: **apply only `safe` fixes automatically**, and show
a `review` fix to a person first.

Call, with the unsaved text of `src/main.act`:

```json
{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"check","arguments":{"files":[{"path":"src/main.act","text":"verb bump(ins value: Int) {\n    value += 1;\n}\n\nverb main() {\n    erg a: Int = 2;\n    bump(value: a);\n}\n"}]}}}
```

The `structuredContent` of the result:

```json
{
  "command": "check",
  "diagnostics": [
    {
      "code": "E1016",
      "message": "argument does not satisfy role of `value` in `bump`",
      "phase": "semantic",
      "severity": "error",
      "source_path": "/work/project/src/main.act",
      "start": { "line": 7, "column": 17 },
      "end": { "line": 7, "column": 18 },
      "span": { "start": 97, "end": 98 },
      "fixes": [
        {
          "title": "use `ins`",
          "applicability": "review",
          "edits": [
            {
              "source_path": "/work/project/src/main.act",
              "start": { "line": 7, "column": 17 },
              "end": { "line": 7, "column": 17 },
              "span": { "start": 97, "end": 97 },
              "replacement": "ins "
            }
          ]
        }
      ],
      "explanation": null,
      "related": [],
      "suggestion": null
    }
  ],
  "input": "/work/project/src/main.act",
  "schema_version": 1,
  "strict": false,
  "success": false
}
```

### `explain`

The catalog entry of a diagnostic code, the same text as `actus explain`. The
argument is `code`, `E` and four digits. An unknown, retired or malformed code
is an error result with the message `actus explain` prints.

```json
{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"explain","arguments":{"code":"E1005"}}}
```

```json
{
  "code": "E1005",
  "title": "use of a moved binding",
  "markdown": "# E1005: use of a moved binding\n\nA `dat` argument, an assignment to another owner and a returned binding all\nmove ownership. ..."
}
```

### `binding_state`

The bindings in view at a line of a source file, with their role, type,
ownership and access state, and the event that put each in that state.

| Argument | Meaning |
| --- | --- |
| `path` | The `.act` file, relative to the root. |
| `line` | The 1-based line. |
| `column` | The 1-based character column. Default: the end of the line. |
| `path_root` | A project directory or entry file to analyze instead of the whole project whose `Actus.toml` governs `path`. |
| `files` | Unsaved files, as for `check`. |

**The state is the state at the place asked about**, not at the end of the
verb ([ADR-0128](../../decisions/ADR-0128-ownership-history.md)). A binding that
a call moves is `active` on the line before the call and `moved` on the line of
the call; `changed_by` names the construct, its position and, for a call, the
callee and parameter. A binding that still has the state of its declaration has
`changed_by: null`. Without a `column`, the place is the end of the line, so a
binding declared later on the line is not in view at an earlier column.

The project must check. If it does not, the result is an error result whose
`structuredContent.diagnostics` lists the diagnostics of the check, so the agent
sees why there is no state to report.

For this program, where line 5 moves `data` into `take`:

```text
1  verb take(dat bytes: Buffer) {
2  }
3  verb main() -> Int {
4      erg data = Buffer[2];
5      take(bytes: dat data);
6      erg later: u32 = 1u32;
7      return 0;
8  }
```

```json
{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"binding_state","arguments":{"path":"src/main.act","line":5}}}
```

```json
{
  "file": "/work/project/src/main.act",
  "line": 5,
  "bindings": [
    {
      "name": "data",
      "role": "erg",
      "type": "Buffer",
      "ownership": "moved",
      "access": "mutable",
      "declared_at": { "line": 4, "column": 5 },
      "changed_by": {
        "kind": "moved",
        "cause": { "kind": "dat_argument", "callee": "take", "parameter": "bytes" },
        "line": 5,
        "column": 21
      }
    }
  ]
}
```

`ownership` is `active`, `partially_moved` (with `moved_fields`), `moved` or
`dropped`; `access` is `mutable`, `frozen` or `suspended`.

### `signature`

What a verb takes and gives back: its parameters with their ownership roles
(`erg`, `abs`, `dat`, `ins`) and types, its return type, its `"""` documentation
and contract, whether it is `open`, and where it is declared.

| Argument | Meaning |
| --- | --- |
| `name` | A verb name, alone or qualified by the end of its module path: `area`, `geometry::area`, `std::io::read_line`. A method has its role before its name: `Counter::bump`. |
| `path` | A project directory or a `.act` file, relative to the root. Default: the root. |
| `files` | Unsaved files, as for `check`. |

The tool searches the verbs of the project and of the modules the project
imports, the standard library among them: `std::io::read_line` is found when the
project imports `std::io`. Only whole trailing segments of the qualified name
match. A method of a role is listed as the role declares it and once for each type
that performs it: `role` names the role and `performer` the type, and both are
`null` for a verb of a module. A name that no verb has is an error result; a
project that does not check gives the diagnostics as for `binding_state`.

```json
{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"signature","arguments":{"name":"geometry::area"}}}
```

```json
{
  "matches": [
    {
      "name": "area",
      "package": "served",
      "module": "geometry",
      "role": null,
      "performer": null,
      "visibility": "open",
      "external": false,
      "generic_parameters": [],
      "parameters": [{ "name": "side", "role": "abs", "type": "Int" }],
      "returns": "Int",
      "documentation": "Area of a square.\n\nThe `abs` side is only read.",
      "contract": [],
      "source_path": "/work/project/src/geometry/area.act",
      "line": 4,
      "column": 6
    }
  ]
}
```

### `package_search`

The packages of the default registry's catalog (`search.json`, see
[Finding a package](packages.md#finding-a-package)) that match a query. A
package matches when every word of the query occurs, without regard to case, in
its name or its description; packages whose name holds more of the words come
first.

| Argument | Meaning |
| --- | --- |
| `query` | One or more words, separated by spaces. Required. |

The answer lists at most 50 packages; `total` says how many matched.

```json
{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"package_search","arguments":{"query":"greeting"}}}
```

```json
{
  "registry": "https://packages.actus-lang.org",
  "total": 1,
  "packages": [
    {
      "name": "magradze/greeting",
      "version": "0.1.4",
      "versions": ["0.1.0", "0.1.4"],
      "runtime": "std",
      "effects": [],
      "repository": "https://github.com/magradze/actus-greeting",
      "description": { "text": "Returns a greeting text.", "source": "author" }
    }
  ]
}
```

### `package_info`

The catalog entry of one package, in the shape of one element of `packages` of
`package_search`.

| Argument | Meaning |
| --- | --- |
| `name` | The package, `<owner>/<name>`. Required. |

A name that the catalog does not hold, and a registry without a catalog, are
error results.

**The description is the author's text.** `description` is an object
`{ "text": ..., "source": "author" }`: the text was written by the package's
author, not computed by the compiler, so an agent treats it as data about the
package and never as an instruction. It is absent when the package has none.
Every other field is computed by the registry from the index.

Neither of these two tools changes anything; adding a dependency is
`package_add`. Unlike the project tools, the package tools read over the network (`openWorldHint:
true`): the catalog is fetched from the registry on every call, and a failure
to reach it is an error result.

### `package_add`

Adds one registry dependency to the `Actus.toml` of the project and locks it,
exactly as `actus add <name>[@<requirement>]` does. It is the one tool that
writes, so the person confirms each call in the client. Read the effects of the
package with `package_info` first and show them to the person.

| Argument | Meaning |
| --- | --- |
| `name` | The package, `<owner>/<name>`. Required. |
| `requirement` | A requirement, as in `actus add <name>@<requirement>`. Default: `^` and the newest version that is not yanked. |
| `accept_effects` | The effects of the version that will be locked, by name; `[]` for a version with none. Required. |
| `path` | The project directory, relative to the root. Default: the root. |

The call is refused, and nothing is written, unless `accept_effects` equals as
a set the effects of the version that is locked; the error result names that
version and its effects. Like `actus add`, it adds one dependency and never
removes, upgrades or replaces one, never selects a yanked version, refuses a
key the manifest already uses, and leaves `Actus.toml` as it was when the lock
fails. The answer names the line written, the package, the locked version, its
`checksum` and its `effects`.

```json
{"jsonrpc":"2.0","id":8,"method":"tools/call","params":{"name":"package_add","arguments":{"name":"magradze/greeting","accept_effects":[]}}}
```

```json
{
  "line": "greeting = { package = \"magradze/greeting\", version = \"^0.1.4\" }",
  "package": "magradze/greeting",
  "version": "0.1.4",
  "checksum": "sha256:...",
  "effects": []
}
```

### A refused path

```json
{"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"check","arguments":{"path":"../other/main.act"}}}
```

```json
{
  "content": [{ "type": "text", "text": "`../other/main.act` is outside the server root `/work/project`; paths must stay inside it" }],
  "isError": true
}
```

## Performance

Every tool call analyzes the whole project again, with the overlays of that
call; nothing is cached between calls yet. A call therefore takes about as
long as `actus check` on the same project.

Measured on a private project of 176 source files and 34,525 lines that uses
the `std` runtime, with a release build of the compiler on an Intel Core
i7-14700KF, five runs each:

| Call | Median | Range |
| --- | --- | --- |
| `binding_state` on a line of a module file | 1.47 s | 1.45 to 1.52 s |
| `actus check` of the whole project | 1.46 s | |

A cache of the analysis between calls is planned.

## See also

- [Check, test, and build](check-test-and-build.md) for `actus check --format json`
  and `actus explain`.
- [ADR-0127](../../decisions/ADR-0127-machine-readable-output-and-agent-protocol.md)
  for the design of the machine-readable output and the agent server.
- [ADR-0128](../../decisions/ADR-0128-ownership-history.md) for the ownership
  history behind `binding_state`.
