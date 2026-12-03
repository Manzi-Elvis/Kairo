//! Turns the compiler's error values into readable messages with source
//! snippets.

use kairo_codegen::CodegenError;
use kairo_diagnostics::{render, Diagnostic};
use kairo_interpreter::RuntimeError;
use kairo_lexer::{LexError, TokenKind};
use kairo_loader::LoadError;
use kairo_parser::ParseError;
use kairo_typecheck::TypeError;
use std::path::PathBuf;

/// (line, column, underline length). No length means "to the end of the line".
type Pos = (usize, usize, Option<usize>);

/// Where a program's source files live, so errors can show snippets.
pub struct Sources {
    dir: PathBuf,
}

impl Sources {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    fn file(&self, module: &str) -> PathBuf {
        self.dir.join(format!("{module}.kairo"))
    }

    fn path(&self, module: &str) -> String {
        let shown = self.file(module).display().to_string();
        shown
            .strip_prefix("./")
            .or_else(|| shown.strip_prefix(".\\"))
            .unwrap_or(&shown)
            .to_string()
    }

    fn text(&self, module: &str) -> Option<String> {
        std::fs::read_to_string(self.file(module)).ok()
    }
}

fn count(n: usize, word: &str) -> String {
    if n == 1 {
        format!("{n} {word}")
    } else {
        format!("{n} {word}s")
    }
}

fn place(d: Diagnostic, path: String, pos: Pos) -> Diagnostic {
    let (line, column, len) = pos;
    let d = d.at(path, line, column);
    match len {
        Some(n) => d.with_len(n),
        None => d,
    }
}

pub fn type_diagnostic(e: &TypeError) -> Diagnostic {
    use TypeError::*;
    match e {
        UndefinedType(name) => Diagnostic::error(format!("unknown type `{name}`")).with_help(
            "the built-in types are Int, Float, Bool and String; structs and enums must be declared first",
        ),
        UndefinedVariable(name) => {
            Diagnostic::error(format!("cannot find variable `{name}` in this scope"))
                .with_help(format!("declare it first with `{name} := ...`"))
        }
        UndefinedFunction(name) => Diagnostic::error(format!("cannot find function `{name}`"))
            .with_help("check the spelling, or declare it with `fn`"),
        UndefinedStruct(name) => Diagnostic::error(format!("unknown struct `{name}`")),
        AlreadyDeclared(name) => {
            Diagnostic::error(format!("`{name}` is already declared in this scope")).with_help(
                "pick another name, or change the existing variable with `=` if it was declared with `mut`",
            )
        }
        ImmutableAssignment(name) => {
            Diagnostic::error(format!("cannot assign to `{name}` because it is not mutable"))
                .with_help(format!("declare it with `mut {name} := ...`"))
        }
        Mismatch { expected, found, context } => {
            if expected.starts_with("matching operand types") {
                let op = context.strip_prefix("binary ").unwrap_or(context);
                let d = Diagnostic::error(format!("cannot apply {op} to {found}"));
                return if found.as_str() == "Int and Float" || found.as_str() == "Float and Int" {
                    d.with_help(
                        "Int and Float do not mix; convert one side with `toFloat(...)` or `toInt(...)`",
                    )
                } else {
                    d
                };
            }
            if let Some(name) = context.strip_prefix("call to ") {
                if expected.contains('(') {
                    return Diagnostic::error(format!("no version of {name} accepts ({found})"))
                        .with_help(format!("available: {expected}"));
                }
            }
            Diagnostic::error(format!(
                "mismatched types in {context}: expected {expected}, found {found}"
            ))
        }
        CannotInferType(name) => Diagnostic::error(format!("cannot infer the type of `{name}`"))
            .with_help("an empty array `[]` has no element type; start with at least one element"),
        WrongArgCount { callee, expected, found } => Diagnostic::error(format!(
            "`{callee}` expects {} but {found} {} given",
            count(*expected, "argument"),
            if *found == 1 { "was" } else { "were" }
        )),
        UnknownField { struct_name, field } => {
            Diagnostic::error(format!("struct `{struct_name}` has no field `{field}`"))
        }
        MissingField { struct_name, field } => {
            Diagnostic::error(format!("missing field `{field}` in `{struct_name}` literal"))
        }
        DuplicateField(name) => {
            Diagnostic::error(format!("field `{name}` is given more than once"))
        }
        NotAStruct(what) => Diagnostic::error(format!(
            "cannot access a field of `{what}`, which is not a struct"
        )),
        NoMainFunction => Diagnostic::error("the program has no `main` function")
            .with_help("add `fn main() { ... }`"),
        UndefinedEnum(name) => Diagnostic::error(format!("unknown enum `{name}`")),
        UndefinedVariant { enum_name, variant } => {
            Diagnostic::error(format!("enum `{enum_name}` has no variant `{variant}`"))
        }
        NonExhaustiveMatch(detail) => {
            Diagnostic::error(format!("non-exhaustive `match`: {detail}"))
                .with_help("add the missing cases, or a `_` wildcard arm")
        }
        NotResultShaped(what) => {
            Diagnostic::error(format!("the `?` operator cannot be used with `{what}`")).with_help(
                "`?` works on enums that have `Ok(value: T)` and `Err(error: E)` variants",
            )
        }
        Located { error, .. } => type_diagnostic(error),
    }
}

fn quote(expected: &str) -> String {
    if expected.contains(char::is_whitespace) {
        expected.to_string()
    } else {
        format!("`{expected}`")
    }
}

fn describe_token(kind: &TokenKind) -> String {
    match kind {
        TokenKind::Identifier(name) => format!("identifier `{name}`"),
        TokenKind::IntLiteral(n) => format!("number `{n}`"),
        TokenKind::FloatLiteral(text) => format!("number `{text}`"),
        TokenKind::StringLiteral(_) => "a string literal".to_string(),
        TokenKind::Eof => "end of file".to_string(),
        TokenKind::LBrace => "`{`".to_string(),
        TokenKind::RBrace => "`}`".to_string(),
        other => format!("`{other:?}`"),
    }
}

fn lex_diagnostic(e: &LexError) -> (Diagnostic, Pos) {
    match e {
        LexError::UnterminatedString { line, column } => (
            Diagnostic::error("unterminated string literal")
                .with_help("add the closing `\"` to end the string"),
            (*line, *column, Some(1)),
        ),
        LexError::UnrecognizedChar { ch, line, column } => (
            Diagnostic::error(format!("unexpected character `{ch}`")),
            (*line, *column, Some(1)),
        ),
        LexError::InvalidEscape { ch, line, column } => (
            Diagnostic::error(format!("unknown escape sequence `\\{ch}` in string"))
                .with_help("the supported escapes are \\n, \\t, \\r, \\\\ and \\\""),
            (*line, *column, Some(2)),
        ),
        LexError::InvalidNumber { text, line, column } => (
            Diagnostic::error(format!("the integer `{text}` is too large")).with_help(
                "Int is a 64-bit signed integer: the largest value is 9223372036854775807",
            ),
            (*line, *column, Some(text.chars().count())),
        ),
    }
}

fn parse_diagnostic(e: &ParseError) -> (Diagnostic, Option<Pos>) {
    match e {
        ParseError::UnexpectedToken {
            expected,
            found,
            span,
        } => (
            Diagnostic::error(format!(
                "expected {}, found {}",
                quote(expected),
                describe_token(found)
            )),
            Some((
                span.line,
                span.column,
                Some(span.end.saturating_sub(span.start).max(1)),
            )),
        ),
        ParseError::UnexpectedEof { expected } => (
            Diagnostic::error(format!(
                "unexpected end of file: expected {}",
                quote(expected)
            ))
            .with_help("a `{`, `(` or `[` is probably never closed"),
            None,
        ),
    }
}

pub fn load_diagnostic(e: &LoadError) -> Diagnostic {
    use LoadError::*;
    match e {
        Io(msg) => Diagnostic::error(format!("could not read a source file: {msg}")),
        Lex { error, .. } => lex_diagnostic(error).0,
        Parse { error, .. } => parse_diagnostic(error).0,
        ModuleNameMismatch { file, declared } => Diagnostic::error(format!(
            "file `{file}` declares `module {declared}`, which does not match its file name"
        ))
        .with_help("a module's name must match the name of its file"),
        CyclicImport(module) => {
            Diagnostic::error(format!("import cycle involving module `{module}`"))
                .with_help("modules cannot import each other, directly or through other modules")
        }
        DuplicateDeclaration { name, module_a, module_b } => Diagnostic::error(format!(
            "`{name}` is declared in both `{module_a}` and `{module_b}`"
        )),
        SymbolNotAccessible { name, from_module, origin_module } => Diagnostic::error(format!(
            "`{name}` from module `{origin_module}` cannot be used in `{from_module}`"
        ))
        .with_help(format!(
            "mark it with `export` in `{origin_module}`, and `import {origin_module}` directly in `{from_module}`"
        )),
    }
}

pub fn runtime_message(e: &RuntimeError) -> String {
    match e {
        RuntimeError::UndefinedVariable(n) => format!("undefined variable `{n}`"),
        RuntimeError::UndefinedFunction(n) => format!("undefined function `{n}`"),
        RuntimeError::WrongArgCount {
            callee,
            expected,
            found,
        } => format!(
            "`{callee}` expects {} but {found} {} given",
            count(*expected, "argument"),
            if *found == 1 { "was" } else { "were" }
        ),
        RuntimeError::NoMainFunction => "the program has no `main` function".to_string(),
        RuntimeError::TypeError(msg) => format!("type error while running: {msg}"),
        RuntimeError::DivisionByZero => "division by zero".to_string(),
        RuntimeError::AlreadyDeclared(n) => format!("`{n}` is already declared in this scope"),
        RuntimeError::ImmutableAssignment(n) => {
            format!("cannot assign to `{n}` because it is not mutable")
        }
        RuntimeError::StructError(msg)
        | RuntimeError::EnumError(msg)
        | RuntimeError::StdlibError(msg) => msg.clone(),
        RuntimeError::IndexOutOfBounds(i) => format!("index out of bounds (index {i})"),
        RuntimeError::TryPropagate(_) => "internal error: `?` escaped to the top level".to_string(),
        RuntimeError::NotResultShaped(what) => format!("`?` cannot be used with `{what}`"),
        RuntimeError::Exit(code) => format!("program exited with status {code}"),
    }
}

fn summary(n: usize) -> String {
    if n == 1 {
        "error: aborting due to 1 previous error".to_string()
    } else {
        format!("error: aborting due to {n} previous errors")
    }
}

pub fn render_type_errors(errors: &[TypeError], sources: &Sources) -> String {
    let mut parts = Vec::new();
    for e in errors {
        match e {
            TypeError::Located {
                file,
                line,
                column,
                error,
            } => {
                let d = place(
                    type_diagnostic(error),
                    sources.path(file),
                    (*line, *column, None),
                );
                parts.push(render(&d, sources.text(file).as_deref()));
            }
            other => parts.push(render(&type_diagnostic(other), None)),
        }
    }
    parts.push(summary(errors.len()));
    parts.join("\n\n")
}

pub fn render_load_error(e: &LoadError, sources: &Sources) -> String {
    let (diag, module, pos) = match e {
        LoadError::Lex { module, error } => {
            let (d, p) = lex_diagnostic(error);
            (d, Some(module), Some(p))
        }
        LoadError::Parse { module, error } => {
            let (d, p) = parse_diagnostic(error);
            (d, Some(module), p)
        }
        other => (load_diagnostic(other), None, None),
    };
    match (module, pos) {
        (Some(m), Some(p)) => render(&place(diag, sources.path(m), p), sources.text(m).as_deref()),
        (Some(m), None) => {
            let mut d = diag;
            d.message = format!("{} (in {})", d.message, sources.path(m));
            render(&d, None)
        }
        _ => render(&diag, None),
    }
}

pub fn render_runtime(e: &RuntimeError) -> String {
    render(&Diagnostic::error(runtime_message(e)), None)
}

pub fn render_codegen(e: &CodegenError) -> String {
    let help = "`kairo run` executes the whole language without native compilation";
    let d = match e {
        CodegenError::UnsupportedType(t) => Diagnostic::error(format!(
            "native compilation does not support the type `{t}` yet"
        ))
        .with_help(help),
        CodegenError::UnsupportedFeature(f) => {
            Diagnostic::error(format!("native compilation does not support this yet: {f}"))
                .with_help(help)
        }
        CodegenError::UndefinedVariable(n) => Diagnostic::error(format!(
            "internal error: undefined variable `{n}` during code generation"
        )),
        CodegenError::UndefinedFunction(n) => Diagnostic::error(format!(
            "internal error: undefined function `{n}` during code generation"
        )),
        CodegenError::NoMainFunction => Diagnostic::error("the program has no `main` function")
            .with_help("add `fn main() { ... }`"),
    };
    render(&d, None)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn here() -> Sources {
        Sources::new(PathBuf::from("."))
    }

    #[test]
    fn explains_undefined_variable() {
        let text = render(
            &type_diagnostic(&TypeError::UndefinedVariable("total".to_string())),
            None,
        );
        assert!(text.starts_with("error: cannot find variable `total`"));
        assert!(text.contains("help: declare it first with `total := ...`"));
    }

    #[test]
    fn mismatch_mentions_expected_found_and_context() {
        let e = TypeError::Mismatch {
            expected: "Int".to_string(),
            found: "Float".to_string(),
            context: "return value".to_string(),
        };
        assert_eq!(
            render(&type_diagnostic(&e), None),
            "error: mismatched types in return value: expected Int, found Float"
        );
    }

    #[test]
    fn binary_operand_mismatch_reads_naturally() {
        let e = TypeError::Mismatch {
            expected: "matching operand types for `+`".to_string(),
            found: "Int and Float".to_string(),
            context: "binary `+`".to_string(),
        };
        let text = render(&type_diagnostic(&e), None);
        assert!(text.starts_with("error: cannot apply `+` to Int and Float"));
        assert!(text.contains("toFloat"));
    }

    #[test]
    fn overload_mismatch_lists_available_versions() {
        let e = TypeError::Mismatch {
            expected: "toInt(String) or toInt(Float)".to_string(),
            found: "Bool".to_string(),
            context: "call to `toInt`".to_string(),
        };
        let text = render(&type_diagnostic(&e), None);
        assert!(text.starts_with("error: no version of `toInt` accepts (Bool)"));
        assert!(text.contains("available: toInt(String) or toInt(Float)"));
    }

    #[test]
    fn argument_count_message_is_grammatical() {
        let e = TypeError::WrongArgCount {
            callee: "f".to_string(),
            expected: 1,
            found: 2,
        };
        assert_eq!(
            render(&type_diagnostic(&e), None),
            "error: `f` expects 1 argument but 2 were given"
        );
    }

    #[test]
    fn summary_counts_errors() {
        let errors = vec![
            TypeError::NoMainFunction,
            TypeError::UndefinedFunction("g".to_string()),
        ];
        assert!(render_type_errors(&errors, &here())
            .ends_with("error: aborting due to 2 previous errors"));
        assert!(render_type_errors(&errors[..1], &here())
            .ends_with("error: aborting due to 1 previous error"));
    }

    #[test]
    fn located_type_errors_unwrap_to_their_inner_message() {
        let inner = TypeError::UndefinedFunction("g".to_string());
        let located = TypeError::Located {
            file: "m".to_string(),
            line: 3,
            column: 5,
            error: Box::new(inner.clone()),
        };
        assert_eq!(
            render(&type_diagnostic(&located), None),
            render(&type_diagnostic(&inner), None)
        );
    }

    #[test]
    fn lex_errors_carry_positions() {
        let (d, pos) = lex_diagnostic(&LexError::UnrecognizedChar {
            ch: '@',
            line: 3,
            column: 7,
        });
        assert_eq!(d.message, "unexpected character `@`");
        assert_eq!(pos, (3, 7, Some(1)));
    }

    #[test]
    fn parse_errors_point_at_the_found_token() {
        let tokens = kairo_lexer::Lexer::new("fn main( {").tokenize().unwrap();
        let err = kairo_parser::Parser::new(tokens)
            .parse_program()
            .unwrap_err();
        let (d, pos) = parse_diagnostic(&err);
        assert!(d.message.starts_with("expected"));
        assert!(pos.is_some());
    }

    #[test]
    fn runtime_errors_read_naturally() {
        assert_eq!(
            render_runtime(&RuntimeError::DivisionByZero),
            "error: division by zero"
        );
        assert_eq!(
            render_runtime(&RuntimeError::IndexOutOfBounds(7)),
            "error: index out of bounds (index 7)"
        );
    }
}
