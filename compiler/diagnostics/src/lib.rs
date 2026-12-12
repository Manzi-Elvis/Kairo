//! Turns compiler errors into readable messages with a source snippet:
//!
//! ```text
//! error: mismatched types
//!  --> main.kairo:2:5
//!   |
//! 2 |     x := 1 + 2.5
//!   |     ^^^^^^^^^^^^ cannot apply `+` to Int and Float
//!   = help: convert one side with toFloat(...) or toInt(...)
//! ```
//!
//! This crate only formats. Each compiler stage builds the `Diagnostic`s.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Error,
    Warning,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Location {
    pub file: String,
    /// 1-based.
    pub line: usize,
    /// 1-based, counted in characters.
    pub column: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    pub severity: Severity,
    pub message: String,
    pub location: Option<Location>,
    /// Short text shown next to the underline.
    pub label: Option<String>,
    pub help: Option<String>,
    /// Underline this many characters instead of the rest of the line.
    pub len: Option<usize>,
}

impl Diagnostic {
    pub fn error(message: impl Into<String>) -> Self {
        Self::new(Severity::Error, message)
    }

    pub fn warning(message: impl Into<String>) -> Self {
        Self::new(Severity::Warning, message)
    }

    fn new(severity: Severity, message: impl Into<String>) -> Self {
        Self { severity, message: message.into(), location: None, label: None, help: None, len: None }
    }

    pub fn at(mut self, file: impl Into<String>, line: usize, column: usize) -> Self {
        self.location = Some(Location {
            file: file.into(),
            line,
            column,
        });
        self
    }

    pub fn with_label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }

    pub fn with_help(mut self, help: impl Into<String>) -> Self {
        self.help = Some(help.into());
        self
    }

    pub fn with_len(mut self, len: usize) -> Self {
        self.len = Some(len);
        self
    }
}

fn expand_tabs(s: &str) -> String {
    s.replace('\t', "    ")
}

/// Renders `d`. `source` is the text of `d.location.file`, when known.
/// The underline runs from the error's column to the end of its line.
pub fn render(d: &Diagnostic, source: Option<&str>) -> String {
    let prefix = match d.severity {
        Severity::Error => "error",
        Severity::Warning => "warning",
    };
    let mut out = format!("{prefix}: {}", d.message);

    let Some(loc) = &d.location else {
        if let Some(help) = &d.help {
            out.push_str(&format!("\n  = help: {help}"));
        }
        return out;
    };

    let width = loc.line.to_string().len();
    let pad = " ".repeat(width);
    out.push_str(&format!(
        "\n{pad}--> {}:{}:{}",
        loc.file, loc.line, loc.column
    ));

    let line_text = source.and_then(|s| s.lines().nth(loc.line.wrapping_sub(1)));
    match line_text {
        Some(text) => {
            let before: String = text.chars().take(loc.column.saturating_sub(1)).collect();
            let start = expand_tabs(&before).chars().count();
            let shown = expand_tabs(text);
            let shown = shown.trim_end();
            let rest = shown.chars().count().saturating_sub(start).max(1);
            let len = d.len.unwrap_or(rest).max(1);

            out.push_str(&format!("\n{pad} |"));
            out.push_str(&format!("\n{} | {}", loc.line, shown));
            out.push_str(&format!(
                "\n{pad} | {}{}",
                " ".repeat(start),
                "^".repeat(len)
            ));
            if let Some(label) = &d.label {
                out.push(' ');
                out.push_str(label);
            }
        }
        None => {
            if let Some(label) = &d.label {
                out.push_str(&format!("\n{pad} = note: {label}"));
            }
        }
    }

    if let Some(help) = &d.help {
        out.push_str(&format!("\n{pad} = help: {help}"));
    }
    out
}

/// Like `render`, reading the source text from `d.location.file` on disk.
pub fn render_from_disk(d: &Diagnostic) -> String {
    let source = d
        .location
        .as_ref()
        .and_then(|l| std::fs::read_to_string(&l.file).ok());
    render(d, source.as_deref())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(parts: &[&str]) -> String {
        parts.join("\n")
    }

    #[test]
    fn renders_snippet_with_caret_and_label() {
        let src = "fn main() {\n    x := 1 + 2.5\n}\n";
        let d = Diagnostic::error("mismatched types")
            .at("t.kairo", 2, 5)
            .with_label("cannot apply `+` to Int and Float");
        assert_eq!(
            render(&d, Some(src)),
            lines(&[
                "error: mismatched types",
                " --> t.kairo:2:5",
                "  |",
                "2 |     x := 1 + 2.5",
                "  |     ^^^^^^^^^^^^ cannot apply `+` to Int and Float",
            ])
        );
    }

    #[test]
    fn expands_tabs_in_snippet_and_caret_position() {
        let src = "fn main() {\n\tx := 1\n}\n";
        let d = Diagnostic::error("oops").at("t.kairo", 2, 2);
        assert_eq!(
            render(&d, Some(src)),
            lines(&[
                "error: oops",
                " --> t.kairo:2:2",
                "  |",
                "2 |     x := 1",
                "  |     ^^^^^^",
            ])
        );
    }

    #[test]
    fn without_source_falls_back_to_location_and_note() {
        let d = Diagnostic::error("boom")
            .at("t.kairo", 2, 5)
            .with_label("details");
        assert_eq!(
            render(&d, None),
            lines(&["error: boom", " --> t.kairo:2:5", "  = note: details"])
        );
    }

    #[test]
    fn without_location_prints_message_only() {
        assert_eq!(render(&Diagnostic::error("boom"), None), "error: boom");
        assert_eq!(
            render(&Diagnostic::error("boom").with_help("try again"), None),
            lines(&["error: boom", "  = help: try again"])
        );
    }

    #[test]
    fn aligns_gutter_for_two_digit_line_numbers() {
        let src = "a\n".repeat(9) + "x\n";
        let d = Diagnostic::error("bad").at("f.kairo", 10, 1);
        assert_eq!(
            render(&d, Some(&src)),
            lines(&[
                "error: bad",
                "  --> f.kairo:10:1",
                "   |",
                "10 | x",
                "   | ^"
            ])
        );
    }

    #[test]
    fn shows_label_and_help_lines() {
        let d = Diagnostic::error("bad")
            .at("f.kairo", 1, 1)
            .with_label("label here")
            .with_help("try this");
        assert_eq!(
            render(&d, Some("x\n")),
            lines(&[
                "error: bad",
                " --> f.kairo:1:1",
                "  |",
                "1 | x",
                "  | ^ label here",
                "  = help: try this",
            ])
        );
    }

    #[test]
    fn warning_prefix() {
        assert_eq!(
            render(&Diagnostic::warning("careful"), None),
            "warning: careful"
        );
    }

    #[test]
    fn out_of_range_line_has_no_snippet() {
        let d = Diagnostic::error("x").at("f", 99, 1);
        assert_eq!(
            render(&d, Some("a\nb\n")),
            lines(&["error: x", "  --> f:99:1"])
        );
    }

    #[test]
    fn explicit_length_limits_the_underline() {
        let d = Diagnostic::error("bad").at("f.kairo", 1, 3).with_len(2);
        assert_eq!(
            render(&d, Some("ab cdef\n")),
            lines(&["error: bad", " --> f.kairo:1:3", "  |", "1 | ab cdef", "  |   ^^"])
        );
    }
}
