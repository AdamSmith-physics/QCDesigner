//! Read a straight-line Qiskit script as text. **Nothing is executed.**
//!
//! The reader understands one `QuantumCircuit`, its registers, simple variable
//! assignments, the gate methods and `with qc.if_test(..)`. Imports, comments
//! and statements that only read the circuit are skipped. What it may do with
//! the circuit is listed; anything else is refused with its line.

use std::collections::{HashMap, HashSet};

use super::{
    ImportError, MAX_GATES, Notes,
    builder::{Barrier, Condition, GateOp, Op, Program, push_barrier, too_many_gates, too_many_wires},
    gates,
    lex::{Kind, Language, Token, angle_text, lex, short},
};
use crate::{models::CircuitDocument, qiskit_export::parse_angle, utils::GateType};

/// Most classical bits a script may declare.
const MAX_BITS: usize = 1_000;

/// Longest and most deeply nested integer expression evaluated.
const MAX_EXPRESSION_TOKENS: usize = 100;
const MAX_EXPRESSION_DEPTH: usize = 20;
/// Longest angle built from variables, before spacing.
const MAX_EXPRESSION_CHARS: usize = 100;

/// Added to refusals of constructs a static reader cannot follow.
const HINT: &str = "Run `qiskit.qasm3.dumps(qc)` and import its output instead.";

/// Circuit attributes and methods that leave it unchanged.
const READ_ONLY: &[&str] = &[
    "draw", "depth", "size", "width", "count_ops", "num_qubits", "num_clbits", "num_nonlocal_gates", "qubits",
    "clbits", "name", "copy", "decompose", "inverse", "to_gate", "to_instruction", "find_bit", "parameters",
    "num_parameters", "assign_parameters", "reverse_bits", "global_phase", "layout", "metadata", "control", "power",
    "qasm",
];

/// Of those, the ones that return another circuit.
const PRODUCERS: &[&str] = &["copy", "decompose", "inverse", "assign_parameters", "reverse_bits", "control", "power"];

/// Simulator instructions, which add nothing to the circuit's gates.
const SIMULATOR: &[&str] = &["save_statevector", "save_unitary", "save_density_matrix"];

/// Functions that may be given the circuit without changing it.
const READERS: &[&str] = &[
    "print", "display", "transpile", "Statevector", "Operator", "DensityMatrix", "from_instruction", "from_circuit",
    "run", "circuit_drawer", "dumps", "dump", "len", "str", "repr", "execute", "get_counts", "get_statevector",
    "get_unitary", "get_memory", "evolve", "circuit_to_dag",
];

/// Methods, besides the gates, that add to a circuit.
const BUILDERS: &[&str] = &[
    "measure", "measure_all", "measure_active", "reset", "barrier", "append", "compose", "initialize", "unitary",
    "add_register", "add_bits", "remove_final_measurements", "if_test", "c_if", "delay", "store",
];

/// Functions whose call may be kept as part of an angle.
const FUNCTIONS: &[&str] = &[
    "sqrt", "arccos", "arcsin", "arctan", "acos", "asin", "atan", "cos", "sin", "tan", "exp", "log", "log2",
    "deg2rad", "radians",
];

/// What a variable holds, as far as reading the script can tell.
#[derive(Clone, Debug)]
enum Binding {
    Integer(i64),
    /// An expression, already bracketed where it needs to be.
    Expression(String, Vec<String>),
    /// A parameter with no value, as its label.
    Symbol(String),
    /// A list of numbers or angles that nothing has changed since.
    List(Vec<Binding>),
    /// Something this reader cannot work out.
    Unknown,
}

#[derive(Clone, Copy)]
struct Register {
    offset: usize,
    size: usize,
}

/// A register that has been created but perhaps not yet added to the circuit.
#[derive(Clone, Copy)]
struct Declared {
    quantum: bool,
    size: usize,
    offset: Option<usize>,
}

#[derive(Default)]
struct Script {
    circuit: Option<String>,
    registers: HashMap<String, Declared>,
    variables: HashMap<String, Binding>,
    /// Names of other circuits made from this one.
    derived: HashSet<String>,
    /// Each parameter label and the parameter it stands for.
    parameters: HashMap<String, String>,
    qubits: usize,
    bits: usize,
    ops: Vec<Op>,
    barriers: Vec<Barrier>,
}

fn refused(line: usize, what: &str) -> ImportError {
    ImportError::at(line, format!("{what} is not supported. {HINT}"))
}

/// Split at the commas that are not inside brackets. A trailing comma is dropped.
fn arguments(tokens: &[Token]) -> Vec<&[Token]> {
    let mut parts = Vec::new();
    let mut depth = 0usize;
    let mut start = 0;
    for (index, token) in tokens.iter().enumerate() {
        match token.text.as_str() {
            "(" | "[" | "{" if token.kind == Kind::Punct => depth += 1,
            ")" | "]" | "}" if token.kind == Kind::Punct => depth = depth.saturating_sub(1),
            "," if token.kind == Kind::Punct && depth == 0 => {
                parts.push(&tokens[start..index]);
                start = index + 1;
            }
            _ => {}
        }
    }
    if start < tokens.len() {
        parts.push(&tokens[start..]);
    }
    parts
}

/// Index of the bracket that closes the one at `open`.
fn closing(tokens: &[Token], open: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (index, token) in tokens.iter().enumerate().skip(open) {
        if token.is("(") || token.is("[") || token.is("{") {
            depth += 1;
        } else if token.is(")") || token.is("]") || token.is("}") {
            depth = depth.checked_sub(1)?;
            if depth == 0 {
                return Some(index);
            }
        }
    }
    None
}

/// `name(..)` covering all of `tokens`, with any module prefix.
fn whole_call(tokens: &[Token]) -> Option<(&str, &[Token])> {
    let mut at = 0;
    while tokens.get(at + 1).is_some_and(|token| token.is(".")) {
        at += 2;
    }
    let name = tokens.get(at).filter(|token| token.kind == Kind::Word)?;
    tokens.get(at + 1).filter(|token| token.is("("))?;
    let end = closing(tokens, at + 1)?;
    (end + 1 == tokens.len()).then(|| (name.text.as_str(), &tokens[at + 2..end]))
}

/// The logical lines of a script, each split at its `;`s.
fn logical_lines(tokens: &[Token]) -> Vec<Vec<&[Token]>> {
    let mut lines = Vec::new();
    let mut statements: Vec<&[Token]> = Vec::new();
    let mut depth = 0usize;
    let mut start = 0;
    for (index, token) in tokens.iter().enumerate() {
        if token.is("(") || token.is("[") || token.is("{") {
            depth += 1;
        } else if token.is(")") || token.is("]") || token.is("}") {
            depth = depth.saturating_sub(1);
        }
        let ends_line = token.kind == Kind::Newline;
        if ends_line || depth == 0 && token.is(";") {
            if index > start {
                statements.push(&tokens[start..index]);
            }
            start = index + 1;
        }
        if ends_line && !statements.is_empty() {
            lines.push(std::mem::take(&mut statements));
        }
    }
    if tokens.len() > start {
        statements.push(&tokens[start..]);
    }
    if !statements.is_empty() {
        lines.push(statements);
    }
    lines
}

pub(super) fn parse(source: &str, notes: &mut Notes) -> Result<Program, ImportError> {
    let tokens = lex(source, Language::Python)?;
    let lines = logical_lines(&tokens);
    let mut script = Script::default();
    let base = lines.first().and_then(|line| line.first()?.first()).map_or(0, |token| token.indent);
    let mut at = 0;
    while let Some(line) = lines.get(at) {
        at += 1;
        let Some((&statement, others)) = line.split_first() else { continue };
        let Some(first) = statement.first() else { continue };
        if first.indent != base {
            return Err(refused(first.line, "Indented code outside \"with ... if_test\""));
        }
        if first.is_word("with") {
            let (condition, body) = script.if_test(statement, notes)?;
            if !body.is_empty() {
                // Everything after the colon on this line is inside the block.
                for part in std::iter::once(body).chain(others.iter().copied()) {
                    script.simple(part, Some(condition), notes)?;
                }
            } else if let Some(token) = others.first().and_then(|part| part.first()) {
                return Err(refused(token.line, "A \";\" right after \"with ...:\""));
            } else {
                while let Some(inner) = lines.get(at) {
                    let indented = inner.first().and_then(|part| part.first()).is_some_and(|token| token.indent > base);
                    if !indented {
                        break;
                    }
                    for &part in inner {
                        if let Some(token) = part.first().filter(|token| token.is_word("with")) {
                            return Err(refused(token.line, "A nested \"with\" block"));
                        }
                        script.simple(part, Some(condition), notes)?;
                    }
                    at += 1;
                }
            }
            continue;
        }
        for &part in line {
            script.simple(part, None, notes)?;
        }
    }
    let Some(circuit) = &script.circuit else {
        return Err(ImportError::general("No \"QuantumCircuit(...)\" was found in this script."));
    };
    // Skipped magic and shell lines are not read, so must not name the circuit.
    let magic = source.lines().position(|line| {
        let line = line.trim_start();
        let skipped = line.starts_with(['%', '!']) && line.split_whitespace().next() != Some("%time");
        skipped && line.split(|c: char| !c.is_alphanumeric() && c != '_').any(|word| word == circuit)
    });
    if let Some(line) = magic {
        return Err(refused(line + 1, "A notebook magic that uses the circuit"));
    }
    Ok(Program { qubits: script.qubits, bits: script.bits, ops: script.ops, barriers: script.barriers })
}

/// Whether the call opening at `open` has exactly one argument, not unpacked.
fn only_argument(statement: &[Token], open: usize) -> bool {
    let inner = statement.get(open).filter(|token| token.is("(")).and_then(|_| {
        statement.get(open + 1..closing(statement, open)?)
    });
    inner.is_some_and(|inner| {
        matches!(arguments(inner).as_slice(), [part] if part.first().is_some_and(|t| !t.is("*") && !t.is("**")))
    })
}

/// Deepest nest of lists and tuples around a circuit that is followed.
const MAX_LITERAL_DEPTH: usize = 8;

/// Which brackets of a statement belong together.
struct Brackets {
    /// For each token, the opening bracket around it.
    around: Vec<Option<usize>>,
    /// For each opening bracket, its closing one.
    close: Vec<Option<usize>>,
}

impl Brackets {
    fn of(statement: &[Token]) -> Self {
        let mut around = vec![None; statement.len()];
        let mut close = vec![None; statement.len()];
        let mut open: Vec<usize> = Vec::new();
        for (index, token) in statement.iter().enumerate() {
            if token.is(")") || token.is("]") || token.is("}") {
                if let Some(opener) = open.pop() {
                    close[opener] = Some(index);
                }
            }
            around[index] = open.last().copied();
            if token.is("(") || token.is("[") || token.is("{") {
                open.push(index);
            }
        }
        Self { around, close }
    }

    /// Where the call opens that `statement[start..=end]` is handed to, as a
    /// whole argument or a whole element of a list or tuple argument.
    fn handed_to(&self, statement: &[Token], start: usize, end: usize) -> Option<usize> {
        let is = |at: Option<usize>, any: &[&str]| {
            at.and_then(|at| statement.get(at)).is_some_and(|token| any.iter().any(|punct| token.is(punct)))
        };
        let (mut start, mut end) = (start, end);
        for _ in 0..MAX_LITERAL_DEPTH {
            // `name=value` is an argument from its name on.
            if is(start.checked_sub(1), &["="]) {
                let named = start.checked_sub(2).is_some_and(|at| statement[at].kind == Kind::Word)
                    && is(start.checked_sub(3), &["(", ","]);
                if !named {
                    return None;
                }
                start -= 2;
            }
            if !is(start.checked_sub(1), &["(", "[", ","]) || !is(Some(end + 1), &[")", "]", ","]) {
                return None;
            }
            let opener = self.around.get(start).copied().flatten()?;
            let closer = self.close[opener]?;
            let before = opener.checked_sub(1).map(|at| &statement[at]);
            let follows_value = before.is_some_and(|t| t.kind == Kind::Word || t.is(")") || t.is("]"));
            if statement[opener].is("(") && follows_value {
                return Some(opener);
            }
            // Otherwise a list or a tuple, not a subscript or a dictionary.
            if statement[opener].is("{") || follows_value {
                return None;
            }
            (start, end) = (opener, closer);
        }
        None
    }
}

/// Words of Python that never name a value.
const KEYWORDS: &[&str] = &[
    "False", "None", "True", "and", "as", "assert", "async", "await", "break", "class", "continue", "def", "del",
    "elif", "else", "except", "finally", "for", "from", "global", "if", "import", "in", "is", "lambda", "nonlocal",
    "not", "or", "pass", "raise", "return", "try", "while", "with", "yield",
];

/// Whether `tokens` are exactly one expression of numbers, names, `+ - * / // **`,
/// parentheses, unary signs, calls and subscripts.
fn is_expression(tokens: &[Token]) -> bool {
    let mut at = 0;
    expression(tokens, &mut at, 0) && at == tokens.len()
}

/// Step over an operator, or a sum of operands, from `at`.
fn expression(tokens: &[Token], at: &mut usize, depth: usize) -> bool {
    loop {
        if !operand(tokens, at, depth) {
            return false;
        }
        if !tokens.get(*at).is_some_and(|t| ["+", "-", "*", "/", "//", "**"].iter().any(|op| t.is(op))) {
            return true;
        }
        *at += 1;
    }
}

fn operand(tokens: &[Token], at: &mut usize, depth: usize) -> bool {
    if depth > MAX_EXPRESSION_DEPTH {
        return false;
    }
    while tokens.get(*at).is_some_and(|t| t.is("+") || t.is("-")) {
        *at += 1;
    }
    let Some(token) = tokens.get(*at) else { return false };
    *at += 1;
    let closed = |at: &mut usize, close: &str| {
        let found = tokens.get(*at).is_some_and(|t| t.is(close));
        *at += usize::from(found);
        found
    };
    match token.kind {
        Kind::Number => is_number(&token.text),
        Kind::Punct if token.is("(") => expression(tokens, at, depth + 1) && closed(at, ")"),
        Kind::Word if !KEYWORDS.contains(&token.text.as_str()) => {
            while tokens.get(*at).is_some_and(|t| t.is("."))
                && tokens.get(*at + 1).is_some_and(|t| t.kind == Kind::Word && !KEYWORDS.contains(&t.text.as_str()))
            {
                *at += 2;
            }
            if closed(at, "(") {
                while !closed(at, ")") {
                    if !expression(tokens, at, depth + 1) {
                        return false;
                    }
                    if !closed(at, ",") {
                        return closed(at, ")");
                    }
                }
            }
            while closed(at, "[") {
                if !(expression(tokens, at, depth + 1) && closed(at, "]")) {
                    return false;
                }
            }
            true
        }
        _ => false,
    }
}

fn is_number(text: &str) -> bool {
    let text = text.replace('_', "").to_ascii_lowercase();
    let radix = [("0b", 2), ("0o", 8), ("0x", 16)]
        .into_iter()
        .find_map(|(prefix, radix)| Some((text.strip_prefix(prefix)?, radix)));
    match radix {
        Some((digits, radix)) => i64::from_str_radix(digits, radix).is_ok(),
        None => text.parse::<f64>().is_ok(),
    }
}

/// The expressions between the braces of a string.
fn interpolations(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut current = String::new();
    let mut depth = 0usize;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            // `{{` is a brace to print.
            '{' if depth == 0 && chars.peek() == Some(&'{') => {
                chars.next();
                continue;
            }
            '{' => depth += 1,
            '}' if depth > 0 => depth -= 1,
            _ if depth == 0 => continue,
            _ => {}
        }
        match (c, depth) {
            ('{', 1) => {}
            ('}', 0) => found.push(std::mem::take(&mut current)),
            _ => current.push(c),
        }
    }
    if !current.is_empty() {
        found.push(current);
    }
    found
}

/// Whether an f-string expression has `:=` within brackets, where it assigns.
/// Outside them it starts a format such as `{x:=^10}`.
fn assigns_inside(expression: &str) -> bool {
    let mut depth = 0usize;
    let mut before = ' ';
    for c in expression.chars() {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => depth = depth.saturating_sub(1),
            '=' if before == ':' && depth > 0 => return true,
            _ => {}
        }
        before = c;
    }
    false
}

/// Whether `name` adds something to a circuit.
fn builds(name: &str) -> bool {
    gates::is_standard(name) || BUILDERS.contains(&name)
}

/// The position of every `=`-like token outside brackets.
fn assignments(statement: &[Token]) -> Vec<usize> {
    let mut depth = 0usize;
    let mut found = Vec::new();
    for (index, token) in statement.iter().enumerate() {
        if token.is("(") || token.is("[") || token.is("{") {
            depth += 1;
        } else if token.is(")") || token.is("]") || token.is("}") {
            depth = depth.saturating_sub(1);
        } else if depth == 0 && ["=", "+=", "-=", "*=", "/="].iter().any(|op| token.is(op)) {
            found.push(index);
        }
    }
    found
}

impl Script {
    /// `with qc.if_test((bit, value)):` and whatever follows on the same line.
    fn if_test<'a>(
        &self,
        statement: &'a [Token],
        notes: &mut Notes,
    ) -> Result<(Condition, &'a [Token]), ImportError> {
        let line = statement.first().map_or(1, |token| token.line);
        let is_circuit = statement.get(1).is_some_and(|token| Some(&token.text) == self.circuit.as_ref());
        let is_if_test = statement.get(2).is_some_and(|token| token.is("."))
            && statement.get(3).is_some_and(|token| token.is_word("if_test"))
            && statement.get(4).is_some_and(|token| token.is("("));
        let end = (is_circuit && is_if_test).then(|| closing(statement, 4)).flatten();
        let Some(end) = end.filter(|&end| statement.get(end + 1).is_some_and(|token| token.is(":"))) else {
            return Err(refused(line, "A \"with\" block other than \"with qc.if_test((bit, 1)):\""));
        };
        let mut outer = arguments(&statement[5..end]);
        if let [_, [word, equals, value]] = outer.as_slice() {
            if word.is_word("label") && equals.is("=") && value.kind == Kind::Str {
                notes.add(line, "Block labels (label=) are not kept.");
                outer.truncate(1);
            }
        }
        let pair = match outer.as_slice() {
            [pair] if pair.first().is_some_and(|token| token.is("(")) && closing(pair, 0) == Some(pair.len() - 1) => {
                arguments(&pair[1..pair.len() - 1])
            }
            _ => Vec::new(),
        };
        let [bit, value] = pair.as_slice() else {
            return Err(refused(line, "This \"if_test\" condition"));
        };
        Ok((self.condition(bit, value, line)?, &statement[end + 2..]))
    }

    fn condition(&self, bit: &[Token], value: &[Token], line: usize) -> Result<Condition, ImportError> {
        let bits = self.wires(bit, false, line)?;
        let &[bit] = bits.as_slice() else {
            return Err(refused(line, "A condition on more than one bit"));
        };
        let value = match value {
            [token] if ["1", "True"].contains(&token.text.as_str()) => true,
            [token] if ["0", "False"].contains(&token.text.as_str()) => false,
            _ => return Err(refused(line, "A condition value other than 0 or 1")),
        };
        Ok(Condition { bit, value })
    }

    /// A statement that is not a compound one.
    fn simple(&mut self, statement: &[Token], condition: Option<Condition>, notes: &mut Notes) -> Result<(), ImportError> {
        let Some(first) = statement.first() else { return Ok(()) };
        let line = first.line;
        let dynamic = ["exec", "eval", "globals", "locals", "getattr", "setattr", "vars", "__import__"];
        if let Some(token) = statement.iter().find(|t| t.kind == Kind::Word && dynamic.contains(&t.text.as_str())) {
            return Err(refused(token.line, &format!("\"{}\"", token.text)));
        }
        self.taint(statement);
        // An f-string runs what is between its braces.
        for token in statement.iter().filter(|token| token.kind == Kind::Str) {
            self.interpolated(&token.text, token.line, 0)?;
        }
        if statement.iter().all(|token| token.kind == Kind::Str) || first.is_word("pass") {
            return Ok(());
        }
        // A bare name, as a notebook cell uses to show the circuit.
        if statement.len() == 1 && first.kind == Kind::Word && Some(&first.text) == self.circuit.as_ref() {
            return Ok(());
        }
        if first.is_word("import") || first.is_word("from") {
            return self.import(statement, line);
        }
        let compound = [
            "for", "while", "def", "class", "if", "elif", "else", "try", "except", "finally", "match", "async",
            "return", "del", "global", "nonlocal", "raise", "with",
        ];
        if first.kind == Kind::Word && compound.contains(&first.text.as_str()) || first.is("@") {
            return Err(refused(line, &format!("\"{}\" (loops, functions and other control flow)", first.text)));
        }
        if statement.iter().any(|token| token.is_word("lambda") || token.is(":=")) {
            return Err(refused(line, "This expression"));
        }

        let assigned = assignments(statement);
        let circuit_call = self.circuit.as_ref().is_some_and(|circuit| {
            &first.text == circuit
                && statement.get(1).is_some_and(|token| token.is("."))
                && statement.get(3).is_some_and(|token| token.is("("))
        });
        if circuit_call && assigned.is_empty() {
            return self.method(statement, condition, notes);
        }
        if condition.is_some() && !first.is_word("print") {
            return Err(refused(line, "Anything but gate calls inside \"if_test\""));
        }
        let (Some(&start), Some(&end)) = (assigned.first(), assigned.last()) else { return self.other(statement) };
        let value = &statement[end + 1..];
        let mut target = &statement[..start];
        // `name: type = value`.
        if let [name, colon, ..] = target {
            if colon.is(":") && name.kind == Kind::Word {
                // An annotation is run, so only a plain type is passed over.
                let plain = target[2..].iter().all(|token| match token.kind {
                    Kind::Word => Some(&token.text) != self.circuit.as_ref(),
                    Kind::Str => true,
                    _ => [".", "[", "]", ",", "|"].iter().any(|punct| token.is(punct)),
                });
                if !plain {
                    return Err(refused(line, "This type annotation"));
                }
                target = &target[..1];
            }
        }

        let plain = assigned.iter().all(|&index| statement[index].is("="));
        if plain && assigned.len() > 1 {
            // `a = b = value`: the value is worked out once, for every name.
            let builds = |t: &Token| t.kind == Kind::Word && (t.text.ends_with("Register") || t.text == "QuantumCircuit");
            if value.iter().any(builds) {
                return Err(refused(line, "This chained assignment"));
            }
            let mut names = Vec::new();
            let mut start = 0;
            for &index in &assigned {
                let [name] = &statement[start..index] else { return Err(refused(line, "This chained assignment")) };
                if name.kind != Kind::Word {
                    return Err(refused(line, "This chained assignment"));
                }
                names.push(name.text.as_str());
                start = index + 1;
            }
            let Some(&first) = names.first() else { return Ok(()) };
            // One list under two names could be changed through either.
            let binding = match self.binding(first, value, line) {
                Binding::List(_) => Binding::Unknown,
                binding => binding,
            };
            let derived = self.is_derived(value);
            self.other(value)?;
            for name in names {
                self.rebind(name, line)?;
                if derived {
                    self.derived.insert(name.to_string());
                }
                self.variables.insert(name.to_string(), binding.clone());
            }
            return Ok(());
        }
        if let [name] = target {
            if plain && name.kind == Kind::Word {
                return self.assign(&name.text, value, line, notes);
            }
        }
        // `a, b = x, y`: every value is read before any name changes.
        let (names, values) = (arguments(target), arguments(value));
        let simple_names = names.iter().all(|name| matches!(name, [token] if token.kind == Kind::Word));
        let unpacked = values.iter().any(|value| value.first().is_some_and(|t| t.is("*") || t.is("**")));
        if plain && simple_names && !unpacked && names.len() > 1 && names.len() == values.len() {
            let mut read = Vec::new();
            for (name, value) in names.iter().zip(&values) {
                let [name] = name else { continue };
                // `q, c = QuantumRegister(2), ClassicalRegister(2)`.
                if let Some(register) = self.declaration(value, line)? {
                    read.push((&name.text, Err(register)));
                    continue;
                }
                if value.iter().any(|token| token.is_word("QuantumCircuit")) {
                    return Err(refused(line, "This way of building a circuit"));
                }
                self.other(value)?;
                let binding = self.binding(&name.text, value, line);
                // One list under two names could be changed through either.
                let shared = matches!(value, [other] if matches!(self.variables.get(&other.text), Some(Binding::List(_))));
                let binding = if shared { Binding::Unknown } else { binding };
                read.push((&name.text, Ok((binding, self.is_derived(value)))));
            }
            for (name, value) in read {
                self.rebind(name, line)?;
                match value {
                    Ok((binding, derived)) => {
                        if derived {
                            self.derived.insert(name.clone());
                        }
                        self.variables.insert(name.clone(), binding);
                    }
                    Err(register) => {
                        self.registers.insert(name.clone(), register);
                    }
                }
            }
            return Ok(());
        }

        // `a += b` and the like, on a name whose value is known.
        if let ([name], [index]) = (target, assigned.as_slice()) {
            let operator = statement[*index].text.strip_suffix('=').filter(|op| ["+", "-", "*"].contains(op));
            let known = matches!(
                self.variables.get(&name.text),
                Some(Binding::Integer(_) | Binding::Expression(..) | Binding::Symbol(_))
            );
            if let Some(operator) = operator.filter(|_| known && !value.is_empty()) {
                let punct = |text: &str| Token { kind: Kind::Punct, text: text.to_string(), ..name.clone() };
                let mut whole = vec![name.clone(), punct(operator)];
                if value.len() > 1 {
                    whole.push(punct("("));
                    whole.extend_from_slice(value);
                    whole.push(punct(")"));
                } else {
                    whole.extend_from_slice(value);
                }
                return self.assign(&name.text, &whole, line, notes);
            }
        }

        let touches = |token: &Token| {
            token.kind == Kind::Word && (Some(&token.text) == self.circuit.as_ref() || self.registers.contains_key(&token.text))
        };
        if target.iter().any(touches) {
            let attribute = match target {
                [circuit, dot, attribute] if Some(&circuit.text) == self.circuit.as_ref() && dot.is(".") => {
                    attribute.text.as_str()
                }
                _ => "",
            };
            match attribute {
                "global_phase" if plain => notes.add(line, "Global phase is ignored."),
                "name" | "metadata" if plain => {}
                _ => return Err(refused(line, "Changing the circuit this way")),
            }
            return self.other(value);
        }
        // Anything else: whatever the target names is no longer known.
        for token in target.iter().filter(|token| token.kind == Kind::Word) {
            self.variables.insert(token.text.clone(), Binding::Unknown);
        }
        self.other(target)?;
        self.other(value)
    }

    /// Hold what a string would run to the rules for any other statement.
    fn interpolated(&self, text: &str, line: usize, depth: usize) -> Result<(), ImportError> {
        if interpolations(text).iter().any(|expression| assigns_inside(expression)) {
            return Err(refused(line, "\":=\" inside a string"));
        }
        let Some(circuit) = &self.circuit else { return Ok(()) };
        let refuse = || refused(line, "Using the circuit inside a string");
        for expression in interpolations(text) {
            if !expression.contains(circuit.as_str()) {
                continue;
            }
            let tokens = lex(&expression, Language::Python).map_err(|_| refuse())?;
            for token in tokens.iter().filter(|token| token.kind == Kind::Str) {
                if depth >= 2 {
                    return Err(refuse());
                }
                self.interpolated(&token.text, line, depth + 1)?;
            }
            let ours = |token: &&Token| token.kind == Kind::Word && &token.text == circuit;
            // `{qc}`, `{qc!r}` and the like only show it.
            let shown = tokens.first().is_some_and(|token| ours(&token))
                && tokens.get(1).is_none_or(|t| t.kind == Kind::Newline || t.is(":") || t.is("!") || t.is("="))
                && !tokens.iter().skip(1).any(|token| ours(&token));
            if !shown && tokens.iter().any(|token| ours(&token)) {
                self.other(&tokens).map_err(|_| refuse())?;
            }
        }
        Ok(())
    }

    /// Forget every list that a statement might change or give another name.
    /// Reading one is indexing it, passing it to the circuit, or `len`.
    fn taint(&mut self, statement: &[Token]) {
        if !self.variables.values().any(|binding| matches!(binding, Binding::List(_))) || statement.len() == 1 {
            return;
        }
        let circuit_call = self.circuit.as_ref().is_some_and(|circuit| {
            statement.first().is_some_and(|token| &token.text == circuit)
                && statement.get(1).is_some_and(|token| token.is("."))
                && assignments(statement).is_empty()
        });
        let brackets = Brackets::of(statement);
        let mut changed = Vec::new();
        for (index, token) in statement.iter().enumerate() {
            if token.kind == Kind::Str {
                for expression in interpolations(&token.text) {
                    let words = lex(&expression, Language::Python).unwrap_or_default();
                    changed.extend(words.into_iter().map(|word| word.text));
                }
            }
            if token.kind != Kind::Word || !matches!(self.variables.get(&token.text), Some(Binding::List(_))) {
                continue;
            }
            let indexed = statement.get(index + 1).is_some_and(|next| next.is("["));
            // Handed whole to the circuit's own method, `len` or `print`.
            let passed = brackets.handed_to(statement, index, index).is_some_and(|opener| {
                let name = opener.checked_sub(1).and_then(|at| statement.get(at));
                let reader = name.is_some_and(|name| {
                    (name.is_word("len") || name.is_word("print")) && !self.shadows(statement, opener - 1)
                });
                circuit_call && opener == 3 || reader
            });
            let attribute = statement.get(index + 1).is_some_and(|next| next.is("."));
            if attribute || !(indexed || passed) {
                changed.push(token.text.clone());
            }
        }
        for name in changed {
            if let Some(binding @ Binding::List(_)) = self.variables.get_mut(&name) {
                *binding = Binding::Unknown;
            }
        }
    }

    /// A name is about to be given a new meaning.
    fn rebind(&mut self, name: &str, line: usize) -> Result<(), ImportError> {
        if Some(name) == self.circuit.as_deref() {
            return Err(refused(line, "Building a second circuit, or replacing the first,"));
        }
        if self.registers.get(name).is_some_and(|register| register.offset.is_some()) {
            return Err(refused(line, "Replacing a register of the circuit"));
        }
        self.variables.remove(name);
        self.registers.remove(name);
        self.derived.remove(name);
        Ok(())
    }

    /// Record what an import binds, which may replace a value.
    fn import(&mut self, statement: &[Token], line: usize) -> Result<(), ImportError> {
        let from = statement.first().is_some_and(|token| token.is_word("from"));
        let at = if from { statement.iter().position(|token| token.is_word("import")) } else { Some(0) };
        let Some(at) = at else { return Err(refused(line, "This import")) };
        let module = if from { statement.get(1).map_or("", |token| token.text.as_str()) } else { "" };
        let numeric = ["math", "numpy"].contains(&module);
        let list: Vec<&Token> = statement[at + 1..].iter().filter(|t| !t.is("(") && !t.is(")")).collect();
        for item in list.split(|token| token.is(",")) {
            let (Some(&original), Some(&bound)) = (item.first(), item.last()) else { continue };
            if original.is("*") {
                if numeric {
                    for constant in ["pi", "tau", "e"] {
                        self.variables.remove(constant);
                    }
                } else if !module.starts_with("qiskit") {
                    for binding in self.variables.values_mut() {
                        *binding = Binding::Unknown;
                    }
                }
                continue;
            }
            // `import a.b` binds `a`; `import a.b as c` binds `c`.
            let bound = if !from && !item.iter().any(|token| token.is_word("as")) { original } else { bound };
            if bound.kind != Kind::Word {
                return Err(refused(line, "This import"));
            }
            self.rebind(&bound.text, line)?;
            let name = bound.text.as_str();
            let same = original.text == bound.text;
            let constant = numeric && same && ["pi", "tau", "e"].contains(&name);
            let function = numeric && same && FUNCTIONS.contains(&name);
            // Qiskit's own names, and notebooks' `display`, keep their meaning.
            let module = statement.get(1).map_or("", |token| token.text.as_str());
            let qiskit = from && same && (module.starts_with("qiskit") || module == "IPython" && name == "display");
            if !(constant || function || qiskit) {
                self.variables.insert(bound.text.clone(), Binding::Unknown);
            }
        }
        Ok(())
    }

    /// An angle expression as label text, with the values its names have here.
    fn angle(&self, tokens: &[Token], line: usize, symbols: &mut Vec<String>) -> Result<String, ImportError> {
        let too_long = || ImportError::at(line, "This angle expression is too long.");
        if tokens.len() > MAX_EXPRESSION_TOKENS {
            return Err(too_long());
        }
        if tokens.iter().any(|token| token.is("^")) {
            return Err(ImportError::at(line, "\"^\" means exclusive or in Python; write ** for a power."));
        }
        // Anything but a plain expression, such as a comprehension or a
        // conditional one, has no value here.
        if !is_expression(tokens) {
            return Err(ImportError::at(line, "This angle is not a plain expression."));
        }
        let mut out: Vec<Token> = Vec::new();
        let mut index = 0;
        while let Some(token) = tokens.get(index) {
            index += 1;
            if token.is(".") {
                return Err(ImportError::at(line, "This angle is not a plain expression."));
            }
            if token.kind != Kind::Word {
                out.push(token.clone());
                continue;
            }
            let called = |at: usize| tokens.get(at).is_some_and(|next| next.is("("));
            let module = ["np", "numpy", "math"].contains(&token.text.as_str());
            if module && tokens.get(index).is_some_and(|next| next.is(".")) {
                let member = tokens.get(index + 1).filter(|member| {
                    let name = member.text.as_str();
                    if called(index + 2) { FUNCTIONS.contains(&name) } else { ["pi", "tau", "e"].contains(&name) }
                });
                let Some(member) = member else {
                    return Err(ImportError::at(line, "This angle is not a plain expression."));
                };
                out.push(member.clone());
                index += 2;
                continue;
            }
            if called(index) {
                if !FUNCTIONS.contains(&token.text.as_str()) || self.variables.contains_key(&token.text) {
                    let name = short(&token.text);
                    return Err(ImportError::at(line, format!("\"{name}(..)\" cannot be worked out in an angle.")));
                }
                out.push(token.clone());
                continue;
            }
            let mut value = token.clone();
            // An element of a list: `angles[0]`.
            if matches!(self.variables.get(&token.text), Some(Binding::List(_))) {
                let (element, after) = self.item(tokens, index - 1).ok_or_else(|| {
                    ImportError::at(line, format!("The value of \"{}\" cannot be worked out.", short(&token.text)))
                })?;
                match element {
                    Binding::Integer(number) => {
                        value.text = if *number < 0 { format!("({number})") } else { number.to_string() };
                    }
                    Binding::Expression(text, names) => {
                        value.text.clone_from(text);
                        symbols.extend_from_slice(names);
                    }
                    _ => return Err(ImportError::at(line, "This angle is not a plain expression.")),
                }
                value.kind = Kind::Number;
                out.push(value);
                index = after;
                if out.iter().map(|token| token.text.len()).sum::<usize>() > MAX_EXPRESSION_CHARS {
                    return Err(too_long());
                }
                continue;
            }
            let constant = ["pi", "tau", "e"].contains(&token.text.as_str());
            match self.variables.get(&token.text) {
                Some(&Binding::Integer(number)) => {
                    value.kind = Kind::Number;
                    value.text = if number < 0 { format!("({number})") } else { number.to_string() };
                }
                Some(Binding::Expression(text, names)) => {
                    value.kind = Kind::Number;
                    value.text.clone_from(text);
                    symbols.extend_from_slice(names);
                }
                Some(Binding::Unknown | Binding::List(_)) => {
                    let name = short(&token.text);
                    return Err(ImportError::at(line, format!("The value of \"{name}\" cannot be worked out.")));
                }
                Some(Binding::Symbol(name)) => {
                    value.text.clone_from(name);
                    symbols.push(name.clone());
                }
                None if constant => {}
                None => symbols.push(short(&token.text)),
            }
            out.push(value);
            if out.iter().map(|token| token.text.len()).sum::<usize>() > MAX_EXPRESSION_CHARS {
                return Err(too_long());
            }
        }
        // A name on its own needs no brackets around its value.
        if let ([_] | [_, _, .., _], [value]) = (tokens, out.as_mut_slice()) {
            if let Some(inner) = value.text.strip_prefix('(').and_then(|text| text.strip_suffix(')')) {
                value.text = inner.to_string();
            }
        }
        // Code export must not take a parameter for a number.
        if let Some(symbol) = symbols.iter().find(|symbol| parse_angle(symbol).is_ok()) {
            return Err(ImportError::at(line, format!("The parameter \"{symbol}\" would read as a number.")));
        }
        angle_text(&out, line)
    }

    /// The element `tokens[at..]` takes from a list, `list[i]`, and where the
    /// expression after it starts.
    fn item(&self, tokens: &[Token], at: usize) -> Option<(&Binding, usize)> {
        let Some(Binding::List(items)) = self.variables.get(&tokens.get(at)?.text) else { return None };
        if !tokens.get(at + 1)?.is("[") {
            return None;
        }
        let close = closing(tokens, at + 1)?;
        let inner = tokens.get(at + 2..close)?;
        // Indices are numbers or simple names, so this does not recurse far.
        if inner.iter().any(|token| token.is("[")) {
            return None;
        }
        let index = self.integer(inner)?;
        let index = if index < 0 { index.checked_add(i64::try_from(items.len()).ok()?)? } else { index };
        Some((items.get(usize::try_from(index).ok()?)?, close + 1))
    }

    /// What `name = value` leaves in `name`.
    fn binding(&mut self, name: &str, value: &[Token], line: usize) -> Binding {
        if let [open, inner @ .., close] = value {
            let list = open.is("[") && close.is("]");
            let tuple = open.is("(") && close.is(")") && arguments(inner).len() > 1;
            if (list || tuple) && closing(value, 0) == Some(value.len() - 1) {
                let parts = arguments(inner);
                if parts.len() > MAX_BITS {
                    return Binding::Unknown;
                }
                let items: Vec<Binding> = parts.iter().map(|part| self.number(part, line)).collect();
                let known = items.iter().all(|item| !matches!(item, Binding::Unknown));
                return if known { Binding::List(items) } else { Binding::Unknown };
            }
        }
        if let Some((call, inner)) = whole_call(value) {
            if call == "Parameter" {
                return self.parameter(name, inner);
            }
        }
        self.number(value, line)
    }

    /// The value of an expression that is a number or an angle.
    fn number(&self, value: &[Token], line: usize) -> Binding {
        if let Some(number) = self.integer(value) {
            return Binding::Integer(number);
        }
        let mut symbols = Vec::new();
        match self.angle(value, line, &mut symbols) {
            Ok(text) => {
                let atom = text.chars().all(|c| c.is_alphanumeric() || c == '.' || c == '_');
                Binding::Expression(if atom { text } else { format!("({text})") }, symbols)
            }
            Err(_) => Binding::Unknown,
        }
    }

    /// `Parameter("a")`, shown by its own name where that can be a label and by
    /// the variable's where it cannot.
    fn parameter(&mut self, variable: &str, inner: &[Token]) -> Binding {
        let own = match arguments(inner).first() {
            Some([text]) if text.kind == Kind::Str => text.text.clone(),
            Some([word, equals, text]) if word.is_word("name") && equals.is("=") && text.kind == Kind::Str => {
                text.text.clone()
            }
            _ => return Binding::Unknown,
        };
        // Such a name would read as the constant or the function.
        if ["pi", "tau", "e"].contains(&own.as_str()) || FUNCTIONS.contains(&own.as_str()) {
            return Binding::Unknown;
        }
        let plain = own.chars().next().is_some_and(|c| c.is_alphabetic() || c == '_')
            && own.chars().all(|c| c.is_alphanumeric() || c == '_')
            && own.chars().count() <= 40;
        let label = if plain { own.clone() } else { short(variable) };
        // Two parameters must not look like one.
        if *self.parameters.entry(label.clone()).or_insert_with(|| own.clone()) != own {
            return Binding::Unknown;
        }
        Binding::Symbol(label)
    }

    /// Whether `value` is another circuit made from this one.
    fn is_derived(&self, value: &[Token]) -> bool {
        let ours = |token: &Token| {
            token.kind == Kind::Word && (Some(&token.text) == self.circuit.as_ref() || self.derived.contains(&token.text))
        };
        match value {
            [first] => self.derived.contains(&first.text),
            [first, dot, method, ..] if ours(first) && dot.is(".") => PRODUCERS.contains(&method.text.as_str()),
            _ => whole_call(value).is_some_and(|(call, inner)| call == "transpile" && inner.iter().any(ours)),
        }
    }

    /// Whether the call named at `statement[at]` is the script's own function
    /// rather than the one a reader is trusted by.
    fn shadows(&self, statement: &[Token], at: usize) -> bool {
        let method = at.checked_sub(1).and_then(|before| statement.get(before)).is_some_and(|t| t.is("."));
        statement.get(at).is_some_and(|name| {
            !method && (self.variables.contains_key(&name.text) || self.derived.contains(&name.text))
        })
    }

    /// `len(qc.data)`, `print(qc.data[0])` and the like.
    fn shows_data(&self, statement: &[Token], brackets: &Brackets, index: usize) -> bool {
        let mut end = index + 2;
        if statement.get(end + 1).is_some_and(|next| next.is("[")) {
            let Some(close) = brackets.close.get(end + 1).copied().flatten() else { return false };
            end = close;
        }
        brackets.handed_to(statement, index, end).is_some_and(|opener| {
            let name = opener.checked_sub(1).and_then(|at| statement.get(at));
            let shows = name.is_some_and(|name| ["len", "print", "str", "repr", "display"].contains(&name.text.as_str()));
            shows && !self.shadows(statement, opener - 1)
        })
    }

    /// A statement that must leave the circuit alone. The circuit may only be
    /// the receiver of a read-only method or attribute, or be handed as it is,
    /// alone or in a list or tuple, to a function that only reads it.
    fn other(&self, statement: &[Token]) -> Result<(), ImportError> {
        // `__self__` and the like lead from a method back to the circuit.
        let ours = |token: &Token| token.kind == Kind::Word && Some(&token.text) == self.circuit.as_ref();
        let dunder = statement.windows(2).find(|pair| pair[0].is(".") && pair[1].text.starts_with("__"));
        if let Some(pair) = dunder.filter(|_| statement.iter().any(ours)) {
            return Err(refused(pair[1].line, "Using the circuit this way"));
        }
        let brackets = Brackets::of(statement);
        for (index, token) in statement.iter().enumerate() {
            if token.kind != Kind::Word || index > 0 && statement[index - 1].is(".") {
                continue;
            }
            let method = statement.get(index + 1).filter(|next| next.is(".")).and_then(|_| statement.get(index + 2));
            let method = method.map(|method| method.text.as_str());
            if Some(&token.text) == self.circuit.as_ref() {
                // A keyword argument that happens to share the name.
                let keyword = index > 0
                    && (statement[index - 1].is("(") || statement[index - 1].is(","))
                    && statement.get(index + 1).is_some_and(|next| next.is("="));
                if keyword {
                    continue;
                }
                let allowed = match method {
                    // Their contents must not be changed through them either.
                    Some("qubits" | "clbits" | "parameters" | "metadata" | "layout") => {
                        !statement.get(index + 3).is_some_and(|next| next.is("."))
                    }
                    // Its entries may be shown or counted, not changed.
                    Some("data") => self.shows_data(statement, &brackets, index),
                    Some("name" | "num_qubits" | "num_clbits" | "num_parameters" | "global_phase") => true,
                    // It can change the circuit when told to work in place.
                    Some("assign_parameters") => only_argument(statement, index + 3),
                    // A method is only called: kept by name, it leads back here.
                    Some(method) => {
                        READ_ONLY.contains(&method) && statement.get(index + 3).is_some_and(|next| next.is("("))
                    }
                    None => brackets.handed_to(statement, index, index).is_some_and(|opener| {
                        let name = opener.checked_sub(1).and_then(|at| statement.get(at));
                        let reader = name.is_some_and(|name| {
                            name.kind == Kind::Word && READERS.contains(&name.text.as_str())
                        });
                        reader && !self.shadows(statement, opener - 1)
                    }),
                };
                if !allowed {
                    return Err(refused(token.line, "Using the circuit this way"));
                }
            } else if self.derived.contains(&token.text) {
                if method.is_some_and(|method| !READ_ONLY.contains(&method) && !SIMULATOR.contains(&method)) {
                    let name = short(&token.text);
                    return Err(ImportError::at(
                        token.line,
                        format!(
                            "Changing \"{name}\", another circuit, is not supported. To import \"{name}\", run \
                             `qiskit.qasm3.dumps({name})` and import its output."
                        ),
                    ));
                }
            } else if self.circuit.is_some() && token.text != "sys" {
                let called = statement.get(index + 3).is_some_and(|next| next.is("("));
                if called && method.is_some_and(builds) {
                    let name = short(&token.text);
                    return Err(refused(token.line, &format!("A gate on \"{name}\", which is not the circuit,")));
                }
            }
        }
        Ok(())
    }

    fn assign(&mut self, name: &str, value: &[Token], line: usize, notes: &mut Notes) -> Result<(), ImportError> {
        // Read before the old value goes: `theta = 2 * theta`.
        let binding = self.binding(name, value, line);
        let derived = self.is_derived(value);
        // Read before the name changes, as the size may use it.
        let register = self.declaration(value, line)?;
        self.rebind(name, line)?;
        if let Some((call, inner)) = whole_call(value) {
            if call == "QuantumCircuit" {
                return self.create(name, inner, line, notes);
            }
        }
        if let Some(register) = register {
            self.registers.insert(name.to_string(), register);
            return Ok(());
        }
        if value.iter().any(|token| token.is_word("QuantumCircuit")) {
            return Err(refused(line, "This way of building a circuit"));
        }
        self.other(value)?;
        if derived {
            self.derived.insert(name.to_string());
        }
        self.variables.insert(name.to_string(), binding);
        Ok(())
    }

    /// The register `value` declares, if it declares one.
    fn declaration(&self, value: &[Token], line: usize) -> Result<Option<Declared>, ImportError> {
        let Some((call, inner)) = whole_call(value) else { return Ok(None) };
        let quantum = match call {
            "QuantumRegister" | "AncillaRegister" => true,
            "ClassicalRegister" => false,
            _ => return Ok(None),
        };
        let size = arguments(inner).first().map(|&part| match part {
            [word, equals, rest @ ..] if word.is_word("size") && equals.is("=") => rest,
            part => part,
        });
        let size = size.and_then(|size| self.integer(size));
        let limit = if quantum { CircuitDocument::MAX_ROWS } else { MAX_BITS };
        let size = size.and_then(|size| usize::try_from(size).ok()).filter(|&size| size <= limit);
        let Some(size) = size else {
            return Err(ImportError::at(line, format!("A register needs a whole number of at most {limit}.")));
        };
        Ok(Some(Declared { quantum, size, offset: None }))
    }

    /// Simple integer arithmetic: `+ - * //` and parentheses over literals,
    /// known constants, `qc.num_qubits` and `qc.num_clbits`. Overflow, division
    /// by zero and anything else give `None`.
    fn integer(&self, tokens: &[Token]) -> Option<i64> {
        if tokens.len() > MAX_EXPRESSION_TOKENS {
            return None;
        }
        let mut at = 0;
        let value = self.sum(tokens, &mut at, 0)?;
        (at == tokens.len()).then_some(value)
    }

    fn sum(&self, tokens: &[Token], at: &mut usize, depth: usize) -> Option<i64> {
        let mut value = self.product(tokens, at, depth)?;
        while let Some(token) = tokens.get(*at).filter(|token| token.is("+") || token.is("-")) {
            *at += 1;
            let other = self.product(tokens, at, depth)?;
            value = if token.is("+") { value.checked_add(other) } else { value.checked_sub(other) }?;
        }
        Some(value)
    }

    fn product(&self, tokens: &[Token], at: &mut usize, depth: usize) -> Option<i64> {
        let mut value = self.factor(tokens, at, depth)?;
        while let Some(token) = tokens.get(*at).filter(|token| token.is("*") || token.is("//")) {
            *at += 1;
            let other = self.factor(tokens, at, depth)?;
            value = if token.is("*") {
                value.checked_mul(other)?
            } else {
                // Python rounds towards negative infinity.
                let quotient = value.checked_div(other)?;
                let inexact = value.checked_rem(other)? != 0;
                quotient - i64::from(inexact && (value < 0) != (other < 0))
            };
        }
        Some(value)
    }

    fn factor(&self, tokens: &[Token], at: &mut usize, depth: usize) -> Option<i64> {
        if depth > MAX_EXPRESSION_DEPTH {
            return None;
        }
        let token = tokens.get(*at)?;
        *at += 1;
        if token.is("-") {
            return self.factor(tokens, at, depth + 1)?.checked_neg();
        }
        if token.is("+") {
            return self.factor(tokens, at, depth + 1);
        }
        if token.is("(") {
            let value = self.sum(tokens, at, depth + 1)?;
            tokens.get(*at).filter(|token| token.is(")"))?;
            *at += 1;
            return Some(value);
        }
        match token.kind {
            Kind::Number => {
                let text = token.text.replace('_', "").to_ascii_lowercase();
                let (digits, radix) = [("0b", 2), ("0o", 8), ("0x", 16)]
                    .into_iter()
                    .find_map(|(prefix, radix)| Some((text.strip_prefix(prefix)?, radix)))
                    .unwrap_or((&text, 10));
                i64::from_str_radix(digits, radix).ok()
            }
            Kind::Word if Some(&token.text) == self.circuit.as_ref() => {
                tokens.get(*at).filter(|token| token.is("."))?;
                let attribute = tokens.get(*at + 1)?;
                *at += 2;
                let count = match attribute.text.as_str() {
                    "num_qubits" => self.qubits,
                    "num_clbits" => self.bits,
                    _ => return None,
                };
                i64::try_from(count).ok()
            }
            Kind::Word if token.text == "len" && !self.variables.contains_key("len") => {
                tokens.get(*at).filter(|token| token.is("("))?;
                let close = closing(tokens, *at)?;
                let length = self.length(tokens.get(*at + 1..close)?)?;
                *at = close + 1;
                i64::try_from(length).ok()
            }
            Kind::Word => match self.variables.get(&token.text) {
                Some(&Binding::Integer(number)) => Some(number),
                Some(Binding::List(_)) => {
                    let (element, after) = self.item(tokens, *at - 1)?;
                    *at = after;
                    match element {
                        &Binding::Integer(number) => Some(number),
                        _ => None,
                    }
                }
                _ => None,
            },
            _ => None,
        }
    }

    /// What `len(..)` of a register, a list or the circuit's wires gives.
    fn length(&self, tokens: &[Token]) -> Option<usize> {
        match tokens {
            [name] => match self.variables.get(&name.text) {
                Some(Binding::List(items)) => Some(items.len()),
                _ => self.registers.get(&name.text).map(|register| register.size),
            },
            [circuit, dot, all] if Some(&circuit.text) == self.circuit.as_ref() && dot.is(".") => {
                match all.text.as_str() {
                    "qubits" => Some(self.qubits),
                    "clbits" => Some(self.bits),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    fn create(&mut self, name: &str, inner: &[Token], line: usize, notes: &mut Notes) -> Result<(), ImportError> {
        if self.circuit.is_some() {
            return Err(refused(line, "A second circuit"));
        }
        let mut numbers = Vec::new();
        let mut registers = 0usize;
        for part in arguments(inner) {
            if let [word, equals, ..] = part {
                if equals.is("=") {
                    match word.text.as_str() {
                        "name" | "metadata" => {}
                        "global_phase" => notes.add(line, "Global phase is ignored."),
                        _ => return Err(refused(line, "This argument of QuantumCircuit")),
                    }
                    continue;
                }
            }
            let declared = match part {
                [token] => self.registers.get(&token.text).copied().map(|register| (&token.text, register)),
                _ => None,
            };
            if let Some((register_name, mut register)) = declared {
                if register.offset.is_some() {
                    return Err(ImportError::at(line, "A register is added twice."));
                }
                let count = if register.quantum { &mut self.qubits } else { &mut self.bits };
                register.offset = Some(*count);
                *count = count.saturating_add(register.size);
                registers += 1;
                self.registers.insert(register_name.clone(), register);
                self.check_counts(line)?;
                continue;
            }
            let number = self.integer(part).and_then(|number| usize::try_from(number).ok());
            let Some(number) = number else {
                return Err(refused(line, "A circuit size that is not a whole number or a register"));
            };
            numbers.push(number);
        }
        match (numbers.as_slice(), registers) {
            ([], _) => {}
            (&[qubits], 0) => self.qubits = qubits,
            (&[qubits, bits], 0) => (self.qubits, self.bits) = (qubits, bits),
            _ => return Err(refused(line, "This form of QuantumCircuit")),
        }
        self.check_counts(line)?;
        self.circuit = Some(name.to_string());
        Ok(())
    }

    fn check_counts(&self, line: usize) -> Result<(), ImportError> {
        if self.qubits > CircuitDocument::MAX_ROWS {
            return Err(too_many_wires(line));
        }
        if self.bits > MAX_BITS {
            return Err(ImportError::at(line, format!("More than {MAX_BITS} classical bits are declared.")));
        }
        Ok(())
    }

    fn register(&self, name: &str, quantum: bool) -> Option<Register> {
        let declared = self.registers.get(name).filter(|register| register.quantum == quantum)?;
        Some(Register { offset: declared.offset?, size: declared.size })
    }

    /// The qubits (or bits) an argument names: a number, `reg`, `reg[i]`,
    /// `qc.qubits`, `range(..)` or a list of those.
    fn wires(&self, tokens: &[Token], quantum: bool, line: usize) -> Result<Vec<usize>, ImportError> {
        match tokens {
            [open, inner @ .., close] if open.is("[") && close.is("]") => {
                let mut wires = Vec::new();
                for part in arguments(inner) {
                    wires.extend(self.element(part, quantum, line)?);
                    if wires.len() > MAX_BITS {
                        return Err(ImportError::at(line, "This list is too long."));
                    }
                }
                Ok(wires)
            }
            _ => self.element(tokens, quantum, line),
        }
    }

    /// As [`Self::wires`], without lists, so nothing recurses.
    fn element(&self, tokens: &[Token], quantum: bool, line: usize) -> Result<Vec<usize>, ImportError> {
        let kind = if quantum { "qubit" } else { "bit" };
        let count = if quantum { self.qubits } else { self.bits };
        let bad = || refused(line, &format!("This {kind} argument"));
        let outside = || ImportError::at(line, format!("A {kind} number is outside the circuit."));
        // Python indexing: negative numbers count from the end.
        let index = |tokens: &[Token], size: usize| -> Result<usize, ImportError> {
            let value = self.integer(tokens).ok_or_else(bad)?;
            let from_end = if value < 0 { value.checked_add(size as i64) } else { Some(value) };
            from_end.and_then(|i| usize::try_from(i).ok()).filter(|&i| i < size).ok_or_else(outside)
        };
        // `list(range(..))` names what the range does.
        let tokens = match tokens {
            [list, open, inner @ .., close] if list.is_word("list") && open.is("(") && close.is(")") => inner,
            tokens => tokens,
        };
        match tokens {
            [range, open, inner @ .., close] if range.is_word("range") && open.is("(") && close.is(")") => {
                let numbers: Option<Vec<i64>> = arguments(inner).into_iter().map(|part| self.integer(part)).collect();
                let (start, stop, step) = match numbers.ok_or_else(bad)?.as_slice() {
                    &[stop] => (0, stop, 1),
                    &[start, stop] => (start, stop, 1),
                    &[start, stop, step] if step != 0 => (start, stop, step),
                    _ => return Err(bad()),
                };
                let mut wires = Vec::new();
                let mut value = start;
                while if step > 0 { value < stop } else { value > stop } {
                    let wire = usize::try_from(value).ok().filter(|&wire| wire < count).ok_or_else(outside)?;
                    wires.push(wire);
                    let Some(next) = value.checked_add(step) else { break };
                    value = next;
                }
                Ok(wires)
            }
            [circuit, dot, all, rest @ ..]
                if Some(&circuit.text) == self.circuit.as_ref()
                    && dot.is(".")
                    && all.is_word(if quantum { "qubits" } else { "clbits" }) =>
            {
                match rest {
                    [] => Ok((0..count).collect()),
                    [open, inner @ .., close] if open.is("[") && close.is("]") => {
                        match self.slice(inner, count) {
                            Some(wires) => wires.ok_or_else(bad),
                            None => Ok(vec![index(inner, count)?]),
                        }
                    }
                    _ => Err(bad()),
                }
            }
            [name] if self.register(&name.text, quantum).is_some() => {
                let register = self.register(&name.text, quantum).ok_or_else(bad)?;
                Ok((register.offset..register.offset + register.size).collect())
            }
            [name] if matches!(self.variables.get(&name.text), Some(Binding::List(_))) => {
                let Some(Binding::List(items)) = self.variables.get(&name.text) else { return Err(bad()) };
                let numbers = items.iter().map(|item| match item {
                    &Binding::Integer(value) => {
                        let value = if value < 0 { value.checked_add(count as i64) } else { Some(value) };
                        value.and_then(|i| usize::try_from(i).ok()).filter(|&i| i < count).ok_or_else(outside)
                    }
                    _ => Err(bad()),
                });
                numbers.collect()
            }
            [name, open, inner @ .., close]
                if open.is("[") && close.is("]") && self.register(&name.text, quantum).is_some() =>
            {
                let register = self.register(&name.text, quantum).ok_or_else(bad)?;
                if let Some(wires) = self.slice(inner, register.size) {
                    let wires = wires.ok_or_else(bad)?;
                    return Ok(wires.into_iter().map(|wire| register.offset + wire).collect());
                }
                Ok(vec![register.offset + index(inner, register.size)?])
            }
            _ => Ok(vec![index(tokens, count)?]),
        }
    }

    /// The positions `start:stop:step` takes from `size` items, as Python
    /// does. `None` when this is not a slice, `Some(None)` when it cannot be
    /// worked out.
    fn slice(&self, tokens: &[Token], size: usize) -> Option<Option<Vec<usize>>> {
        let parts: Vec<&[Token]> = tokens.split(|token| token.is(":")).collect();
        if parts.len() < 2 {
            return None;
        }
        Some((|| {
            let bound = |part: Option<&&[Token]>| match part {
                Some(part) if !part.is_empty() => self.integer(part).map(Some),
                _ => Some(None),
            };
            if parts.len() > 3 {
                return None;
            }
            let size = i64::try_from(size).ok()?;
            let step = bound(parts.get(2))?.unwrap_or(1);
            if step == 0 {
                return None;
            }
            let (low, high) = if step > 0 { (0, size) } else { (-1, size - 1) };
            let clamp = |value: i64| {
                let value = if value < 0 { value.saturating_add(size) } else { value };
                value.clamp(low, high)
            };
            let start = bound(parts.first())?.map_or(if step > 0 { low } else { high }, clamp);
            let stop = bound(parts.get(1))?.map_or(if step > 0 { high } else { low }, clamp);
            let mut wires = Vec::new();
            let mut value = start;
            while if step > 0 { value < stop } else { value > stop } {
                wires.push(usize::try_from(value).ok()?);
                let Some(next) = value.checked_add(step) else { break };
                value = next;
            }
            Some(wires)
        })())
    }

    fn push(&mut self, op: Op) -> Result<(), ImportError> {
        if self.ops.len() >= MAX_GATES {
            return Err(too_many_gates(op.line));
        }
        self.ops.push(op);
        Ok(())
    }

    /// `qc.name(..)`, perhaps followed by `.c_if(bit, value)`.
    fn method(&mut self, statement: &[Token], mut condition: Option<Condition>, notes: &mut Notes) -> Result<(), ImportError> {
        let line = statement.first().map_or(1, |token| token.line);
        let Some(name) = statement.get(2).map(|token| token.text.clone()) else { return Ok(()) };
        if READ_ONLY.contains(&name.as_str()) {
            // `qc.draw()`, `qc.draw("mpl").savefig(..)` and the like, with
            // nothing else in the statement that changes the circuit.
            return self.other(statement);
        }
        let end = closing(statement, 3).ok_or_else(|| refused(line, "This statement"))?;
        let inner = &statement[4..end];
        match &statement[end + 1..] {
            [] => {}
            [dot, c_if, open, rest @ .., close]
                if dot.is(".") && c_if.is_word("c_if") && open.is("(") && close.is(")") && condition.is_none() =>
            {
                let parts = arguments(rest);
                let [bit, value] = parts.as_slice() else { return Err(refused(line, "This \"c_if\"")) };
                condition = Some(self.condition(bit, value, line)?);
            }
            _ => return Err(refused(line, "Chaining onto this call")),
        }

        if SIMULATOR.contains(&name.as_str()) {
            notes.add(line, "Simulator instructions such as save_statevector are ignored.");
            return self.other(inner);
        }

        let mut positional = Vec::new();
        let mut ctrl_state = None;
        for part in arguments(inner) {
            match part {
                [word, equals, value @ ..] if word.kind == Kind::Word && equals.is("=") => match word.text.as_str() {
                    "label" if matches!(value, [text] if text.kind == Kind::Str || text.is_word("None")) => {
                        let what = if name == "barrier" { "Barrier" } else { "Gate" };
                        notes.add(line, format!("{what} labels (label=) are not kept."));
                    }
                    "ctrl_state" => ctrl_state = Some(value),
                    _ => return Err(refused(line, &format!("The keyword argument \"{}\"", short(&word.text)))),
                },
                part => positional.push(part),
            }
        }

        match name.as_str() {
            "append" => return self.append(&positional, ctrl_state.is_some(), condition, line, notes),
            "barrier" => {
                self.other(inner)?;
                let mut qubits = Vec::new();
                for part in &positional {
                    match self.wires(part, true, line) {
                        Ok(wires) if qubits.len() <= CircuitDocument::MAX_ROWS * CircuitDocument::MAX_ROWS => qubits.extend(wires),
                        _ => {
                            notes.add(line, "A barrier whose qubits could not be read was left out.");
                            return Ok(());
                        }
                    }
                }
                if positional.is_empty() {
                    qubits.extend(0..self.qubits);
                }
                if condition.is_some() {
                    notes.add(line, "A barrier inside \"if_test\" or \"c_if\" is kept as an unconditional barrier.");
                }
                return push_barrier(&mut self.barriers, Barrier { line, at: self.ops.len(), qubits });
            }
            "measure_all" => {
                if !positional.is_empty() || condition.is_some() {
                    return Err(refused(line, "This form of measure_all"));
                }
                let first = self.bits;
                self.bits = self.bits.saturating_add(self.qubits);
                self.check_counts(line)?;
                // Qiskit puts a barrier across the circuit before these measurements.
                push_barrier(&mut self.barriers, Barrier { line, at: self.ops.len(), qubits: (0..self.qubits).collect() })?;
                for qubit in 0..self.qubits {
                    self.push(Op { line, gate: gates::measurement(qubit), bit: Some(first + qubit), condition })?;
                }
                return Ok(());
            }
            "measure" => {
                let [qubits, bits] = positional.as_slice() else { return Err(refused(line, "This form of measure")) };
                let qubits = self.wires(qubits, true, line)?;
                let bits = self.wires(bits, false, line)?;
                if qubits.len() != bits.len() {
                    return Err(ImportError::at(line, "The measured qubits and the bits differ in number."));
                }
                for (qubit, bit) in qubits.into_iter().zip(bits) {
                    self.push(Op { line, gate: gates::measurement(qubit), bit: Some(bit), condition })?;
                }
                return Ok(());
            }
            "reset" => {
                let [qubits] = positional.as_slice() else { return Err(refused(line, "This form of reset")) };
                for qubit in self.wires(qubits, true, line)? {
                    self.push(Op { line, gate: gates::reset(qubit), bit: None, condition })?;
                }
                return Ok(());
            }
            _ => {}
        }
        if !gates::is_standard(&name) {
            return Err(refused(line, &format!("\"{}\"", short(&name))));
        }

        // Angles come first, then qubits.
        let angle_count = match name.as_str() {
            "rx" | "ry" | "rz" | "p" | "u1" | "cp" | "cu1" | "mcp" | "rxx" | "ryy" | "rzz" | "crx" | "cry" | "crz" | "rzx" => 1,
            "u2" => 2,
            "u" | "u3" | "cu3" => 3,
            "cu" => 4,
            _ => 0,
        };
        if positional.len() <= angle_count {
            return Err(ImportError::at(line, format!("\"{name}\" is missing arguments.")));
        }
        let mut symbols = Vec::new();
        let angles = positional[..angle_count]
            .iter()
            .map(|part| self.angle(part, line, &mut symbols))
            .collect::<Result<Vec<_>, _>>()?;
        for symbol in symbols {
            notes.add(line, format!("\"{symbol}\" has no value here; it is kept as a symbol in the label."));
        }
        if positional.len() - angle_count > CircuitDocument::MAX_ROWS {
            return Err(ImportError::at(line, "This gate has too many arguments."));
        }
        let mut targets = positional[angle_count..]
            .iter()
            .map(|part| self.wires(part, true, line))
            .collect::<Result<Vec<_>, _>>()?;

        let applications: Vec<Vec<usize>> = if matches!(name.as_str(), "mcx" | "mct" | "mcp") {
            // The first argument lists the controls; they are not broadcast.
            match targets.as_mut_slice() {
                [controls, target] if target.len() == 1 && !controls.is_empty() => {
                    controls.append(target);
                    vec![std::mem::take(controls)]
                }
                _ => return Err(refused(line, &format!("This form of {name}"))),
            }
        } else {
            let times = targets.iter().map(Vec::len).max().unwrap_or(0);
            if times == 0 || targets.iter().any(|wires| wires.len() != times && wires.len() != 1) {
                return Err(ImportError::at(line, "The qubit arguments differ in number."));
            }
            (0..times)
                .map(|i| targets.iter().map(|wires| wires[if wires.len() == 1 { 0 } else { i }]).collect())
                .collect()
        };

        for wires in applications {
            let open_controls = match ctrl_state {
                Some(state) => self.open_controls(&name, &wires, state, line)?,
                None => Vec::new(),
            };
            let mut gate: GateOp = gates::gate(&name, &angles, wires, line, notes)?;
            // A box of its own shows no open control.
            if gate.operation == GateType::MultiQubit && !open_controls.is_empty() {
                let what = format!("Open controls on \"{name}\" are not supported: it is drawn as a labelled box.");
                return Err(ImportError::at(line, what));
            }
            gate.open_controls = open_controls;
            debug_assert!(gate.operation != GateType::Measurement);
            self.push(Op { line, gate, bit: None, condition })?;
        }
        Ok(())
    }

    /// `qc.append(HGate().control(2, ctrl_state=1), [0, 1, 2])`: a library gate
    /// under controls, as the exporter writes what has no method of its own.
    fn append(
        &mut self,
        positional: &[&[Token]],
        stray: bool,
        condition: Option<Condition>,
        line: usize,
        notes: &mut Notes,
    ) -> Result<(), ImportError> {
        let bad = || refused(line, "This \"append\" (only a library gate with \".control(..)\" is read)");
        let [call, qubits] = positional else { return Err(bad()) };
        if stray {
            return Err(bad());
        }
        let [class, open, rest @ ..] = *call else { return Err(bad()) };
        // A name the script has bound to something else is not the library's.
        let name = gates::library_gate(&class.text).filter(|_| {
            !self.variables.contains_key(&class.text) && !self.registers.contains_key(&class.text)
        });
        let Some(name) = name.filter(|_| open.is("(")) else { return Err(bad()) };
        let angle_count = usize::from(matches!(name, "p" | "rx" | "ry" | "rz" | "rxx" | "ryy" | "rzz"));
        // `..).control(..)`, after the angle if there is one.
        let close = (0..rest.len())
            .find(|&at| rest[at].is(")") && rest.get(at + 1).is_some_and(|next| next.is(".")))
            .ok_or_else(bad)?;
        let (angle, tail) = rest.split_at(close);
        let [_, _, control, paren, inner @ .., end] = tail else { return Err(bad()) };
        if !control.is_word("control") || !paren.is("(") || !end.is(")") || angle.is_empty() != (angle_count == 0) {
            return Err(bad());
        }
        let mut symbols = Vec::new();
        let angles = match angle_count {
            0 => Vec::new(),
            _ => vec![self.angle(angle, line, &mut symbols)?],
        };
        for symbol in symbols {
            notes.add(line, format!("\"{symbol}\" has no value here; it is kept as a symbol in the label."));
        }
        let mut count = None;
        let mut state = None;
        for part in arguments(inner) {
            match part {
                [word, equals, value @ ..] if word.is_word("ctrl_state") && equals.is("=") => state = Some(value),
                [word, equals, value @ ..] if word.is_word("num_ctrl_qubits") && equals.is("=") => count = Some(value),
                part if count.is_none() && state.is_none() => count = Some(part),
                _ => return Err(bad()),
            }
        }
        let count = match count {
            None => 1,
            Some(value) => self.integer(value).and_then(|value| usize::try_from(value).ok()).ok_or_else(bad)?,
        };
        let wires = self.wires(qubits, true, line)?;
        if count == 0 || count >= wires.len() || (1..wires.len()).any(|i| wires[..i].contains(&wires[i])) {
            return Err(ImportError::at(line, "The controls and targets of this gate do not add up."));
        }
        let open_controls = match state {
            Some(state) => self.open_state(&wires, count, state, line)?,
            None => Vec::new(),
        };
        let mut controls = wires;
        let own = controls.split_off(count);
        let mut gate = gates::add_controls(gates::gate(name, &angles, own, line, notes)?, controls);
        gate.open_controls = open_controls;
        self.push(Op { line, gate, bit: None, condition })
    }

    /// The controls a `ctrl_state` leaves open. Bit `k` of the value, or the
    /// `k`th character from the right of a bit string, belongs to control `k`.
    fn open_controls(&self, name: &str, wires: &[usize], state: &[Token], line: usize) -> Result<Vec<usize>, ImportError> {
        let bad = || refused(line, "This \"ctrl_state\"");
        let controls = match name {
            "cx" | "cnot" | "CX" | "cy" | "cz" | "ch" | "cp" | "cu1" | "cphase" | "crx" | "cry" | "crz" | "cu3" | "cu"
            | "cs" | "csdg" | "cswap" | "fredkin" | "csx" => 1,
            "ccx" | "ccz" | "toffoli" => 2,
            "c3x" | "c4x" | "mcx" | "mct" | "mcp" => wires.len().saturating_sub(1),
            _ => return Err(bad()),
        };
        if controls > wires.len() {
            return Err(bad());
        }
        self.open_state(wires, controls, state, line)
    }

    /// As [`Self::open_controls`], for the first `controls` of `wires`.
    fn open_state(&self, wires: &[usize], controls: usize, state: &[Token], line: usize) -> Result<Vec<usize>, ImportError> {
        let bad = || refused(line, "This \"ctrl_state\"");
        let closed: Vec<bool> = match state {
            [token] if token.text == "None" => vec![true; controls],
            [token] if token.kind == Kind::Str => {
                if token.text.len() != controls || !token.text.chars().all(|c| c == '0' || c == '1') {
                    return Err(bad());
                }
                token.text.chars().rev().map(|c| c == '1').collect()
            }
            _ => {
                let value = self.integer(state).and_then(|value| u128::try_from(value).ok()).ok_or_else(bad)?;
                if controls < 128 && value >> controls != 0 {
                    return Err(bad());
                }
                (0..controls).map(|k| k >= 128 || value >> k & 1 == 1).collect()
            }
        };
        let open: Vec<usize> = wires.iter().zip(closed).filter(|(_, closed)| !closed).map(|(&wire, _)| wire).collect();
        Ok(open)
    }
}
