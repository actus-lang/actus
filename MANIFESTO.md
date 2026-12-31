# The Actus Language Manifesto

**Actus is a low-level systems language built around explicit semantic roles, deterministic ownership, and a small safety core.**

Actus is a low-level language that makes the role of every participant, the end
of every view, and cleanup explicit. It needs no garbage collector and no
annotations that say how long a value lives.

## 1. The Core Idea

Actus expresses how a value participates in an operation through four roles:

- `erg` — the owner that acts: it may read and change the value, show it, lend
  it, hand it over, or drop it;
- `abs` — what is only observed: it stays unchanged, and any number of
  participants may observe it at one time;
- `dat` — what is handed over: the caller's binding becomes `Moved`, and the
  called verb becomes the new owner;
- `ins` — the instrument: it is lent for one call. The caller stays the owner,
  its access is `Suspended` during the call, and it may change the value again
  when the call returns.

A number or a `Bool` is a value, not a participant. It has no owner and can be
read again after any call.

These roles are enforced by the compiler. They are not documentation conventions.

## 2. Alpha Ownership Model

A view, written `abs`, observes an owner and never outlives it.

- A view passed to a call ends with the call. The called verb may pass it on
  to another call.
- A verb may return `abs` when the result has exactly one known origin. The
  caller's binding then observes that origin.
- A struct field, an `Option` and a `Result` may hold a view. The value that
  holds it observes the same owner and cannot outlive it.
- The program never writes how long a view lives. A view ends with the scope of
  the binding that holds it.

An owner that is observed by one or more views is `Frozen`. While it is frozen, it cannot be changed, moved, or dropped. When the scope of the last view ends, the owner is `Active` again.

The compiler records every view with its owner, its scope, and its place in the source. `Frozen` is derived from these records. The program never sets it.

## 3. Ownership and Cleanup

Function results use value semantics by default:

```actus compiles
verb create_buffer() -> Buffer {
    erg buffer = Buffer[512];
    return buffer;
}
```

Returning a value transfers ownership to the caller. An access-qualified
`abs` return is a non-owning single-origin view and does not receive owned
cleanup.

`drop(value)` is a compiler intrinsic. It immediately destroys an owned resource and marks its binding as `Dropped`. Automatic cleanup never drops a resource twice. A view cannot be dropped, because it owns nothing; it ends with its scope.

Every explicit block creates a scope. On scope exit, remaining owned resources are destroyed in reverse declaration order. `return`, `break`, and `continue` unwind the required scopes before transferring control.

## 4. Syntax and Operations

Actus uses explicit C-style braces and semicolons:

```actus compiles
verb inspect(abs view: Buffer) -> Int {
    return buffer_length(buffer: abs view);
}

verb process() {
    erg buffer = Buffer[1024];
    {
        abs view = ref buffer;
        inspect(view: abs view);
    }
    append(handle: ins buffer, byte: 42u8);
}
```

Verbs coordinate actants instead of attaching behavior exclusively to one object. Parameters are declared with semantic roles, and the call writes the role of every participant again. Arguments may be positional or named. When two arguments have the same type, the call must name them.

Primitive operators are explicit and statically checked. Equality and
relational expressions return `Bool`; logical expressions short-circuit;
bitwise and shift expressions require integer families; and `expr as Type` is
the checked spelling for primitive integer conversion. Bounded `Array[T, N]`
and `Buffer` indexing performs deterministic bounds checks. See the
[operator reference](docs/language/operators.md) for the complete contract.

## 5. Concurrency

Actus Alpha has no tasks. A program runs one sequence of actions. The accepted
design ([ADR-0005](docs/decisions/ADR-0005-structured-concurrency.md)) treats a
task as an owned resource: starting one hands its participants over with `dat`,
and the task handle is consumed explicitly. None of it is implemented, and no
word of the language is reserved for it.

## 6. Why Actus

Actus is not intended to replace every systems language. Its focus is a
smaller and more explicit ownership model for low-level programs.

### Compared with Rust

Rust writes access as a type: a reference with a lifetime. Actus writes it as
the role a participant has in an action, and the call writes the role again.
There are no reference types and no lifetime parameters. The price is that a
returned view has exactly one origin and cannot outlive it. Memory-mapped
registers are reached through `std::volatile`, and exact layouts are declared
with `meta repr` and `pack`.

### Compared with C

C provides broad ABI compatibility and unrestricted low-level control, but
ownership and cleanup are primarily programmer conventions. Actus adds
compile-time checks for moves, views, use after a move, and double drops, and
it cleans up at the end of a scope, while preserving a stable C FFI boundary.
Actus does not remove C-level control: exact layouts (`meta repr`, `pack`),
volatile access (`std::volatile`) and any C function (`unsafe extern "C"`) are
available. Raw pointers, `unsafe` blocks and inline assembly are an accepted
design ([ADR-0012](docs/decisions/ADR-0012-low-level-primitives-and-unsafe-boundaries.md))
that is not implemented.

### Compared with Zig

Zig provides explicit low-level control and allocator-aware programming. Actus
adds a model of roles in which `erg`, `abs`, `ins`, and `dat` make visible, in
declarations and in calls, who owns a resource and who only observes it. This
rejects a use of memory after its owner is gone, at the cost that a view cannot
leave the scope of its owner. Both languages expose low-level control, but
Actus separates foreign code from safe code: a C function is declared with
`unsafe extern "C"`.

## 7. Design Boundaries and Trade-offs

Actus Alpha deliberately chooses a restricted safety model instead of trying
to reproduce every capability of mature systems languages.

- An `abs` return requires exactly one statically known origin.
- A value that holds a view cannot outlive the owner of what it observes.
- The program does not describe how long views live in relation to each other.
- There are no tasks.
- The internal Actus unit ABI is unstable during Alpha.
- C is a stable FFI/ABI boundary, not a required compiler intermediate
  representation or safety authority.
- `perform Role for Type` is compile-time and lowers to direct calls. `abs
  dynamic Role` is explicit runtime dispatch through a two-word fat pointer;
  its Alpha cross-unit metadata contract is defined in
  [ADR-0017](docs/decisions/ADR-0017-dynamic-role-abi-and-cross-unit-metadata.md).
- Views with more than one origin and shared ownership of a value that changes
  are not part of Alpha. A participant is lent for one call with `ins`
  ([ADR-0020](docs/decisions/ADR-0020-exclusive-call-scope-loans-and-instrumental-role.md)).

These restrictions are intentional. They keep the compiler model predictable
while leaving room for later zero-copy abstractions that preserve the core
ownership guarantees.

## 8. Compiler Roadmap

The verified Alpha application workflow, standard-library contracts, and
accepted/rejected evidence are collected in the
[Alpha User Guide](docs/language/alpha-user-guide.md).

The first compiler is bootstrapped in Rust and consists of:

1. a lexer and parser for Actus blocks, verbs, roles, and expressions;
2. an AST and typed semantic analyzer;
3. records of views and checking of ownership states;
4. deterministic cleanup insertion;
5. a complete Alpha struct system with natural layouts, field ownership, and
   receiver-validated methods;
6. an LLVM backend (default) and a Cranelift backend for native objects and
   executables.

The C ABI is a stable interoperability boundary for external libraries,
operating-system interfaces, and platform runtimes. It is not required as an
intermediate representation, and it is not the safety authority. Actus
semantic safety checks are completed before code generation.

Release validation is fail-closed. Strict conformance checks source and
ownership semantics, module and documentation contracts, source limits,
targets, lockfiles, runtime bridges, and test execution before accepting a
result. `actus check --strict`, `actus build --strict`, and `actus test --strict`
are the release evidence commands; interactive non-strict mode must not be
used to claim conformance.

Later versions may introduce other zero-copy abstractions. Such features must preserve the Alpha ownership guarantees and will not silently weaken the rule that a view never outlives its owner.

Actus begins with a deliberately small core: predictable ownership, readable
systems code, deterministic destruction, and safety rules that can be
understood completely. The four ownership roles are
`erg`, `abs`, `dat`, and `ins`.
