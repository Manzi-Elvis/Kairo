---

# Kairo v0.2 additions: Int, Bool, arithmetic, comparison, if/else

## New tokens
- Keywords: `if`, `else`, `true`, `false`
- Int literals: `[0-9]+` (no floats, no negative literals yet — `-5` is unary-minus-free for now; deferred)
- Operators: `-` `*` `/` `==` `!=` `<` `>` `<=` `>=`

## New expression precedence (lowest to highest)
1. equality: `==` `!=`
2. comparison: `<` `>` `<=` `>=`
3. term: `+` `-`
4. factor: `*` `/`
5. primary: literals, identifiers, calls

## New statements
- `if <expr> { ... }`
- `if <expr> { ... } else { ... }`

## Explicitly deferred
- Parenthesized grouping expressions `(1 + 2) * 3`
- `while` loops
- Unary minus / not
- Float literals
- `else if` chains (must nest explicit `else { if ... }` for now)
---

# Kairo v0.3 additions: while loops, grouping expressions

## New tokens
- Keyword: `while`

## New statements
- `while <expr> { ... }`

## New expressions
- `( <expr> )` — grouping, highest precedence, above primary literals

---

# Kairo v0.4 additions: mut, real assignment

## New tokens
- Keyword: `mut`
- Operator: `=` (plain assignment, distinct from `:=` and `==`)

## New statement forms
- `mut name := <expr>` — declares a **mutable** variable
- `name := <expr>` — declares an **immutable** variable (unchanged from v0.1)
- `name = <expr>` — reassigns an existing **mutable** variable

## New error cases
- `:=` on a name already declared in the same scope → error (no shadowing yet)
- `=` on a name that was never declared → error
- `=` on a name declared without `mut` → error (immutable)

---

# Kairo v0.5 additions: user-defined functions

## New tokens
- Keyword: `return`
- Punctuation: `,` (comma), `:` (colon, distinct from `:=`), `->` (arrow)

## New function syntax

```
fn name(param: Type, param2: Type) -> ReturnType { ... }
```

- Parameters are comma-separated `name: Type` pairs (zero or more)
- `-> ReturnType` is optional; omitting it means the function returns Unit
- Type names are parsed but not statically checked yet (no type-checker
  pass exists until Phase 3) — mismatches surface as runtime TypeErrors
  the same way untyped values already do

## New statement
- `return <expr>` — returns a value from the current function
- `return` (bare, immediately before `}`) — returns Unit

## New value
- `Unit` — the "no meaningful value" result of a function with no
  return statement, or a bare `return`

## Semantics
- Functions do not close over the caller's variables (no closures yet)
  — each call gets a fresh, empty variable scope containing only its
    parameters
- Recursion is supported (functions can call themselves and each other)
- Calling a function with the wrong number of arguments is a runtime error

---

# Kairo v0.6 additions: structs

## New tokens
- Keyword: `struct`
- Punctuation: `.` (dot, for field access)

## New top-level declaration

```
struct Name {
field: Type,
field2: Type
}
```

Fields are comma-separated `name: Type` pairs (zero or more). This
deviates from the spec's newline-separated example (section 14) —
comma-separated matches the convention already used for function
parameters, and no significant-whitespace handling exists in the
lexer yet.

## New expressions
- `Name { field: <expr>, field2: <expr> }` — struct literal.
  All declared fields must be supplied exactly once; unknown
  or missing fields are errors.
- `<expr>.field` — field access, chainable (`a.b.c`)

## Ambiguity: struct literals in if/while conditions
`if x { ... }` is ambiguous between "condition `x`, then a block"
and "condition is the struct literal `x { ... }`". Kairo resolves
this the same way Rust does: struct literals are **not** parsed
directly inside `if`/`while` conditions. Wrap in parentheses if
one is genuinely needed there: `if (x { ... }) { ... }`.

## Explicitly deferred
- Field mutation (`obj.field = value`) — structs are read-only
  after construction for now; only whole-variable reassignment
  via `=` (if the variable is `mut`) is possible
- Struct methods
- Generic structs

---

# Kairo v0.7: static type checking

`kairo check` and `kairo run` now perform static type checking
after parsing, before execution. Mismatched operand types, wrong
argument types/counts, struct field mismatches, non-Bool
conditions, and undefined types/functions/structs are now caught
as `type error: ...` without needing to run the program.

---

# Kairo v0.8: enums (construction only, no match yet)

## New tokens
- Keyword: `enum`
- Punctuation: `::` (double colon, for `EnumName::Variant`)

## New declaration

```
enum Status {
  Pending,
  Failed(reason: String)
}
```

Variants are comma-separated. A variant with no parentheses carries
no data; a variant with `(name: Type, ...)` carries named fields,
same shape as struct fields.

## New expression
- `EnumName::Variant` — unit variant construction
- `EnumName::Variant(field: <expr>, ...)` — data variant construction,
  same field-matching rules as struct literals (all fields required,
  by name, no extras)

## Deferred to v0.9
- `match` expressions/statements — this slice only supports
  constructing and passing enum values around, not inspecting them
- `Option<T>` / `Result<T, E>` as built-ins — needs generics, which
  don't exist yet; deferred further than v0.9

  ---

# Kairo v0.9: match statements and exhaustiveness

## New tokens
- Keyword: `match`
- Punctuation: `=>` (fat arrow)
- `_` is not a new token — it's the existing identifier `_` treated
  as a wildcard pattern only inside match arms.

## New statement
```
match <scrutinee> {
  EnumName::Variant => { ... }
  EnumName::Variant(binding1, binding2) => { ... }
  5 => { ... }
_   => { ... }
}
```
- No commas between arms — each arm's `{ ... }` delimits it.
- Enum variant patterns bind fields **positionally** by the order
  declared in the `enum`, regardless of the binding name chosen.
- Literal patterns (`Int`, `Bool`, `String`) match by value equality.
- `_` matches anything and binds nothing.

## Exhaustiveness (checked statically by `kairo check`)
- Enum scrutinee: every variant must have an arm, or a `_` arm.
- Bool scrutinee: both `true` and `false` must have arms, or `_`.
- Int/String/Struct/Unit scrutinee: a `_` arm is required (no way
  to enumerate all values).

## Known limitation
Pattern bindings are scoped to their arm by the type checker (not
visible after the match, not shared between arms). The interpreter
still uses one flat per-function variable scope like the rest of
the language, so bindings technically remain accessible after the
match at runtime too. Harmless today since the type checker already
rejects any program that could observe the difference — worth
tightening once real block scoping exists.

## Deferred
- Match as an expression (returning a value)
- Nested/compound patterns, guards (`if` conditions on arms)
- `Option<T>` / `Result<T, E>` built-ins (still blocked on generics)

---

# Kairo v0.10: arrays

## New tokens
- Punctuation: `[`, `]`

## New expressions
- `[<expr>, <expr>, ...]` — array literal, type inferred from elements
  (all elements must share one type; empty literals are not yet
  supported — no way to infer their type without generics syntax)
- `<expr>[<expr>]` — indexing (read), Int index, runtime bounds check

## New statement
- `name[<expr>] = <expr>` — index assignment; `name` must be a `mut`
  variable bound to an array

## New built-in functions
- `len(arr) -> Int`
- `push(arr, item) -> Array<T>` — returns a **new** array with `item`
  appended; does not mutate `arr` (consistent with Kairo's current
  value-semantics-only model — no references exist yet)

## Deferred
- Array types in function parameters/return types (`Array<Int>`) —
  blocked on generic type syntax, which doesn't exist yet
- `for`/`for-in` loops — iterate with `while` + `len` + indexing for now
- Negative indices, slicing, `pop`/`remove`

---

# Kairo v0.11: `?` error propagation (convention-based, not generic)

## New token
- Punctuation: `?`

## New expression
- `<expr>?` — postfix. `<expr>` must have an enum type with exactly
  an `Ok(value: T)` variant and an `Err(error: E)` variant (checked
  by name, not by a compiler-recognized generic type). The current
  function's return type must be that exact same enum. If `<expr>`
  evaluates to `Err(e)`, the function returns that `Err(e)`
  immediately. If `Ok(v)`, the expression evaluates to `v`.

## Known limitation
This is not the spec's generic `Result<T, E>` (section 17) — Kairo
has no generic type syntax yet (the same reason `Array<T>` function
parameters were deferred). Each error-returning function family
needs its own concretely-typed Ok/Err enum declared by the user,
e.g.:

```
enum IntResult {
Ok(value: Int),
Err(error: String)
}
```
`?` works on any enum shaped this way, regardless of its name. Real
generics would let one `Result<T, E>` cover every case — worth
revisiting once generics exist.

---

# Kairo v0.12: modules, imports, export

## New syntax
- `module Name` — optional file header; if present, must match the
  file's name (without `.kairo`), enforced by the CLI
- `import Name` — loads the sibling file `Name.kairo` in the same
  directory and merges its exported declarations in
- `export` — prefix on `struct`/`enum`/`fn` to make it importable

## Visibility rule
A file's own code may use its own declarations freely, exported or
not. To use a declaration from another file, that file must be
directly imported (not just transitively reachable) and the
declaration must be `export`ed. Violating either rule is a
`SymbolNotAccessible` error at `kairo check`/`run` time.

---

# Kairo v0.13: HIR (compiler-internal, no new syntax)

A new `kairo-hir` crate lowers the AST into a desugared High-level
IR (spec section 57), currently exercised as a standalone, tested
compiler pass — not yet wired into `kairo run`/`check` in place of
the AST-walking interpreter.

## What's lowered
- `match` statements → nested `if`/`else` chains using two new HIR
  node kinds: `IsVariant` (tag test) and `VariantField` (positional
  field extraction). The `Pattern` concept from the AST does not
  exist at this level. The match scrutinee is evaluated once into a
  generated temporary (`__match_scrutinee_N`), matching how a real
  compiler avoids re-evaluating it per arm.

## What's NOT lowered (documented limitation)
- `?` (`Expr::Try`) passes through unchanged. Desugaring it requires
  knowing which enum the inner expression evaluates to, which is
  type information — this lowering pass is purely syntactic and has
  no type checker integration. Revisit once HIR carries inferred
  types.
- MIR (ownership, borrows, moves, drops — section 58) is out of
  scope. It only earns its keep in service of a native-codegen
  backend, which does not exist yet (`kairo build` is still a stub).

  
---

# Kairo v0.14: HIR wired into execution

`kairo run` now executes the lowered HIR instead of the raw AST:
source → lex → parse → typecheck (AST) → lower (HIR) → interpret (HIR)

`kairo check` is unchanged — it only performs lex/parse/typecheck on
the AST (needed since exhaustiveness checking operates on
`Pattern`/`Stmt::Match`, which no longer exist once lowered).

`match` statements are eliminated entirely by the time the
interpreter runs: they become `if`/`else` chains testing `IsVariant`
and extracting fields via `VariantField`. This means
`RuntimeError::NonExhaustiveMatch` no longer exists as a possible
runtime outcome — the type checker's static exhaustiveness check
(section on match, v0.9) is now the sole enforcement point.


---

# Kairo v0.15: native compilation (Int/Bool subset)

`kairo build <file>` now produces a real native executable via:
source → lex → parse → typecheck (AST) → lower (HIR) → codegen (LLVM IR) → clang → executable

## Supported in native codegen
- `Int` (32-bit), `Bool`
- Arithmetic (`+ - * /`), comparisons, equality
- Functions with `Int`/`Bool` params and return types, including recursion
- `if`/`else`, `while`
- `print` for `Int` and `Bool`

## Not yet supported natively (rejected with a clear codegen error)
- `String`, structs, enums, arrays, `match`, `?`, modules — these
  still run correctly under `kairo run` (the interpreter), just not
  under `kairo build` yet. Each will be added to codegen in a future
  slice, the same way the interpreter grew feature by feature.

## Known limitations
- Native `Int` is 32-bit, unlike the interpreter's 64-bit `Int`
  (kept simple for portable `printf` formatting).
- Division by zero is undefined behavior in native code (LLVM's
  `sdiv`), unlike the interpreter's clean `DivisionByZero` error.
- A function that doesn't return on every code path gets a silent
  default return (0/false/void) in native code — a pre-existing gap
  in the type checker (it doesn't verify all paths return), now
  more consequential for codegen than for the interpreter.
- Requires `clang` installed and on `PATH`.

---

# Kairo v0.16: native String support

`kairo build` now supports `String`: literals, `+` concatenation,
`==`/`!=` equality (via `strcmp`), passing/returning strings through
functions, and `print(String)`.

## Implementation notes
- String literals become deduplicated global constants in the
  emitted `.ll`.
- Concatenation allocates a new buffer via `malloc` + `strlen` +
  `strcpy` + `strcat` at runtime.
- **Memory is never freed** — every heap allocation leaks for the
  process's lifetime. This is an explicit, scoped first pass (same
  pattern as every other documented limitation in this project): a
  real memory strategy (refcounting, arena, GC) is future work, not
  attempted here.

## Still not supported natively
Structs, enums, arrays, match, `?`, modules — unchanged from v0.15.

---

# Kairo v0.17: native struct support

`kairo build` now supports structs: declaration becomes a native
LLVM struct type (`%Name = type { ... }`), construction allocates
via `malloc`, and field access/passing-by-pointer work through
functions.

## Implementation notes
- Structs are heap-allocated (leaked, same as String) and passed by
  pointer (`%Name*`) everywhere — fields, params, return values.
- Struct **equality** (`==`/`!=`) is explicitly rejected rather than
  silently comparing pointers (which would diverge from the
  interpreter's structural equality). Structural equality codegen is
  future work.
- `print(struct)` is not yet supported.

## Still not supported natively
Enums, arrays, match, `?`, modules — unchanged.


---

# Kairo v0.18: native enum support (and match, for free)

`kairo build` now supports enums and `match`. Since HIR already
desugars `match` into `if`/`else` chains using `IsVariant`/
`VariantField` (back in v0.14), adding enum codegen made `match`
work natively with no separate match-codegen logic.

## Implementation notes
- Every enum shares one physical LLVM type:
  `%__kairo_enum = type { i32, i8* }` — a tag plus an opaque payload
  pointer. Each data-carrying variant gets its own payload struct
  type (`%EnumName_VariantName`), heap-allocated and pointed to by
  the union's second field. Unit variants store a null payload
  pointer.
- This works because the type checker already guarantees every
  `IsVariant`/`VariantField` access targets the correct enum/variant
  — codegen doesn't need to re-verify that.
- Enum **equality** is rejected, same reasoning as struct equality
  (v0.17): comparing tagged-union pointers isn't structural
  comparison.
- `print(enum)` is not yet supported.

## Still not supported natively
Arrays, `?`, modules.

## Verified
`examples/native/status.kairo` — the same program from the v0.9
interpreter match milestone — now compiles to a native executable
and produces identical output to the interpreter.

---

# Kairo v0.19: native array support

`kairo build` now supports arrays: literals, indexing (read/write),
`len`, and `push`.

## Implementation notes
- Every array shares one physical LLVM type:
  `%__kairo_array = type { i64, i8* }` — a length plus an opaque
  element-buffer pointer. The actual element type is tracked only in
  Rust's `LType`, not in LLVM's type system (same approach as the
  enum tagged union in v0.18).
- Out-of-bounds access (read or write) prints `index out of bounds`
  and calls `exit(1)` — LLVM has no bounds-checked array primitive,
  so this is the honest alternative to silent undefined behavior.
  One unsigned comparison (`icmp ult`) catches negative indices too,
  since a negative i64 reinterpreted as unsigned is enormous.
- `push` follows the same value-semantics as the interpreter: it
  allocates a new backing buffer and returns a new array header,
  leaving the original array (and its buffer) untouched.
- Array **equality** (`==`/`!=`) and empty array literals (`[]`,
  whose element type can't be inferred without more type information
  than this syntactic codegen pass has) are rejected.

## Still not supported natively
`?`, modules.

## Verified
`examples/native/arrays.kairo` — sum via loop+indexing, index
assignment, `len`, value-semantics `push`, and an out-of-bounds
access correctly terminating the process — all confirmed against a
compiled native executable.


---

# Kairo v0.20: native `?` operator

`kairo build` now supports `?`. It evaluates the inner enum
expression, branches on whether its tag is `Ok`, and either:
- extracts and continues with the `Ok` variant's `value` field, or
- returns the whole `Err` enum value immediately from the current
  function.

## Implementation notes
- No cast is needed when returning the `Err` value early, even
  though the function's declared return type is a different
  Kairo-level enum name than `?`'s own expression type in general —
  every enum shares the same physical LLVM type
  (`%__kairo_enum* `), and the type checker already guarantees `?`
  is only used when both sides are the same enum.
- This is the same convention-based `?` from the interpreter (v0.11):
  works on any enum shaped with `Ok(value: T)`/`Err(error: E)`
  variants, not a compiler-recognized generic `Result<T, E>`.

## Still not supported natively
Modules — the one remaining gap. The CLI's `build` command doesn't
yet route a loader-merged multi-file `Program` into codegen the way
`run`/`check` do.

## Verified
`examples/native/try.kairo` — the same program from the v0.11
interpreter milestone — compiles natively and produces identical
output (`division by zero`).


---

# Kairo v0.21: native codegen reaches feature parity

`kairo build` already supported multi-file modules as of v0.12 —
`run`, `check`, and `build` have shared the same `kairo-loader`-based
`compile()` function in the CLI since modules were introduced, so
native codegen inherited module support automatically as each
language feature (structs, enums, arrays, `?`) was added to it in
later slices. This version is a verification and documentation
milestone, not a new code slice.

## Verified
`examples/modules/main.kairo` (the two-file Point/distanceSquared
program from v0.12) compiles via `kairo build` and produces output
identical to `kairo run`.

## Native codegen feature matrix (as of v0.21)
| Feature | Native (`kairo build`) |
|---|---|
| Int/Bool/String | yes |
| Structs | yes (equality not yet implemented) |
| Enums + match | yes (equality not yet implemented) |
| Arrays | yes, with bounds checking (equality not yet implemented) |
| `?` operator | yes |
| Modules | yes |

Native codegen now covers the same language surface as the
interpreter. Remaining differences are implementation-depth items,
not missing features:
- 32-bit Int (vs. the interpreter's 64-bit)
- No real memory management (everything leaks via malloc)
- Struct/enum/array equality not yet implemented in codegen
- Division by zero is undefined behavior natively, vs. a clean error
  in the interpreter
- A non-returning function path gets a silent default value natively
  rather than surfacing the interpreter's Unit-mismatch behavior


---

# Kairo v0.22: native 64-bit Int and division-by-zero checks

`kairo build` now uses 64-bit `Int`, matching the interpreter, and
`print` uses `%lld` for the wider type. Every division checks its
divisor: on zero it prints `division by zero` and exits with status
1, instead of invoking LLVM's undefined behavior for `sdiv`.

## Still different from the interpreter
- No real memory management (everything leaks via malloc)
- Struct/enum/array equality is not implemented in codegen
- A function that doesn't return on every path gets a silent default
  value natively

 
---

# Kairo v0.23: lexical block scoping

Every `{ ... }` block is now its own scope.

- A variable is visible from its declaration to the end of its block.
- Declaring a name that already exists in the same block is an error.
  Declaring a name that exists in an enclosing block shadows it.
- Parameters and the top level of a function body share one scope, so
  redeclaring a parameter is an error.
- Variables declared in a loop body are fresh on every iteration.
- `match` arm bindings are scoped to their arm.

## Fixes
- Interpreter: declaring a variable inside a loop body, a `match`
  inside a loop, or the same binding name in two `match`es no longer
  fails with `AlreadyDeclared`.
- Native: stack slots are hoisted to the function entry block and
  uniquely named, so loops no longer grow the stack and same-named
  variables in different blocks produce valid IR.


---

# Kairo v0.24: more operators and `else if`

## New syntax
- `else if` chains: `if a { ... } else if b { ... } else { ... }`
  (sugar for `else { if ... }`).
- `%` remainder. A zero right-hand side is a runtime error, like `/`.
- Unary `-` and `!`.
- `&&` and `||`, which short-circuit: the right operand is only
  evaluated when the left one doesn't already decide the result.
- Negative integer literals in `match` patterns (`-1 => { ... }`).

## Precedence, lowest to highest
`||`, `&&`, `== !=`, `< > <= >=`, `+ -`, `* / %`, unary `- !`,
then postfix (`.field`, `[i]`, `?`, calls).


---

# Kairo v0.25: `for` loops and string escapes

## `for` loops
- `for i in 0..n { ... }` loops `i` over `0, 1, ..., n-1`. The end is
  exclusive, and both bounds are evaluated once, before the loop.
- `for x in array { ... }` loops over the elements of an array.
- The loop variable is a fresh, immutable binding on every iteration,
  and it is scoped to the loop body.
- `return` works inside a loop. There is no `break` or `continue` yet.
- `for` and `in` are now reserved words.

Loops are desugared to `while` loops in HIR, so the interpreter and
native compiler share one implementation.

## String escapes
`\n`, `\t`, `\r`, `\\` and `\"` are recognized inside string
literals. Any other escape is a lex error.


---

# Kairo v0.26: standard library core

| Function | Description |
|---|---|
| `input() -> String` | Reads one line from standard input, without its line ending. Returns `""` at end of input. |
| `toInt(s: String) -> Int` | Parses an integer: optional `+`/`-`, digits only, must fit in 64 bits. |
| `isInt(s: String) -> Bool` | True when `toInt(s)` would succeed. |
| `toString(x) -> String` | Converts an `Int`, `Bool` or `String` to a string. |
| `len(s: String) -> Int` | Length in bytes. (`len` also works on arrays.) |

## Failure behavior
Standard-library failures are runtime errors: the program prints a
message and exits with status 1. Check first with `isInt`. This will be
revisited once generics allow a real `Result` type.

## Notes
- A function you define yourself takes precedence over a standard-library
  function with the same name.
- String length and indexing count bytes, so non-ASCII text is only
  reliable for printing and concatenation.
- Native builds compile a small C runtime
  (`compiler/codegen/runtime/kairo_runtime.c`) with the same clang that
  compiles the generated code. The interpreter and the runtime implement
  identical behavior.

  
---

# Kairo v0.27: string functions

| Function | Description |
|---|---|
| `substring(s, start, end) -> String` | Bytes `start` up to (not including) `end`. Requires `0 <= start <= end <= len(s)`, otherwise an index-out-of-bounds error. |
| `contains(s, part) -> Bool` | True if `part` occurs in `s`. |
| `indexOf(s, part) -> Int` | Byte index of the first occurrence, or `-1`. |
| `startsWith(s, prefix) -> Bool`, `endsWith(s, suffix) -> Bool` | Prefix and suffix tests. |
| `trim(s) -> String` | Removes leading and trailing space, tab, newline, carriage return, vertical tab and form feed. |
| `toUpper(s) -> String`, `toLower(s) -> String` | ASCII case conversion. |
| `replace(s, from, to) -> String` | Replaces every non-overlapping occurrence. `from` must not be empty. |
| `split(s, sep) -> Array<String>` | Splits on every occurrence of `sep`: `split("a,,b", ",")` is `["a", "", "b"]`. `sep` must not be empty. |
| `join(parts, sep) -> String` | Joins an array of strings with `sep` between them. |

All functions work on bytes. Passing an empty search string to `replace`
or an empty separator to `split` is a runtime error, like the other
standard-library failures. The interpreter and the native runtime
implement identical behavior.


---

# Kairo v0.28: files, arguments, exit

| Function | Description |
|---|---|
| `readFile(path) -> String` | Whole file as text. Runtime error if it can't be read. |
| `writeFile(path, text)` | Creates or replaces a file. |
| `appendFile(path, text)` | Appends to a file, creating it if needed. |
| `fileExists(path) -> Bool` | True if the file can be opened for reading. |
| `deleteFile(path)` | Deletes a file. Runtime error if it can't be deleted. |
| `args() -> Array<String>` | Command-line arguments after the program name: `kairo run prog.kairo a b` or `./prog a b` gives `["a", "b"]`. |
| `exit(code)` | Ends the program with the given status (use 0 to 255). |

Files are read and written byte for byte, with no newline translation.
`readFile` is for text: a file containing a NUL byte is an error, and
the interpreter also rejects invalid UTF-8.

## Runtime errors
Runtime errors (including the earlier ones such as division by zero or
an index out of bounds) are now printed to **stderr** by both the
interpreter and native programs, and the exit status is 1. Anything the
program printed before the error is still on stdout.


---

# Kairo v0.29: Float

`Float` is a 64-bit IEEE 754 double.

## Syntax
- Literals: `3.14`, `0.5`, `2e3`, `1.5e-2`. A dot needs digits on both
  sides, so `0..3` is still a range.
- Arithmetic `+ - * /`, comparisons, and unary `-` work on floats.
  There is no `%` for floats.
- There is no implicit conversion: `1 + 2.5` is a type error. Convert
  explicitly with the functions below.

## Semantics
- Division by zero follows IEEE 754 (`inf`, `-inf`, `nan`); it is not an
  error. `nan` is not equal to anything, including itself.
- Floats print with up to 15 significant digits, like C's `%.15g`:
  `0.1 + 0.2` prints `0.3`, `1e21` prints `1e+21`, `0.00001` prints
  `1e-05`. `toString` uses the same format, in the interpreter and in
  native programs.

## Standard library
| Function | Description |
|---|---|
| `toFloat(n: Int) -> Float` | Converts an integer. |
| `toFloat(s: String) -> Float` | Parses `[+-]digits[.digits][e[+-]digits]`; anything else is a runtime error. |
| `isFloat(s: String) -> Bool` | True when `toFloat(s)` would succeed. |
| `toInt(x: Float) -> Int` | Truncates toward zero. A runtime error for `nan` or values outside the 64-bit range. |
| `toString(x: Float) -> String` | Formats as above. |

`toInt` and `toFloat` are overloaded: the compiler picks the version
from the argument type.

## Other changes
- Integer `+ - * /` now wrap on overflow in the interpreter, matching
  native programs (it used to panic in debug builds).
- An integer literal that doesn't fit in 64 bits is now a lexer error.


---

# Kairo v0.30: math functions

| Function | Description |
|---|---|
| `sqrt(x)`, `floor(x)`, `ceil(x)`, `round(x)` | `Float` to `Float`. `round` rounds halves away from zero. `sqrt` of a negative number is `nan`. |
| `pow(x, y)` | `x` raised to `y`, `Float` to `Float`. |
| `abs(x)` | Absolute value of an `Int` or a `Float`. `abs` of the smallest `Int` wraps to itself. |
| `min(a, b)`, `max(a, b)` | Smaller or larger of two `Int`s or two `Float`s (both the same type). For floats the result is unspecified when `nan` is involved. |
| `sin(x)`, `cos(x)`, `tan(x)`, `exp(x)` | `Float` to `Float`, angles in radians. |
| `log(x)` | Natural logarithm. |
| `atan2(y, x)` | Angle of the point `(x, y)`, in radians. |
| `pi()` | 3.141592653589793. A function because Kairo has no constants yet. |

Use `toInt(floor(x))` to turn a rounded float into an `Int`.

A function you define yourself with one of these names takes precedence
over the standard-library one, so existing programs keep working.
Native programs call the platform's C math library, as the interpreter
does. On Linux and macOS, `kairo build` links it with `-lm`.


---

# Kairo v0.31: readable errors

Compile errors now show where they happened:

```
error: cannot apply `+` to Int and Float
 --> examples/demo.kairo:2:5
  |
2 |     x := 1 + 2.5
  |     ^^^^^^^^^^^^
  = help: Int and Float do not mix; convert one side with `toFloat(...)` or `toInt(...)`
```

- **Syntax and lexical errors** point at the offending token.
- **Type errors** point at the statement they occurred in. Errors in imported
  modules show that module's file.
- All type errors are listed, followed by `error: aborting due to N previous errors`.
- **Runtime errors** (division by zero, index out of bounds, failed
  standard-library calls) are printed as `error: <message>` on stderr. They
  do not have a source location yet.
- Declaration headers (`fn`, `struct`, `enum` lines) are not located yet.
- `kairo build` explains unsupported native features and suggests `kairo run`.