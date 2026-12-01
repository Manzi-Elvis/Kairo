//! Turns the compiler's error values into readable messages.

use kairo_codegen::CodegenError;
use kairo_diagnostics::{render, Diagnostic};
use kairo_interpreter::RuntimeError;
use kairo_loader::LoadError;
use kairo_typecheck::TypeError;

fn count(n: usize, word: &str) -> String {
    if n == 1 {
        format!("{n} {word}")
    } else {
        format!("{n} {word}s")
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
        Mismatch { expected, found, context } => Diagnostic::error(format!(
            "mismatched types in {context}: expected {expected}, found {found}"
        )),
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
    }
}

pub fn load_diagnostic(e: &LoadError) -> Diagnostic {
    use LoadError::*;
    match e {
        Io(msg) => Diagnostic::error(format!("could not read a source file: {msg}")),
        Lex(detail) => Diagnostic::error(format!("invalid token: {detail}")),
        Parse(detail) => Diagnostic::error(format!("syntax error: {detail}")),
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
        RuntimeError::WrongArgCount { callee, expected, found } => format!(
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

pub fn render_type_errors(errors: &[TypeError]) -> String {
    let mut parts: Vec<String> =
        errors.iter().map(|e| render(&type_diagnostic(e), None)).collect();
    parts.push(summary(errors.len()));
    parts.join("\n\n")
}

pub fn render_load_error(e: &LoadError) -> String {
    render(&load_diagnostic(e), None)
}

pub fn render_runtime(e: &RuntimeError) -> String {
    render(&Diagnostic::error(runtime_message(e)), None)
}

pub fn render_codegen(e: &CodegenError) -> String {
    let help = "`kairo run` executes the whole language without native compilation";
    let d = match e {
        CodegenError::UnsupportedType(t) => {
            Diagnostic::error(format!("native compilation does not support the type `{t}` yet"))
                .with_help(help)
        }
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
            context: "binary `+`".to_string(),
        };
        assert_eq!(
            render(&type_diagnostic(&e), None),
            "error: mismatched types in binary `+`: expected Int, found Float"
        );
    }

    #[test]
    fn argument_count_message_is_grammatical() {
        let e = TypeError::WrongArgCount { callee: "f".to_string(), expected: 1, found: 2 };
        assert_eq!(
            render(&type_diagnostic(&e), None),
            "error: `f` expects 1 argument but 2 were given"
        );
    }

    #[test]
    fn summary_counts_errors() {
        let errors =
            vec![TypeError::NoMainFunction, TypeError::UndefinedFunction("g".to_string())];
        assert!(render_type_errors(&errors).ends_with("error: aborting due to 2 previous errors"));
        assert!(render_type_errors(&errors[..1]).ends_with("error: aborting due to 1 previous error"));
    }

    #[test]
    fn runtime_errors_read_naturally() {
        assert_eq!(render_runtime(&RuntimeError::DivisionByZero), "error: division by zero");
        assert_eq!(
            render_runtime(&RuntimeError::IndexOutOfBounds(7)),
            "error: index out of bounds (index 7)"
        );
    }
}