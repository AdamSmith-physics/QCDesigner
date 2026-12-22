//! A tokeniser shared by the OpenQASM and Qiskit readers.

use super::ImportError;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Word,
    Number,
    Str,
    Punct,
    /// The end of a logical line (Python only).
    Newline,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Token {
    pub kind: Kind,
    /// The token's text; a string's text is its contents.
    pub text: String,
    pub line: usize,
    /// Indentation of the logical line the token is on (Python only).
    pub indent: usize,
}

impl Token {
    pub fn is(&self, punct: &str) -> bool {
        self.kind == Kind::Punct && self.text == punct
    }

    pub fn is_word(&self, word: &str) -> bool {
        self.kind == Kind::Word && self.text == word
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Language {
    Qasm,
    Python,
}

const PAIRS: [&str; 15] = ["->", "==", "!=", "<=", ">=", "**", "//", "++", "+=", "-=", "*=", "/=", ":=", "&&", "||"];

/// Split `source` into tokens. Comments are dropped. In Python, a `Newline`
/// ends each logical line: not inside brackets and not after a backslash.
pub(super) fn lex(source: &str, language: Language) -> Result<Vec<Token>, ImportError> {
    let python = language == Language::Python;
    let chars: Vec<char> = source.chars().collect();
    let at = |i: usize| chars.get(i).copied();
    let mut tokens: Vec<Token> = Vec::new();
    let mut i = 0;
    let mut line = 1;
    // The brackets that are open, each with its line.
    let mut open: Vec<(char, usize)> = Vec::new();
    let mut indent = 0;
    // No token yet on this logical line: leading spaces count as indentation.
    let mut start = true;
    while let Some(c) = at(i) {
        if c == '\n' {
            if python && open.is_empty() && !start {
                tokens.push(Token { kind: Kind::Newline, text: String::new(), line, indent });
                start = true;
            }
            if start {
                indent = 0;
            }
            line += 1;
            i += 1;
            continue;
        }
        if c.is_whitespace() {
            if start {
                indent = if c == '\t' { (indent / 8 + 1) * 8 } else { indent + 1 };
            }
            i += 1;
            continue;
        }
        if python && start && open.is_empty() && (c == '%' || c == '!') {
            let rest: String = chars[i..].iter().take_while(|&&c| c != '\n').collect();
            // `%time` runs what follows once, so it is read as written.
            if rest.split_whitespace().next() == Some("%time") {
                i += "%time".len();
                while matches!(at(i), Some(' ' | '\t')) {
                    i += 1;
                }
                continue;
            }
            if !is_harmless_magic(&rest) {
                let name = short(rest.split_whitespace().next().unwrap_or_default());
                return Err(ImportError::at(line, format!("The notebook line \"{name}\" is not supported.")));
            }
        }
        if python && c == '#' || python && start && open.is_empty() && (c == '%' || c == '!') {
            // A comment, or a notebook magic or shell line.
            while at(i).is_some_and(|c| c != '\n') {
                i += 1;
            }
            continue;
        }
        if python && c == '\\' && matches!(at(i + 1), Some('\n' | '\r')) {
            i += if at(i + 1) == Some('\r') && at(i + 2) == Some('\n') { 3 } else { 2 };
            line += 1;
            continue;
        }
        if !python && c == '/' && at(i + 1) == Some('/') {
            while at(i).is_some_and(|c| c != '\n') {
                i += 1;
            }
            continue;
        }
        if !python && c == '/' && at(i + 1) == Some('*') {
            let opened = line;
            i += 2;
            loop {
                match at(i) {
                    None => return Err(ImportError::at(opened, "This comment is never closed.")),
                    Some('*') if at(i + 1) == Some('/') => break,
                    Some(c) => line += usize::from(c == '\n'),
                }
                i += 1;
            }
            i += 2;
            continue;
        }
        start = false;
        let first_line = line;
        let mut text = String::new();
        let kind;
        // A Python string prefix such as r"..", f".." or rb"..".
        let prefix = if python {
            (0..3).find(|&n| {
                matches!(at(i + n), Some('"' | '\''))
                    && (0..n).all(|k| at(i + k).is_some_and(|c| "rRbBuUfF".contains(c)))
            })
        } else {
            matches!(c, '"' | '\'').then_some(0)
        };
        if let Some(prefix) = prefix {
            i += prefix;
            let quote = chars[i];
            let triple = python && at(i + 1) == Some(quote) && at(i + 2) == Some(quote);
            i += if triple { 3 } else { 1 };
            loop {
                match at(i) {
                    None => return Err(ImportError::at(first_line, "This string is never closed.")),
                    Some('\n') if !triple => {
                        return Err(ImportError::at(first_line, "This string is never closed."));
                    }
                    Some(c) if c == quote && (!triple || at(i + 1) == Some(quote) && at(i + 2) == Some(quote)) => {
                        i += if triple { 3 } else { 1 };
                        break;
                    }
                    Some('\\') => {
                        text.push('\\');
                        if let Some(next) = at(i + 1) {
                            text.push(next);
                            line += usize::from(next == '\n');
                        }
                        i += 2;
                    }
                    Some(c) => {
                        line += usize::from(c == '\n');
                        text.push(c);
                        i += 1;
                    }
                }
            }
            kind = Kind::Str;
        } else if c.is_alphabetic() || c == '_' {
            while let Some(c) = at(i).filter(|&c| c.is_alphanumeric() || c == '_') {
                text.push(c);
                i += 1;
            }
            kind = Kind::Word;
        } else if c.is_ascii_digit() || c == '.' && at(i + 1).is_some_and(|c| c.is_ascii_digit()) {
            while let Some(c) = at(i) {
                let exponent_sign = matches!(c, '+' | '-')
                    && text.ends_with(['e', 'E'])
                    && !text.starts_with("0x")
                    && at(i + 1).is_some_and(|c| c.is_ascii_digit());
                if !(c.is_alphanumeric() || c == '.' || c == '_' || exponent_sign) {
                    break;
                }
                text.push(c);
                i += 1;
            }
            kind = Kind::Number;
        } else {
            let pair = at(i + 1).map(|next| [c, next].iter().collect::<String>());
            match pair.filter(|pair| PAIRS.contains(&pair.as_str())) {
                Some(pair) => {
                    text = pair;
                    i += 2;
                }
                None => {
                    text.push(c);
                    i += 1;
                }
            }
            match text.as_str() {
                "(" | "[" | "{" => open.push((c, line)),
                ")" | "]" | "}" => {
                    let opener = match c {
                        ')' => '(',
                        ']' => '[',
                        _ => '{',
                    };
                    if open.pop().is_none_or(|(found, _)| found != opener) {
                        return Err(ImportError::at(line, format!("\"{text}\" has no matching opening bracket.")));
                    }
                }
                _ => {}
            }
            kind = Kind::Punct;
        }
        tokens.push(Token { kind, text, line: first_line, indent });
    }
    if let Some(&(bracket, line)) = open.last() {
        return Err(ImportError::at(line, format!("This \"{bracket}\" is never closed.")));
    }
    if python && !start {
        tokens.push(Token { kind: Kind::Newline, text: String::new(), line, indent });
    }
    Ok(tokens)
}

/// Whether a notebook magic or shell line cannot touch the circuit.
fn is_harmless_magic(line: &str) -> bool {
    let name = line.split_whitespace().next().unwrap_or_default();
    // IPython runs what is between braces, and `%config` its value.
    let runs = line.contains('{') || name == "%config" && line.contains('(');
    match name {
        "%%time" | "%%capture" => line.trim() == name,
        "%matplotlib" | "%config" | "%load_ext" | "%pip" | "%conda" => !runs,
        _ => name.starts_with('!') && !runs,
    }
}

/// A string from the source, shortened for use in a message.
pub(super) fn short(text: &str) -> String {
    let mut out: String = text.chars().take(40).collect();
    if out.len() < text.len() {
        out.push('…');
    }
    out
}

/// Longest angle expression kept as label text.
const MAX_ANGLE_CHARS: usize = 100;

/// The source's angle expression as label text, in the spelling the Qiskit
/// exporter reads back: `np.pi` and `math.pi` become `pi`, `**` becomes `^`.
pub(super) fn angle_text(tokens: &[Token], line: usize) -> Result<String, ImportError> {
    let bad = || ImportError::at(line, "This angle is not a plain expression.");
    let mut out = String::new();
    let mut word_before = false;
    let mut i = 0;
    while let Some(token) = tokens.get(i) {
        let module = ["np", "numpy", "math"].iter().any(|name| token.is_word(name));
        if module && tokens.get(i + 1).is_some_and(|next| next.is(".")) {
            i += 2;
            continue;
        }
        let word = match token.kind {
            Kind::Word | Kind::Number => true,
            Kind::Punct if ["+", "-", "*", "/", "**", "^", "(", ")", ".", ","].contains(&token.text.as_str()) => false,
            _ => return Err(bad()),
        };
        if word && word_before {
            out.push(' ');
        }
        out.push_str(if token.is("**") { "^" } else { &token.text });
        word_before = word;
        if out.len() > MAX_ANGLE_CHARS {
            return Err(ImportError::at(line, "This angle expression is too long."));
        }
        i += 1;
    }
    if out.is_empty() {
        return Err(bad());
    }
    Ok(out)
}
