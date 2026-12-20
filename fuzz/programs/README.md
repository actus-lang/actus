# Program generators

Each script builds random Actus programs together with a model in Python that
predicts what the program prints. It checks every program with `actus check`,
builds the ones it accepts on both back ends, runs them under valgrind and
compares the output with the model. A program that fails is kept with a log.

| Script | What it tests |
| --- | --- |
| `ownership.py` | moves, loans, releases, drop contracts, `?`, boxes and large values: every owner is released exactly once |
| `order.py` | evaluation order: every part of a statement runs once, in the order it is written |
| `views.py` | values that hold views: no view outlives or sees a change of what it observes |
| `arenas.py` | arenas: placed values, copies out of arenas, and arenas that end, move or are reset |

The parser and lexer fuzz targets of `cargo fuzz` are in `../fuzz_targets`.

## Running

The scripts need Python 3, valgrind and a built `actus`.

```bash
python3 fuzz/programs/ownership.py --seeds 0..200
python3 fuzz/programs/order.py --seeds 0..200
python3 fuzz/programs/views.py --seeds 0..200
python3 fuzz/programs/arenas.py --seeds 0..200
```

- `--show SEED` prints the program of a seed and what the model expects.
- `--one SEED` runs one seed and prints its verdict.
- `--no-valgrind` skips valgrind, which is faster and misses memory faults.
- `--out DIR` is where failures are kept, as `DIR/<kind>/<seed>.act` and a
  `.log` beside it.

`ACTUS` selects the compiler (default: `actus` on `PATH`) and `WORK` the
working directory (default: a folder in the temporary directory). A seed
always gives the same program, so a failure is reproduced with `--one SEED`.

## Verdicts

- `ok`: the program ran and printed what the model expects (`views.py`: the
  same on both back ends, valgrind clean).
- `reject E1079 (expected)`: `arenas.py` made a program that must be E1079,
  and it is.
- `reject …`: `actus check` rejected the program with that code. A rejection is
  a finding only when the program is sound; read the kept program.
- Any other verdict is a fault: the build failed, the back ends disagree, the
  output differs from the model, an owner was released twice or never, or
  valgrind reported an error.

A run of seeds exits with status 1 when any verdict is a fault and with 0
otherwise. The `Program generators` job of CI runs 50 seeds of each script
under valgrind on every pull request that changes code. The seeds are taken
from the commit, so every run tests new programs. The kept failures are
uploaded as the `generator-failures` artifact.
