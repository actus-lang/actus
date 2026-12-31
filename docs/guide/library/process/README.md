# `std::process`

`std::process` gives a program the arguments of its command line. A program
does not receive them as parameters of `main`: it asks for them and reads them
one after another into a buffer that it owns.

```actus compiles
import { open std::io, open std::process };

"""Prints every argument of the command line, one on a line."""
meta effect("filesystem", "blocking")
verb print_arguments() -> Result[Int, ProcessError] {
    erg given = arguments()?;
    erg text = Buffer[4096];
    loop {
        erg next = next_arg(arguments: ins given, buffer: ins text)?;
        case next {
            Option.Some(_) => {
                println(buffer: abs text);
            },
            Option.None => {
                break;
            },
        };
    }
    return Ok(count(arguments: abs given));
}

"""Entry point: the number of arguments, or -1 when they cannot be read."""
meta effect("filesystem", "blocking")
verb main() -> Int {
    erg printed = print_arguments();
    return case dat printed {
        Result.Ok(total) => total,
        Result.Err(_) => -1,
    };
}
```

Built as `app` and started as `./app one "two words"`, this program prints

```text
./app
one
two words
```

and ends with the status 3. `actus run -- one two` passes arguments to a
program that `actus run` builds.

## Who takes part

| Participant | Role | What happens to it |
| --- | --- | --- |
| the cursor `Arguments` | `ins` in `next_arg`, `abs` in `count` | It is lent, moves on by one argument and comes back. |
| the buffer | `ins` in `next_arg` | The argument replaces its contents, from offset zero, and its length becomes the length of the argument. |

The caller owns both before and after each call. The library keeps no view of
the buffer and never makes it larger.

## Public API

```actus fragment
open verb arguments() -> Result[Arguments, ProcessError];
open verb count(abs arguments: Arguments) -> Int;
open verb next_arg(
    ins arguments: Arguments,
    ins buffer: Buffer
) -> Result[Option[Int], ProcessError];
```

- `arguments` makes a cursor that stands before the first argument.
- `count` is the number of all arguments. The first one is the path with which
  the program was started, so a program without arguments has a count of 1.
- `next_arg` gives `Option.Some(length)` for an argument, also for an empty
  one, and `Option.None` when no argument is left. After an `Err` the cursor
  and the buffer are as they were before the call.

## Limits

| Constant | Value | Meaning |
| --- | --- | --- |
| `PROCESS_MAX_ARGUMENTS` | 64 | The most arguments a program may be given, the path included. |
| `PROCESS_MAX_ARGUMENT_BYTES` | 4096 | The most bytes that one argument may have. |

A buffer made with `Buffer[4096]` holds every argument.

## Errors

| `ProcessError` | Cause |
| --- | --- |
| `Unavailable` | The arguments of the process cannot be read. |
| `InvalidEncoding` | An argument is not UTF-8. |
| `TooManyArguments` | There are more than `PROCESS_MAX_ARGUMENTS` arguments. |
| `InvalidIndex` | The cursor is not valid. |
| `BufferTooSmall` | The argument does not fit in the buffer. |
| `ArgumentTooLarge` | An argument has more than `PROCESS_MAX_ARGUMENT_BYTES` bytes. |

`arguments` checks all arguments at once, so a program that gets a cursor does
not find a bad argument later.

## Availability

The module needs an operating system that starts the program with arguments. A
freestanding target has no such arguments. The names `arguments` and `count`
are common words; `import std::process;` and `process::arguments()` keep them
apart from the names of the program.

## Source and decision

- [Implementation](../../../../library/std/src/process/)
- [ADR-0085](../../../decisions/ADR-0085-std-process-arguments.md)
