# ADR-0155: What a Command Makes for Itself Goes with the Command

- Status: Accepted
- Date: 2026-12-24
- Scope: the intermediate files of `actus build`, `run`, `test`, `publish` and
  `vendor`, of the package cache, of the sign-in and of the editor's "Run"; the
  processes that these commands wait for; the names of an output and of its
  sidecars
- Related: ADR-0009, ADR-0113, ADR-0121, ADR-0135, ADR-0139, ADR-0143

## Context

Thirteen places in the compiler made a path for a file of their own, each in its
own way, and removed it, or not, on the ways that its author thought of. The
faults followed from the missing owner:

- `actus build` wrote its object beside the output under the stem of the
  output. `app.zero` and `app.three` both used `app.root.o`, so two builds at
  once could link the object of the other one: the build ended with status 0
  and the executable was another program (GitHub issue #321). They also shared
  one `app.symbols` and one `app.actmeta`, and `prog.v1.act` and `prog.v2.act`
  one `prog.bin`.
- A build whose link failed had destroyed the program of the build before it.
- Every `actus run` left two files in the temporary directory (GitHub issue
  #322).
- A signal ended the command alone: its directories stayed, a file with the
  token of the registry among them, and a running test, a program that the
  editor had started or the program of `actus run` (GitHub issue #349) went on.

## Decision

A command is an owner like any other. What it makes for its own work belongs to
it alone, and what an owner still holds when it ends is released with it,
whichever way it ends. What it hands over, the artifact, is handed over whole.

- [REQ-CLI-0035] A file that a command makes for itself lies in a directory that
  the command has made for itself, which no other process uses and which the
  command removes when it ends, also when SIGINT, SIGTERM or SIGHUP ends it. A
  process that the command waits for (the linker, a test, `curl`, `git`, the
  compiler that a gate starts, a program that the editor runs) ends with the
  command. After a signal the command itself ends by that signal.
- [REQ-CLI-0036] `actus build` puts the artifact and its sidecars in place when
  all of them are complete. A build that fails or is stopped leaves the earlier
  result as it was, and two builds with different outputs do not affect each
  other. A file that a command replaces (a source that `actus fix` changes, a
  vendored archive, `credentials.toml`) is replaced as a whole in the same way.
- [REQ-CLI-0037] A sidecar has the whole file name of its artifact and its own
  extension: `app.zero` has `app.zero.symbols` and `app.zero.actmeta`. Without
  `-o`, the output of `prog.v1.act` is `prog.v1.bin`, or `prog.v1.obj` for an
  object: only the extension of the source is replaced.
- [REQ-CLI-0038] `actus run` stands in for the program that it runs. SIGTERM and
  SIGHUP that reach the command go to the program; an interrupt has reached the
  program too, because the terminal gives it to both. The program decides what it
  does, and the command waits for its end, then removes its directory and ends as
  the program ended: with its status, or by the signal that ended it. The moment
  at which a signal arrives decides whose it is, however late the command answers
  it: one that arrived while the program ran does not end the command after the
  program, and an interrupt that arrived before the program ran goes to it.
- [REQ-CLI-0039] An output that is a symbolic link names the file at the end of
  the links. The link stays, and `actus build` replaces that file as a whole, or
  makes it where there is none. The sidecars lie beside the path that the user
  wrote. Links that lead to one another are an error.

One module, `src/scratch`, makes such a directory and removes it, replaces a
file, starts a process that the command waits for and hears the signals. No other
module of the compiler asks for the temporary directory of the system; the
architecture conformance test checks this.

### The directory

The name is made of a word, the number of the process and a counter. An entry
that has the name already, a file, a directory or a link, belongs to somebody
else, and the next name is taken. What a killed process left can therefore not
change a later run. The directory is readable by the user alone. A command that
puts a file in place makes the directory beside it, so the last step is a rename
on one file system. For an output that is a symbolic link, that is beside the
file that the link names, and the sidecars have a directory beside the link.

### The end

The directories and the processes of a command are in one list. Whoever ends the
command takes the list first, so nothing new is added to it, asks the processes
to end, kills the ones that are still there after two seconds, and removes the
directories. The process ends by the signal that arrived, so the caller sees the
status that it would have seen without the list. A signal that is ignored when
the command starts (`nohup`) stays ignored. `actus watch` answers an interrupt
itself and ends with status 130 as before. A program that uses the compiler as a
library keeps its own signals.

SIGKILL and a power cut cannot be answered. The directories of that one process
stay, and no later run uses them.

A program that `actus run` has started is not in this list, because it is the
program of the user and not a tool of the command. Whoever runs a command asks
for that program and sees one process, so the command does not act in the place
of the program: it hands on what it is asked and says at the end what the program
said. A program that answers SIGTERM itself has the time that it needs, and one
that ignores it runs on, with the command. An interrupt that is sent to the
command alone changes nothing: the command waits. A signal that arrives while the
program is still built ends the command as it ends a build. The line that says
how the program ended is `process exited with status N` or
`process ended by signal N`.

On Windows the system gives an interrupt and the end of a console to both
processes. The command goes on after an interrupt as long as the program runs,
and when the console ends, it waits for the end of the program first.

### A result as a whole

The old metadata goes first and the new metadata comes last, because it says
which configuration the artifact beside it was built for. A signal that arrives
between the renames ends the command after the last one. An artifact below
`capsula/` that was built for another configuration is still removed before the
build starts (ADR-0009).

### A secret

A secret is in no file: the request to a registry service, with its token, goes
to `curl` on its standard input (REQ-PKG-0080).

## Consequences

- The sidecars and the default output of a file name with more than one point
  have new names. Nothing in the repository reads the old ones.
- `capsula/` no longer keeps the object of an executable (`*.root.obj`), which
  nothing read.
- The editor's "Run" builds into a directory of the server and starts the
  program itself, so a canceled run ends the program.
- The compiler depends on `libc` and `windows-sys` directly, which it had
  through `ctrlc`, and no longer on `ctrlc`, which does not tell which signal
  arrived.

## Alternatives rejected

- *Removing old files at the start of a command.* A name can belong to a command
  that is running, and the sweep would hide a missing owner.
- *A lock around the output.* Two builds with different outputs have nothing to
  share, so there is nothing to lock.
