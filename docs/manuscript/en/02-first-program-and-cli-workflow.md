# Chapter 02: First Program and CLI Workflow

Chapter 01 established the central Actus model: a `verb` describes an action,
and `erg`, `abs`, `dat`, and `ins` describe how values participate in it. This chapter
turns that model into a working project.

You will install the compiler, create an Actus project, inspect the files that
the project contains, compile a native executable, run it, and read a compiler
diagnostic when the source is invalid. The examples use the current
command-line interface exactly as it exists today. One program, `actus`, is the
compiler, the project tool and the package manager.

## 1. Toolchain and Installation

Install a release with the command of
[Installing a release](../../guide/workflow/project-setup.md#installing-a-release)
for your system, then check that it answers:

```sh
actus --version
```

The first line of the answer is the version of the compiler, and the last one
names the back ends: `llvm`, which is the default, and `cranelift`. A hosted
executable also needs a system C linker, commonly `cc` or `clang`, on Linux and
macOS. On Windows the linker comes with `actus`, and the libraries come with the
"Build Tools for Visual Studio".

To work on the compiler itself, build it from source. This needs a current Rust
toolchain with Cargo:

```text
$ rustc --version
rustc 1.XX.X (...)
$ cargo --version
cargo 1.XX.X (...)
```

The exact version numbers depend on the machine. `rustc` compiles the
compiler; `cargo` resolves its dependencies, builds its binaries, and runs
its tests.

From the Actus repository, build the compiler in release mode:

```sh
cargo build --release --bin actus
```

Cargo places the executable at:

```text
target/release/actus
```

You can run it through Cargo while developing the compiler:

```sh
cargo run --bin actus -- --help
```

Or place `target/release` on your `PATH` and call the program by its name:

```sh
actus --help
```

The command after `--` belongs to the Actus binary rather than to Cargo.
For example, in `cargo run --bin actus -- build ...`, Cargo starts the
compiler and passes `build` and its arguments to it.

## 2. Actus Project Anatomy

A project is a directory with a manifest, `Actus.toml`, that describes the
package and how it is built, and a source root that holds the Actus modules.

Create a project in a new directory:

```text
$ actus new hello --no-git
created `hello`
$ cd hello
```

`new` takes the destination name. By default, project creation initializes
Git unless the project is already inside a Git repository. `--no-git`
explicitly disables that step. The equivalent configuration form is
`--vcs none`.

For an existing directory, use:

```sh
actus init --no-git
```

A package that other packages import has nothing to run. Create it as a
library with `actus new <name> --lib` or `actus init --lib`: the manifest says
`kind = "library"`, the root of the package is `src/lib.act` (a file of
documented `open <module>;` lines) in place of `src/main.act`, and there is no
`verb main`. `actus check`, `actus check --strict` and `actus test` work in it,
and `actus run` and `actus build` are refused (`E1807`).

The generated project has this shape:

```text
hello/
├── Actus.lock
├── Actus.toml
├── .gitignore
└── src/
    └── main.act
```

The generated `Actus.toml` is:

```toml
[package]
name = "hello"
version = "0.1.0"
edition = "alpha"
entry = "main"

[build]
target = "host"
profile = "debug"
runtime = "std"
```

The `[package]` table identifies the package. `name` is the package
namespace, `version` is its package version, and `edition` selects the
language edition. `entry = "main"` tells the hosted build which Actus
`verb` is the executable entry point. The `[build]` table selects the host
target, the default debug profile and the `std` runtime profile, which makes
the hosted standard library, such as `std::io`, available. `actus new
--runtime core` creates a package without it.

The manifest is not source code. It does not define ownership or type rules.
It gives the build system the information needed to select a source root,
target, profile, linker contract, and package graph. Dependency and lockfile
behavior is covered in Chapter 09.

The generated `.gitignore` contains:

```text
/capsula/
*.o
*.bin
*.actus
```

`capsula/` is reserved for generated build metadata and artifacts. Object
files and binary outputs are local products of compilation, not source files.
`Actus.lock` is not ignored: it is the configuration baseline of the project
and is committed with the manifest.

The `src/main.act` file is the initial source module. The text between the
triple quotes documents the verb:

```actus compiles
"""Entry point of the new program: print a greeting to standard output."""
verb main() {
    println(string: "Hello, world!");
}
```

The default source root is `src/`. When the compiler receives an input file,
it searches upward for `Actus.toml`, reads `package.source_root` when one is
configured, and otherwise uses `src/`. Directory modules and their facade
rules are described in Chapter 08.

## 3. The First Action

The smallest program contains one action. Write it in `src/main.act` in place
of the greeting:

```actus compiles
verb main() -> Int {
    return 0;
}
```

Read it from left to right.

`verb` is a declaration keyword. It says that the following name introduces
an executable Actus action. Actus uses `verb` to make the operation itself
the center of the declaration.

`main` is the identifier of the action. In a hosted executable, the
manifest's `entry = "main"` selects this verb. The empty parentheses `()`
are the parameter list and mean that the action receives no arguments.

The arrow `->` introduces the return type. `Int` is the explicit integer
return type. The return type is part of the compiler-checked contract; it is
not inferred from the `return` statement for this entry boundary.

The opening brace `{` starts the action body and the closing brace `}`
ends it. Inside the body, `return` terminates the action and supplies its
result. The literal `0` is an integer value, and `;` terminates the
statement. For a hosted executable, the configured entry contract maps the
returned integer to operating-system process status `0`.

```text
Actus main() returns 0
          │
          ▼
native entry boundary
          │
          ▼
operating system records exit status 0
```

The operating system does not receive an Actus object or a pointer to the
source variable. It receives the target ABI's integer return value after the
native entry code has completed.

### Role-qualified calls in a project

The same source file can make a temporary mutation explicit at the call site:

```actus compiles
verb append_marker(ins buffer: Buffer) -> Int {
    append(handle: ins buffer, byte: 41u8);
    return 0;
}

verb main() -> Int {
    erg buffer = Buffer[4];
    append_marker(buffer: ins buffer);
    append(handle: ins buffer, byte: 1u8);
    return 0;
}
```

`Buffer[4]` creates a buffer of four zero bytes and makes the binding its owner. The `ins` marker after the
argument label is required because the callee requests an exclusive call-scope
loan. During `append_marker`, the caller cannot read, move, drop, show or lend
`buffer`. The call returns the loan and restores the same
owner, so the following `append` is checked against the restored mutable state.
The call adds no wrapper and no annotation to the program.

## 4. Compilation and Execution

There are two useful workflows. `build` leaves a selected artifact on disk;
`run` builds a temporary executable, runs it, returns its status, and removes
the temporary artifact. When invoked from a project directory, both commands
discover `Actus.toml` and use its configured entry source. An explicit `.act`
path remains available when a different source is the intended input.

Build an executable explicitly:

```text
$ actus build src/main.act --emit exe
built `capsula/debug/<target-triple>/main.bin`
$ ./capsula/debug/<target-triple>/main.bin
$ echo $?
0
```

The input to `build` is `src/main.act`. `--emit exe` requests a linked
executable rather than the default object emission. Without `-o`, Actus writes
the artifact beneath `capsula/<profile>/<target-triple>/`; the exact triple is
platform-dependent. Beside it lie two files with its whole name, `main.bin.symbols`
with the symbols it defines and `main.bin.actmeta` with the target and the
configuration it was built for. The files are put in place when all of them are
complete, so a build that fails or is stopped leaves the earlier program. The compiler prints the successful build message to
standard output. The program of section 3 itself prints nothing, so the terminal is empty
between the launch and `echo $?`. The shell expands `$?` to the previous
process's exit status.

`run` compiles and runs a program without retaining the executable. With the
greeting that `actus new` writes, it prints:

```text
$ actus run
Hello, world!
process exited with status 0
$ echo $?
0
```

`run` does not expose the temporary executable path. Program output is kept on
stdout, while the process status and compiler diagnostics are sent to stderr.
The status returned by `actus run` is the Actus program's status, so shell
scripts can use it directly. The command stands in for the program: a request to
end (SIGTERM, SIGHUP) that reaches `actus` goes to the program, `Ctrl-C` ends the
program, and `actus` ends after it, by the same signal when a signal ended it.

Build profiles are selected at the command line:

```sh
actus build --release --emit exe
actus build --profile size --emit exe
actus run --profile debug
```

The `debug` profile does not optimize. The `release` profile optimizes for
speed and the `size` profile for code size; a `[profile.<name>]` table may set
`opt_level` to `none`, `speed` or `size`. Every profile keeps the same
observable behavior, including every runtime trap. Profile selection changes
backend settings; it does not weaken semantic validation or ownership checks.

Before generating native code, use `check` for a fast frontend-only
validation:

```text
$ actus check
checked `src/main.act` successfully
```

`check` reads the source, resolves modules, parses it, and runs semantic
analysis without emitting an object file or executable.

Release and standard-library validation must use strict mode. The strict
commands fail closed on unresolved source, ownership, architecture,
documentation, target, lockfile, or test-runner violations:

```text
$ actus check --strict
$ actus build --strict
$ actus test --strict
```

Strict mode is release evidence; the default non-strict workflow remains
available for interactive development and exploration only.

Strict mode also holds every file and every verb to a size. A file should have
at most 500 code lines and a verb at most 50; a verb with 60 or more must be
split. The report names the place and the limit:

```text
$ actus check --strict
.../src/main.act: error[E1854] at 2:1: function `long` has 67 code lines; split is required at 60
```

Blank lines, comments and documentation do not count.

For a package that selects another source root in `Actus.toml`, the same
commands follow the manifest:

```toml
[package]
source_root = "app"
```

From the package root, `actus check`, `actus build`, and `actus run` then take
`app/main.act` as the source entry. A hosted program always starts in the verb
`main`; only a freestanding target accepts another name for `entry`. A
profile affects native code generation only; checking, formatting, and test
discovery remain semantic operations.

Use `actus watch` when the command should remain active and re-check after a
source or manifest change. It is intentionally separate from one-shot `run`:

```text
$ actus watch
watching `src/main.act`
checked `src/main.act` successfully
```

`actus watch --once` is a deterministic CI-friendly form. `--build` performs
an executable build after each detected change, and Ctrl-C ends the watcher
with status 130.

## 5. What Actus and the Compiler Actually Do

When `actus build` starts, it first identifies the input file and discovers
the project configuration. The configuration search walks from the input
directory toward its ancestors until it finds `Actus.toml`. The manifest
selects the package source root, target specification, entry contract, and
profile.

The compiler then reads the source as bytes. The lexer converts characters
into tokens and reports invalid characters or unterminated literals. The
parser converts tokens into an AST containing declarations, statements,
expressions, types, roles, and source spans. If the project imports modules,
the Directory Module Resolver finds the canonical facade and its direct
siblings, orders them deterministically, and applies the facade's public
export boundary.

Semantic analysis receives the resulting program. It registers types and
verbs, resolves names and imports, checks parameter and return types, and
validates `erg`, `abs`, `dat`, and `ins` transitions. It rejects
use after a move, invalid views, two loans of one owner in one call, unknown types,
incompatible returns, and invalid entry contracts before the backend is
invoked. For an `ins` call, the caller's owner becomes `Suspended` only for
the call and returns to `Active + Mutable` when the call completes.

An access-qualified return is checked as part of the same contract. A verb
declared with `-> abs Type` returns a non-owning view, not a new owner. The
semantic analyzer requires one unambiguous `abs` origin and records the view in
the caller's scope so the source remains frozen until the view ends.

The validated AST and semantic model are passed to a back end: LLVM, which is
the default, or Cranelift (`--backend cranelift`). The program is lowered into
target-aware SSA-style IR, including function calls, integer operations,
layouts, ownership cleanup actions, and the selected entry symbol. The
back end emits an object file. The linker combines that object with
startup code and required libraries.

The final file format is target-dependent:

```text
Actus source
    │
    ▼
Actus.toml + source discovery
    │
    ▼
lexer → parser → AST
    │
    ▼
semantic analysis and cleanup planning
    │
    ▼
native lowering (LLVM or Cranelift)
    │
    ▼
native object file
    │
    ▼
linker
    │
    ├── ELF    (typical Linux target)
    ├── Mach-O (typical macOS target)
    └── PE     (typical Windows target)
```

The target specification supplies architecture, pointer width, endianness,
object format, ABI, linker flavor, and entry contract. The backend does not
blindly use the host machine's settings when a project target says otherwise.
The build graph records a target specification hash so an artifact built for
one target contract is not silently reused for another.

## 6. Diagnostics and Compiler Guardrails

A compiler error is a statement about a failed proof. Consider a return type
mismatch:

```actus fails=E1026
verb main() -> Int {
    return true;
}
```

The declaration promises an `Int`, but `true` is a `Bool`. A typical
diagnostic has this shape:

```text
error[E1026] at 2:12: return type mismatch: expected `Int`, found `Bool`
```

The stable code is the first thing to record when searching documentation or
reporting a compiler issue. The location is one-based line and column
information. Here, line 2 contains the invalid return expression. The message
names both the expected and actual types, so the repair is local: either
return an integer or change the action's declared return type if that is the
intended contract.

A syntax error is reported before semantic analysis. For example, removing
the closing brace leaves the parser without the token required to finish the
body:

```text
error[E0004] at 3:1: expected `}`, found end of file
```

The compiler does not continue to code generation after a lexical, parse, or
semantic failure. This ordering prevents the backend from guessing what the
program meant. Diagnostics are rendered from structured error values, so the
same frontend facts can later be used by the LSP server and editor clients.

## 7. Summary

At the end of this chapter, the workflow is:

```text
create project → edit the configured entry → check → build → run or watch
```

`Actus.toml` describes the project and build contract, including source root,
entry, target, and profile settings. The configured entry source contains the
program. `actus check` validates without code generation. `actus build`
produces an object or linked executable. `actus run` executes a temporary
linked executable and returns its process status. `actus watch` repeats
checking or building after relevant source changes.

In Chapter 03, we will examine the Actus lexicon and syntax in detail:
keywords, identifiers, literals, declarations, parameters, types, punctuation,
and the rules that turn source text into the tokens consumed by the parser.
