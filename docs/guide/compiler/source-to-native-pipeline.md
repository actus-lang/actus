# Source-to-native pipeline

The lexer recognizes Actus tokens. The parser builds declarations and
expressions. The AST records source structure. Semantic analysis resolves names,
types, roles, module visibility, bounds, constants, and generic instances.

Ownership and cleanup analysis records moves, views, loans, scope exits, and
return paths.

An accepted program then becomes MIRA, a graph of actions for each verb. MIRA
says what happens in which order, which participant takes part in which role,
which way an `if`, a `case`, a `?` or a loop takes, and where each owner ends.
Native lowering makes one function from each MIRA body, and the selected back end
writes the object. The linker is called when an executable is requested.

Do not use code generation to repair a semantic error. Do not move backend types
into source syntax or make the parser perform ownership checks.
