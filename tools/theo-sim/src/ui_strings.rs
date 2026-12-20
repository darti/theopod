//! Finds interface strings that bypass `Tr` (t-415).
//!
//! Every user-visible literal in `ui/` goes through `Tr.pick(fr, en)` or
//! `Tr.plural(...)`. The scanner is hand-written: it walks the source once
//! (UTF-8 safe), skips comments, and reports each literal that holds a letter
//! outside the places where text stays as written: `Tr` arguments, imports,
//! `@image-url(...)`, `font-family:`, `component Charset`, hardware key names,
//! keyboard caps and lines ending with `// i18n-ignore`.

use std::path::{Path, PathBuf};

use snafu::{Backtrace, ResultExt, Snafu};

/// Marker that exempts a line (language names, the welcome header).
const IGNORE_MARKER: &str = "// i18n-ignore";

/// Files not scanned: the translation tables themselves and the developer
/// ink collector, which is not translated.
const SKIPPED_FILES: [&str; 2] = ["tr.slint", "ink_collect.slint"];

/// Files where a one-character literal is a key cap.
const KEY_CAP_FILES: [&str; 2] = ["keyboard.slint", "key_cap.slint"];

/// Hardware key names printed on the board.
const KEY_NAMES: [&str; 2] = ["BOOT", "PWR"];

/// The file whose presence proves `scan` was pointed at the UI directory.
const CONTRACT_FILE: &str = "pod.slint";

/// What is wrong with a literal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViolationKind {
    /// Text with a letter outside `Tr`.
    Untranslated,
    /// `""` as a direct `Tr.pick`/`Tr.plural` argument.
    EmptyTranslation,
    /// The literal is still open at the end of the input.
    Unterminated,
}

/// One offending literal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Violation {
    /// 1-based line where the literal starts.
    pub line: usize,
    /// The literal's text (template expressions left out).
    pub literal: String,
    pub kind: ViolationKind,
}

/// Why a scan failed.
#[derive(Debug, Snafu)]
#[snafu(visibility(pub))]
pub enum ScanError {
    /// A directory or file could not be read.
    #[snafu(display("cannot read {}", path.display()))]
    Io {
        path: PathBuf,
        source: std::io::Error,
        backtrace: Backtrace,
    },
    /// `pod.slint` was not visited: the path is probably not the UI directory.
    #[snafu(display("no {CONTRACT_FILE} under {}", dir.display()))]
    ContractMissing { dir: PathBuf, backtrace: Backtrace },
}

/// What an open parenthesis belongs to.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Paren {
    Tr,
    Image,
    Other,
}

struct Scanner<'a> {
    chars: Vec<char>,
    pos: usize,
    line: usize,
    key_cap_file: bool,
    ignored_lines: Vec<usize>,
    parens: Vec<Paren>,
    braces: usize,
    last_word: String,
    /// The current top-level statement began with `import` or `export`.
    import_statement: bool,
    in_import: bool,
    in_font_family: bool,
    charset_pending: bool,
    charset_depth: Option<usize>,
    found: &'a mut Vec<Violation>,
}

/// Violations of `source`, read as the file `file` (only its name matters).
#[must_use]
pub fn violations(file: &str, source: &str) -> Vec<Violation> {
    let name = Path::new(file)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(file);
    let ignored_lines = source
        .lines()
        .enumerate()
        .filter(|(_, text)| text.trim_end().ends_with(IGNORE_MARKER))
        .map(|(index, _)| index + 1)
        .collect();
    let mut found = Vec::new();
    let mut scanner = Scanner {
        chars: source.chars().collect(),
        pos: 0,
        line: 1,
        key_cap_file: KEY_CAP_FILES.contains(&name),
        ignored_lines,
        parens: Vec::new(),
        braces: 0,
        last_word: String::new(),
        import_statement: false,
        in_import: false,
        in_font_family: false,
        charset_pending: false,
        charset_depth: None,
        found: &mut found,
    };
    scanner.code(false);
    found
}

/// Violations of every `.slint` file under `dir`, in path order, except the
/// skipped ones.
///
/// # Errors
///
/// Fails if something cannot be read, or if `dir` holds no `pod.slint`.
pub fn scan(dir: &Path) -> Result<Vec<(PathBuf, Violation)>, ScanError> {
    let mut files = Vec::new();
    collect(dir, &mut files)?;
    files.sort();
    let mut contract = false;
    let mut found = Vec::new();
    for path in files {
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("");
        if name == CONTRACT_FILE {
            contract = true;
        }
        if SKIPPED_FILES.contains(&name) {
            continue;
        }
        let source = std::fs::read_to_string(&path).context(IoSnafu { path: &path })?;
        for violation in violations(name, &source) {
            found.push((path.clone(), violation));
        }
    }
    if !contract {
        return ContractMissingSnafu { dir }.fail();
    }
    Ok(found)
}

fn collect(dir: &Path, files: &mut Vec<PathBuf>) -> Result<(), ScanError> {
    let entries = std::fs::read_dir(dir).context(IoSnafu { path: dir })?;
    for entry in entries {
        let path = entry.context(IoSnafu { path: dir })?.path();
        if path.is_dir() {
            collect(&path, files)?;
        } else if path.extension().is_some_and(|ext| ext == "slint") {
            files.push(path);
        }
    }
    Ok(())
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | '@')
}

impl Scanner<'_> {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn bump(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.pos += 1;
        if c == '\n' {
            self.line += 1;
        }
        Some(c)
    }

    /// Reads code until the end of input or, in a template expression, the
    /// `}` that closes it (left unread).
    fn code(&mut self, in_template: bool) {
        let base = self.braces;
        while let Some(c) = self.peek() {
            if in_template && c == '}' && self.braces == base {
                return;
            }
            match c {
                '"' => {
                    self.bump();
                    self.literal();
                }
                '/' if self.chars.get(self.pos + 1) == Some(&'/') => {
                    while self.peek().is_some_and(|c| c != '\n') {
                        self.bump();
                    }
                }
                '/' if self.chars.get(self.pos + 1) == Some(&'*') => self.block_comment(),
                '(' => {
                    self.bump();
                    let paren = match self.last_word.as_str() {
                        "Tr.pick" | "Tr.plural" => Paren::Tr,
                        "@image-url" => Paren::Image,
                        _ => Paren::Other,
                    };
                    self.parens.push(paren);
                    self.last_word.clear();
                }
                ')' => {
                    self.bump();
                    self.parens.pop();
                    self.last_word.clear();
                }
                '{' => {
                    self.bump();
                    self.braces += 1;
                    if self.charset_pending {
                        self.charset_pending = false;
                        self.charset_depth = Some(self.braces);
                    }
                    self.last_word.clear();
                }
                '}' => {
                    self.bump();
                    if self.charset_depth == Some(self.braces) {
                        self.charset_depth = None;
                    }
                    self.braces = self.braces.saturating_sub(1);
                    self.last_word.clear();
                }
                ':' => {
                    self.bump();
                    self.in_font_family = matches!(
                        self.last_word.as_str(),
                        "font-family" | "default-font-family"
                    );
                    self.last_word.clear();
                }
                ';' => {
                    self.bump();
                    self.import_statement = false;
                    self.in_import = false;
                    self.in_font_family = false;
                    self.last_word.clear();
                }
                c if is_word_char(c) => self.word(),
                c if c.is_whitespace() => {
                    self.bump();
                }
                _ => {
                    self.bump();
                    self.last_word.clear();
                }
            }
        }
    }

    fn block_comment(&mut self) {
        self.bump();
        self.bump();
        while let Some(c) = self.bump() {
            if c == '*' && self.peek() == Some('/') {
                self.bump();
                return;
            }
        }
    }

    fn word(&mut self) {
        let mut word = String::new();
        while let Some(c) = self.peek().filter(|c| is_word_char(*c)) {
            word.push(c);
            self.bump();
        }
        // `import { A } from "x"` and `export { A } from "x"`: a path. Only
        // at the top level, and `from` only in such a statement: a parameter
        // named `from` must not hide the literals after it.
        if self.braces == 0 {
            match word.as_str() {
                "import" => {
                    self.import_statement = true;
                    self.in_import = true;
                }
                "export" => self.import_statement = true,
                "component" | "global" | "struct" | "enum" => self.import_statement = false,
                "from" if self.import_statement => self.in_import = true,
                _ => {}
            }
        }
        if word == "Charset" && self.last_word == "component" {
            self.charset_pending = true;
        }
        self.last_word = word;
    }

    /// Reads a literal whose opening quote is consumed.
    fn literal(&mut self) {
        let start = self.line;
        let mut text = String::new();
        let mut templated = false;
        loop {
            match self.bump() {
                None => {
                    self.report(start, text, ViolationKind::Unterminated);
                    return;
                }
                Some('"') => break,
                Some('\\') => match self.bump() {
                    Some('{') => {
                        templated = true;
                        self.code(true);
                        if self.peek() == Some('}') {
                            self.bump();
                        }
                    }
                    Some('u') => {
                        while self.peek().is_some_and(|c| c != '"') && self.bump() != Some('}') {}
                    }
                    Some(c @ ('"' | '\\')) => text.push(c),
                    Some('n') => text.push('\n'),
                    _ => {}
                },
                Some(c) => text.push(c),
            }
        }
        self.judge(start, text, templated);
    }

    fn judge(&mut self, line: usize, text: String, templated: bool) {
        if self.parens.contains(&Paren::Tr) {
            let direct = self.parens.last() == Some(&Paren::Tr);
            if direct && text.is_empty() && !templated {
                self.report(line, text, ViolationKind::EmptyTranslation);
            }
            return;
        }
        let exempt = self.in_import
            || self.in_font_family
            || self.charset_depth.is_some()
            || self.parens.contains(&Paren::Image)
            || self.ignored_lines.contains(&line)
            || !text.chars().any(char::is_alphabetic)
            || KEY_NAMES.contains(&text.as_str())
            || (self.key_cap_file && text.chars().count() == 1);
        if !exempt {
            self.report(line, text, ViolationKind::Untranslated);
        }
    }

    fn report(&mut self, line: usize, literal: String, kind: ViolationKind) {
        self.found.push(Violation {
            line,
            literal,
            kind,
        });
    }
}

#[cfg(test)]
#[path = "ui_strings_tests.rs"]
mod ui_strings_tests;
