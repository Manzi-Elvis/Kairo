use kairo_codegen::{generate, RUNTIME_C};
use kairo_hir::lower_program;
use kairo_interpreter::{Interpreter, RuntimeError};
use kairo_loader::{load_program, LoadError, ModuleSource};
use kairo_typecheck::TypeChecker;
use std::env;
use std::process::ExitCode;
mod report;

const VERSION: &str = env!("CARGO_PKG_VERSION");

const USAGE: &str = "USAGE:
    kairo <file.kairo> [args...]       run a program (shorthand for `kairo run`)
    kairo run <file.kairo> [args...]   run a program with the interpreter
    kairo check <file.kairo>           check a program for errors without running it
    kairo build <file.kairo>           compile to a native executable (needs clang)
    kairo --version                    print the version
    kairo --help                       print this help";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("run") => run_command(&args),
        Some("check") => check_command(&args),
        Some("build") => build_command(&args),
        Some("--version") | Some("-V") | Some("version") => {
            println!("kairo {VERSION}");
            ExitCode::SUCCESS
        }
        Some("--help") | Some("-h") | Some("help") => {
            println!("Kairo {VERSION}\n\n{USAGE}");
            ExitCode::SUCCESS
        }
        Some(path) if path.ends_with(".kairo") => {
            // `kairo file.kairo args...` is shorthand for `kairo run file.kairo args...`
            let mut shifted = vec![args[0].clone(), "run".to_string()];
            shifted.extend(args[1..].iter().cloned());
            run_command(&shifted)
        }
        Some(other) => {
            eprintln!("error: unknown command `{other}`\n\n{USAGE}");
            ExitCode::FAILURE
        }
        None => {
            eprintln!("Kairo {VERSION}\n\n{USAGE}");
            ExitCode::FAILURE
        }
    }
}

fn run_command(args: &[String]) -> ExitCode {
    let Some(path) = args.get(2) else {
        eprintln!("Usage: kairo run <file.kairo>");
        return ExitCode::FAILURE;
    };

    let ast_program = match compile(path) {
        Ok(p) => p,
        Err(msg) => {
            eprintln!("{msg}");
            return ExitCode::FAILURE;
        }
    };
    let program = lower_program(&ast_program);

    let mut sink = |s: &str| println!("{s}");
    let mut interpreter = Interpreter::new(&mut sink);
    interpreter.set_program_args(args.iter().skip(3).cloned().collect());

    match interpreter.run(&program) {
        Ok(()) => ExitCode::SUCCESS,
        Err(RuntimeError::Exit(code)) => ExitCode::from((code & 0xFF) as u8),
        Err(e) => {
            eprintln!("{}", report::render_runtime(&e));
            ExitCode::FAILURE
        }
    }
}

fn check_command(args: &[String]) -> ExitCode {
    let Some(path) = args.get(2) else {
        eprintln!("Usage: kairo check <file.kairo>");
        return ExitCode::FAILURE;
    };

    match compile(path) {
        Ok(_) => {
            println!("ok: no errors found");
            ExitCode::SUCCESS
        }
        Err(msg) => {
            eprintln!("{msg}");
            ExitCode::FAILURE
        }
    }
}

fn build_command(args: &[String]) -> ExitCode {
    let Some(path) = args.get(2) else {
        eprintln!("Usage: kairo build <file.kairo>");
        return ExitCode::FAILURE;
    };

    let ast_program = match compile(path) {
        Ok(p) => p,
        Err(msg) => {
            eprintln!("{msg}");
            return ExitCode::FAILURE;
        }
    };
    let hir_program = lower_program(&ast_program);

    let ir = match generate(&hir_program) {
        Ok(ir) => ir,
        Err(e) => {
            eprintln!("{}", report::render_codegen(&e));
            return ExitCode::FAILURE;
        }
    };

    let path_buf = std::path::Path::new(path);
    let ll_path = path_buf.with_extension("ll");
    let mut exe_path = path_buf.with_extension(std::env::consts::EXE_EXTENSION);
    if exe_path == path_buf {
        exe_path = path_buf.with_extension("out");
    }

    if let Err(e) = std::fs::write(&ll_path, &ir) {
        eprintln!("error: could not write `{}`: {e}", ll_path.display());
        return ExitCode::FAILURE;
    }

    let runtime_path =
        std::env::temp_dir().join(format!("kairo_runtime_{}.c", std::process::id()));
    if let Err(e) = std::fs::write(&runtime_path, RUNTIME_C) {
        eprintln!("error: could not write `{}`: {e}", runtime_path.display());
        return ExitCode::FAILURE;
    }

    let mut clang = std::process::Command::new("clang");
    clang.arg(&ll_path).arg(&runtime_path).arg("-o").arg(&exe_path);
    if !cfg!(windows) {
        clang.arg("-lm");
    }
    let status = clang.status();
    let _ = std::fs::remove_file(&runtime_path);

    match status {
        Ok(s) if s.success() => {
            println!("built {}", exe_path.display());
            ExitCode::SUCCESS
        }
        Ok(s) => {
            eprintln!("error: clang failed ({s})");
            ExitCode::FAILURE
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            eprintln!("error: `kairo build` needs clang, but it was not found on your PATH");
            eprintln!("  = help: install it with {}", clang_install_hint());
            eprintln!("  = help: `kairo run` works without clang");
            ExitCode::FAILURE
        }
        Err(e) => {
            eprintln!("error: could not run clang: {e}");
            ExitCode::FAILURE
        }
    }
}

fn clang_install_hint() -> &'static str {
    if cfg!(windows) {
        "`winget install LLVM.LLVM` (then restart your terminal)"
    } else if cfg!(target_os = "macos") {
        "`xcode-select --install`"
    } else {
        "your package manager, for example `sudo apt install clang`"
    }
}

struct FsModuleSource {
    dir: std::path::PathBuf,
}

impl ModuleSource for FsModuleSource {
    fn read_module(&self, name: &str) -> Result<String, LoadError> {
        let path = self.dir.join(format!("{name}.kairo"));
        std::fs::read_to_string(&path)
            .map_err(|e| LoadError::Io(format!("{}: {}", path.display(), e)))
    }
}

fn compile(path: &str) -> Result<kairo_ast::Program, String> {
    let path_buf = std::path::Path::new(path);

    let dir = path_buf
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| std::path::Path::new("."))
        .to_path_buf();

    let entry_name = path_buf
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("main")
        .to_string();

    // Keep source files available for diagnostic rendering.
    let sources = report::Sources::new(dir.clone());

    let source = FsModuleSource { dir };

    // Load the program.
    let program =
        load_program(&entry_name, &source).map_err(|e| report::render_load_error(&e, &sources))?;

    // Type-check the program.
    TypeChecker::new()
        .check_program(&program)
        .map_err(|errors| report::render_type_errors(&errors, &sources))?;

    Ok(program)
}

#[cfg(test)]
mod cli_tests {
    use super::*;

    #[test]
    fn usage_lists_the_commands() {
        for word in ["kairo run", "kairo check", "kairo build", "--version"] {
            assert!(USAGE.contains(word), "usage is missing {word}");
        }
    }
}