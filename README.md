<div align="center">

# &#9889; KAIRO

### A programming language built from curiosity, engineered with intent.

<p>
  <strong>Statically typed</strong>
  &nbsp;|&nbsp;
  <strong>Readable</strong>
  &nbsp;|&nbsp;
  <strong>Interpreted or compiled to native code</strong>
  &nbsp;|&nbsp;
  <strong>Still being forged</strong>
</p>

<br />

<a href="https://github.com/Manzi-Elvis/Kairo">
  <img src="https://img.shields.io/github/stars/Manzi-Elvis/Kairo?style=for-the-badge&logo=github&label=STARS" alt="GitHub Stars" />
</a>
<a href="https://github.com/Manzi-Elvis/Kairo/network/members">
  <img src="https://img.shields.io/github/forks/Manzi-Elvis/Kairo?style=for-the-badge&logo=github&label=FORKS" alt="GitHub Forks" />
</a>
<a href="https://github.com/Manzi-Elvis/Kairo/issues">
  <img src="https://img.shields.io/github/issues/Manzi-Elvis/Kairo?style=for-the-badge&logo=github" alt="GitHub Issues" />
</a>
<a href="https://github.com/Manzi-Elvis/Kairo/actions/workflows/ci.yml">
  <img src="https://img.shields.io/github/actions/workflow/status/Manzi-Elvis/Kairo/ci.yml?style=for-the-badge&logo=github&label=CI" alt="CI" />
</a>
<a href="#license">
  <img src="https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue?style=for-the-badge" alt="License" />
</a>

<br />
<br />

> **Kairo is a programming language I'm building from the ground up: one lexer, one parser, one compiler pass, and one crazy idea at a time.**

<br />

<a href="#install">Install</a>
&nbsp;|&nbsp;
<a href="#quick-start">Quick Start</a>
&nbsp;|&nbsp;
<a href="#a-taste-of-kairo">A Taste of Kairo</a>
&nbsp;|&nbsp;
<a href="#what-works-today">What Works Today</a>
&nbsp;|&nbsp;
<a href="#how-it-works">How It Works</a>
&nbsp;|&nbsp;
<a href="#roadmap">Roadmap</a>
&nbsp;|&nbsp;
<a href="#contributing">Contributing</a>

</div>

---

> [!IMPORTANT]
> **Kairo is alpha software.** You can write and run real programs with it today, but the language and the compiler are still changing quickly and nothing is stable yet. Expect rough edges, and expect them to get fixed.

---

# What is Kairo?

**Kairo** is a statically typed programming language, designed and implemented from scratch in Rust.

It started with a simple question:

> **What if I built the language I wish existed?**

So instead of only reading about how compilers work, I decided to build one. A Kairo program can be run directly by the built-in interpreter, or compiled to a native executable through LLVM.

```text
Source -> Lexer -> Parser -> Type checker -> Intermediate form -> Interpreter
                                                              \-> LLVM IR -> native executable
```

# Why Kairo?

There are already incredible programming languages. C is powerful. Rust is powerful. Go is beautifully pragmatic. Python is incredibly productive.

So why build another one? Because building a programming language is one of the best ways to understand programming itself: language design, compiler construction, type systems, code generation, runtime design, memory management and developer experience.

I'm not trying to "kill" any language. I'm building something, learning something, and seeing how far I can take it.

# Install

**Windows (PowerShell):**

```powershell
irm https://raw.githubusercontent.com/Manzi-Elvis/Kairo/main/install.ps1 | iex
```

**Linux and macOS:**

```bash
curl -fsSL https://raw.githubusercontent.com/Manzi-Elvis/Kairo/main/install.sh | sh
```

Then open a new terminal and run `kairo --version`. Prefer to download by hand? Every
[release](https://github.com/Manzi-Elvis/Kairo/releases) has archives for Windows, Linux and macOS
(Apple silicon and Intel), plus checksums. To uninstall, delete the install folder
(`%LOCALAPPDATA%\Kairo` on Windows, `~/.kairo` elsewhere).

**With Cargo** (needs [Rust](https://rustup.rs)):

```bash
cargo install --git https://github.com/Manzi-Elvis/Kairo kairo
```

Or build it yourself:

```bash
git clone https://github.com/Manzi-Elvis/Kairo.git
cd Kairo
cargo build --release
./target/release/kairo --version
```

**Optional: native compilation.** `kairo run` needs nothing else. `kairo build` produces a native executable and needs [clang](https://clang.llvm.org) on your PATH:

| Platform | Install clang |
|---|---|
| Windows | `winget install LLVM.LLVM` (restart your terminal afterwards) |
| macOS | `xcode-select --install` |
| Linux | `sudo apt install clang` (or your distribution's equivalent) |
# Quick start

Create a file called `hello.kairo`:

```kairo
fn main() {
    print("Hello, Kairo!")
}
```

Run it:

```bash
kairo hello.kairo
```

The commands:

| Command | What it does |
|---|---|
| `kairo file.kairo [args]` | Run a program (same as `kairo run`) |
| `kairo run file.kairo [args]` | Run a program with the interpreter |
| `kairo check file.kairo` | Type-check a program without running it |
| `kairo build file.kairo` | Compile to a native executable (needs clang) |
| `kairo --version`, `kairo --help` | Version and usage |

# A taste of Kairo

```kairo
struct Point {
    x: Float,
    y: Float
}

enum Shape {
    Circle(radius: Float),
    Square(side: Float)
}

fn area(shape: Shape) -> Float {
    match shape {
        Shape::Circle(radius) => {
            return pi() * radius * radius
        }
        Shape::Square(side) => {
            return side * side
        }
    }
    return 0.0
}

fn describe(n: Int) -> String {
    if n % 15 == 0 {
        return "FizzBuzz"
    } else if n % 3 == 0 {
        return "Fizz"
    } else if n % 5 == 0 {
        return "Buzz"
    }
    return toString(n)
}

fn main() {
    // Variables are immutable unless declared with `mut`.
    greeting := "Hello, Kairo!"
    mut count := 0
    print(greeting)

    for i in 1..16 {
        print(describe(i))
        count = count + 1
    }
    print("printed " + toString(count) + " lines")

    origin := Point { x: 0.0, y: 0.0 }
    print(origin.x + origin.y)

    shapes := [Shape::Circle(radius: 1.0), Shape::Square(side: 3.0)]
    for shape in shapes {
        print(area(shape))
    }

    words := split("the quick brown fox", " ")
    print(toUpper(join(words, "-")))
}
```

This program is in the repository as [`examples/tour/tour.kairo`](examples/tour/tour.kairo).

Kairo tells you where things went wrong:

```text
error: cannot apply `+` to Int and Float
 --> demo.kairo:2:5
  |
2 |     x := 1 + 2.5
  |     ^^^^^^^^^^^^
  = help: Int and Float do not mix; convert one side with `toFloat(...)` or `toInt(...)`
```

# What works today

- **Types:** `Int` (64-bit), `Float`, `Bool`, `String`, structs, enums that carry data, and arrays
- **Variables:** `:=` declarations, `mut`, block scoping and shadowing
- **Control flow:** `if` / `else if` / `else`, `while`, `for` over ranges and arrays, `match` with exhaustiveness checking, `return`
- **Operators:** `+ - * / %`, comparisons, `&&`, `||`, `!` and unary `-` (the logical ones short-circuit)
- **Functions:** typed parameters, return types, recursion
- **Error handling:** the `?` operator on enums with `Ok(value: T)` and `Err(error: E)` variants
- **Modules:** `module`, `import` and `export` across files
- **A static type checker** with readable errors that point at the source
- **A small standard library:** `print`, `input`, string functions (`split`, `join`, `trim`, `replace`, `substring`, ...), conversions (`toInt`, `toFloat`, `toString`), math (`sqrt`, `pow`, `round`, `sin`, ...), files (`readFile`, `writeFile`, ...), `args()` and `exit()`
- **Two ways to run a program:** the interpreter, or a native executable through LLVM and clang

The full reference lives in [`docs/language/syntax.md`](docs/language/syntax.md).

## Known limitations

Kairo is young, and it's better to say so plainly:

- Native programs never free memory. That's fine for short programs, not for long-running ones.
- `==` on structs, enums and arrays works in the interpreter but not in native builds yet.
- No generics, closures, `break`/`continue` or concurrency yet.
- Runtime errors (division by zero, index out of bounds, ...) are printed without a source position.
- Strings are byte strings: length and slicing count bytes, so non-ASCII text is only reliable for printing and concatenation.

# How it works

```mermaid
flowchart LR
    Source["Source (.kairo)"] --> Lexer
    Lexer --> Parser
    Parser --> AST
    AST --> Loader["Module loader"]
    Loader --> Types["Type checker"]
    Types --> HIR["HIR (desugaring)"]
    HIR --> Interp["Interpreter"]
    HIR --> LLVM["LLVM IR + C runtime"]
    LLVM --> Clang["clang"]
    Clang --> Exe["Native executable"]
```

- The **lexer** and **parser** turn text into an abstract syntax tree.
- The **loader** resolves `import`s across files and enforces `export` visibility.
- The **type checker** rejects mistakes before anything runs.
- **HIR** is a simpler form of the program: `match` and `for` are rewritten into `if` and `while`, so every backend gets them for free.
- The **interpreter** runs HIR directly. The **code generator** emits textual LLVM IR, and a small C runtime provides strings, files and math. `clang` links the two into an executable.

# Project structure

```text
Kairo/
  cli/                  the `kairo` command
  compiler/
    lexer/ parser/ ast/ loader/ typecheck/ hir/
    interpreter/        `kairo run`
    codegen/            LLVM IR generation and the native C runtime (`kairo build`)
    builtins/           standard-library signatures shared by all stages
    diagnostics/        error rendering
  examples/             programs, all checked in both execution modes
  docs/language/        language reference
  scripts/              release and example-checking scripts
```

# Roadmap

Done:

- [x] Lexer, parser and AST
- [x] Static type checker with exhaustive `match` and readable errors
- [x] Interpreter (`kairo run`)
- [x] Multi-file modules
- [x] Native compiler through LLVM IR and clang (`kairo build`)
- [x] Standard library basics: strings, math, files, arguments
- [x] `Float` and 64-bit `Int`

Next:

- [x] Continuous integration and prebuilt downloads for Windows, Linux and macOS
- [ ] Documentation website and tutorial
- [ ] `kairo fmt` formatter and a REPL
- [ ] Generics and a real `Result` type
- [ ] Closures
- [ ] Memory management for native programs
- [ ] Structural equality for structs, enums and arrays in native code
- [ ] Concurrency
- [ ] Package manager
- [ ] Language server and VS Code extension
- [ ] Online playground

# Documentation

- [Language reference](docs/language/syntax.md): every feature, version by version
- [Examples](examples/): small programs for each part of the language
- A documentation website with a step-by-step tutorial is planned.

# Contributing

You do **not** need to be a compiler expert to contribute. You can report bugs, improve documentation, add tests or examples, propose language features, or work on the compiler itself.

```bash
git clone https://github.com/Manzi-Elvis/Kairo.git
cd Kairo
cargo test
```

`scripts/check-examples.ps1` (PowerShell, needs clang) runs every example through both the interpreter and the native compiler and checks that they agree.

Found a bug? Open an issue with the program and the output you saw. Have an idea or a strong opinion about how the language should work? Start a discussion. I want those decisions to happen in public.

# The Kairo philosophy

I don't want Kairo to become a language that simply copies another language. I want it to have opinions. Some will be good, some will be questionable, and some will make me look back at an old commit and say "what on earth was I thinking?" That's okay, because Kairo isn't just about the final language. It's about the engineering journey.

# Built in public

```text
an idea
  +
a compiler
  +
a ridiculous amount of curiosity
  +
a lot of debugging
  +
coffee
  =
Kairo
```

# About the creator

**Kairo is created and maintained by [Elvis Manzi Rurangirwa](https://github.com/Manzi-Elvis).**

I'm a software developer who enjoys going one layer deeper than necessary. Instead of just using a programming language, I decided to build one. Instead of only using frameworks, I want to understand what happens underneath them. Instead of asking "how does this work?", I eventually end up asking: **"Could I build it?"** Kairo is one of those questions.

# License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT) at your option.

---

<div align="center">

# &#9889; Kairo

### The language is young. The ideas are not.

**Built with curiosity. Engineered with intent. Still being forged.**

<sub>&copy; Elvis Manzi Rurangirwa &middot; Kairo Programming Language</sub>

</div>