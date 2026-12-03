# ADR-0137: String Literal Escapes

## Status

Accepted. Takes effect in release 0.3.0.

## Context

Until now a string literal had no escapes. The scanner kept every character
between the quotes as written and only skipped the character after a
backslash so that `\"` did not end the literal. `"a\nb"` was therefore the
four bytes `a`, backslash, `n`, `b`, and a program had no way to write a line
feed, a tab, a double quote or any other character that cannot stand for
itself inside a literal. Every place that wrote a backslash in a string meant
an escape (`benchmarks/region_close/src/main.act` wrote `"\n"` for a newline
and got a backslash and an `n`).

A string literal is a value written in the source. It is not a participant in
an action: it has no role (`erg`, `abs`, `ins` or `dat`), no owner, and no
state (active, moved, frozen or suspended). A binding that is initialized from
it, or an argument that passes it, takes the role; the literal does not. An
escape only changes how that value is spelled in the source. It adds no
participant, changes no role and moves no ownership, so this decision has no
role or state question to answer. Which characters the spelling can use is a
lexical question, and the lexer answers it.

For comparison only: Rust, C and Zig write the same `\n`, `\t`, `\\`, `\"` and
`\0`. Rust's `\u{...}` with one to six hexadecimal digits is the form taken
here for Unicode scalar values. The decision does not rest on that: it rests
on the string being a UTF-8 value that has to be able to name every one of its
characters.

## Decision

### Escapes

[REQ-LEX-0001] A string literal takes these escape sequences, and the lexer
replaces each one by the character it names:

| Escape | Character |
| --- | --- |
| `\n` | line feed, U+000A |
| `\t` | tab, U+0009 |
| `\r` | carriage return, U+000D |
| `\\` | backslash |
| `\"` | double quote |
| `\u{H...}` | the Unicode scalar value named by 1 to 6 hexadecimal digits |

A character that is not part of an escape stands for itself. A literal still
ends at the closing quote on the same line; a raw line feed or carriage return
inside a literal is still E0002.

[REQ-LEX-0002] In `\u{H...}` the digits are `0`-`9`, `a`-`f` and `A`-`F`, there
are between 1 and 6 of them, and the value is a Unicode scalar value: from
U+0001 to U+10FFFF without the surrogates U+D800 to U+DFFF (U+0000 is
REQ-LEX-0008). The character is stored as its UTF-8 bytes. Leading zeros count as digits, so `\u{0000041}` is
rejected for having 7.

### The error rule

[REQ-LEX-0003] Any other character after a backslash, a `\u` that is not
followed by `{`, an empty `\u{}`, a `\u{` that is not closed before the closing
quote or the end of the line, more than 6 digits, a character that is not a
hexadecimal digit, and a value that is not a Unicode scalar value are one error,
E0028. Its message names the escape as written and lists the valid escapes. Its
span covers the escape sequence only: from the backslash to the closing brace,
or, when there is none, to the last character that was part of the escape. The
lexer goes on after the escape, so later errors of the same literal and of the
file are still reported. A backslash that is the last character of the line or
of the file is not an escape; the literal is unterminated and the error is
E0002.

### No NUL in a string literal

[REQ-LEX-0008] A string literal cannot hold the NUL character, whether written
as `\0`, as `\u{0}` (with any number of leading zeros) or directly as the
U+0000 character between the quotes. Each is E0028, the same code as any
other invalid escape, with its own message: a string literal cannot hold the
NUL character, because a `String` is a NUL-terminated pointer and ends at its
first NUL byte. The span covers the escape, or the one NUL character when it
is written directly (bug #174). This is not a new code. The reason
is the model's, not a limit of one back end: a `String` value would otherwise
read as shorter than it is written, and the LLVM back end would refuse it at
emission while the Cranelift back end would cut it silently.

### Docstrings

[REQ-LEX-0004] A docstring (`"""..."""`) is raw text. No escape is processed in
it, and a backslash in it is a backslash. A docstring is documentation, not a
value of the program.

### One place, one meaning

[REQ-LEX-0005] Escapes are decoded once, in the lexer. The string token carries
the decoded value. The parser, the analyzer, both code generators and every
`meta` argument that is written as a string (`must_use`, `target`, `effect`,
`capability`, `limitless`, `fault`, and the ABI of `extern`) see that value, and
no later phase decodes or encodes it again. A diagnostic that shows a string
from a `meta` argument shows the decoded text.

### The source spelling belongs to the source

[REQ-LEX-0006] The span of a string token covers the literal as it is written,
quotes and escapes included. Every position that is derived from a token (a
diagnostic span, an LSP range, an edit of `actus fix`) measures the source, never
the decoded value, so an escape in a literal does not shift any later token.

[REQ-LEX-0007] The formatter writes a string literal back exactly as it is
written in the source, escapes included. It reads the spelling through the span
of the literal and uses it only when scanning it gives back the same value; for a
literal whose spelling is not known (a program formatted without its source) it
writes the canonical spelling of the value: `\\`, `\"`, `\n`, `\t` and `\r`
for those characters, every other character as is. A `meta` argument written as a
string (`must_use`, `target`) is written back as written too: the syntax tree
keeps only its decoded value, so the formatter takes the spelling from the
source tokens of the attribute and matches it by attribute name and decoded
value, in source order.

## Consequences

- A program can write any character in a string. `"say \"why\""` is the text
  `say "why"`, and `"\u{1F600}"` is the four UTF-8 bytes of U+1F600.
- A string literal that had a backslash before a character that is not an
  escape was accepted and is now rejected with E0028. The repository has one
  such site, and it meant a newline (see Migration).
- `\0` is not an escape: a NUL cannot be written in a string literal. A byte
  sequence with NUL is a `Buffer`, not a `String`.
- The token no longer shows the source spelling. A tool that needs it reads the
  source through the span.

## Migration

The repository has one string literal whose backslash meant an escape:
`benchmarks/region_close/src/main.act` writes `"\n"` for a separator and now
gets a line feed. No other `.act` file, documentation example or test program
of the repository has a backslash in a string literal that is not in a
docstring.

## Alternatives Considered

### Process escapes in a later phase

Rejected. The parser or the code generator would decode a value that the lexer
had already delimited, and two phases would own one rule. A decoding that fails
would report its error far from the token that has the span.

### Keep the spelling in the token and decode in each consumer

Rejected. Every consumer would repeat the decoding, and one of them would
eventually disagree with the others. The token carries the value, and the
source and the span carry the spelling.

### Process escapes in docstrings

Rejected. A docstring is Markdown documentation that quotes code and paths,
such as `C:\\foo` in the standard library; making it an escape context would
change the text of every existing docstring that has a backslash.
