//! Read a straight-line Qiskit script as text. **Nothing is executed.**
//!
//! The reader understands one `QuantumCircuit`, its registers, simple variable
//! assignments, the gate methods and `with qc.if_test(..)`. Imports, comments
//! and statements that only read the circuit are skipped. What it may do with
//! the circuit is listed; anything else is refused with its line.

use std::collections::{HashMap, HashSet};

use super::{
    ImportError, MAX_GATES, Notes,
    builder::{Condition, GateOp, Op, Program, too_many_gates, too_many_wires},
    gates,
    lex::{Kind, Language, Token, angle_text, lex, short},
};
use crate::{models::CircuitDocument, utils::GateType};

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
];

/// Of those, the ones that return another circuit.
const PRODUCERS: &[&str] = &["copy", "decompose", "inverse", "assign_parameters", "reverse_bits", "control", "power"];

/// Simulator instructions, which add nothing to the circuit's gates.
const SIMULATOR: &[&str] = &["save_statevector", "save_unitary", "save_density_matrix"];

/// Functions that may be given the circuit without changing it.
const READERS: &[&str] = &[
    "print", "display", "transpile", "Statevector", "Operator", "DensityMatrix", "from_instruction", "from_circuit",
    "run", "circuit_drawer", "dumps", "dump", "len", "str", "repr", "execute", "get_counts", "get_statevector",
    "get_unitary", "get_memory",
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
    Expression(String),
    /// A named parameter with no value.
    Symbol,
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
    qubits: usize,
    bits: usize,
    ops: Vec<Op>,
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
    // Notebook magics are not read, so one must not touch the circuit.
    let prefix = format!("{circuit}.");
    let magic = source.lines().position(|line| line.trim_start().starts_with(['%', '!']) && line.contains(&prefix));
    if let Some(line) = magic {
        return Err(refused(line + 1, "A notebook magic that uses the circuit"));
    }
    Ok(Program { qubits: script.qubits, bits: script.bits, ops: script.ops })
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
        // An f-string runs what is between its braces.
        if let Some(circuit) = &self.circuit {
            let opening = format!("{{{circuit}.");
            for token in statement.iter().filter(|token| token.kind == Kind::Str) {
                let runs = token.text.split(&opening).skip(1).any(|rest| {
                    let method: String = rest.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
                    !READ_ONLY.contains(&method.as_str())
                });
                if runs {
                    return Err(refused(token.line, "Using the circuit inside a string"));
                }
            }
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
                target = &target[..1];
            }
        }

        let plain = assigned.iter().all(|&index| statement[index].is("="));
        if plain && assigned.len() > 1 {
            // `a = b = value`.
            let mut start = 0;
            for &index in &assigned {
                let [name] = &statement[start..index] else { return Err(refused(line, "This chained assignment")) };
                if name.kind != Kind::Word || value.iter().any(|t| t.kind == Kind::Word && t.text.ends_with("Register")) {
                    return Err(refused(line, "This chained assignment"));
                }
                self.assign(&name.text, value, line, notes)?;
                start = index + 1;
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
        if plain && simple_names && names.len() > 1 && names.len() == values.len() {
            let bindings: Vec<Binding> = values.iter().map(|value| self.binding(value, line)).collect();
            for ((name, value), binding) in names.iter().zip(&values).zip(bindings) {
                let [name] = name else { continue };
                self.rebind(&name.text, line)?;
                self.other(value)?;
                self.variables.insert(name.text.clone(), binding);
            }
            return Ok(());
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
                "name" if plain => {}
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
            let constant = numeric && original.text == bound.text && ["pi", "tau", "e"].contains(&bound.text.as_str());
            if !constant {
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
        let mut out: Vec<Token> = Vec::new();
        let mut index = 0;
        while let Some(token) = tokens.get(index) {
            index += 1;
            if token.is("^") {
                return Err(ImportError::at(line, "\"^\" means exclusive or in Python; write ** for a power."));
            }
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
                if !FUNCTIONS.contains(&token.text.as_str()) {
                    let name = short(&token.text);
                    return Err(ImportError::at(line, format!("\"{name}(..)\" cannot be worked out in an angle.")));
                }
                out.push(token.clone());
                continue;
            }
            let mut value = token.clone();
            let constant = ["pi", "tau", "e"].contains(&token.text.as_str());
            match self.variables.get(&token.text) {
                Some(&Binding::Integer(number)) => {
                    value.kind = Kind::Number;
                    value.text = if number < 0 { format!("({number})") } else { number.to_string() };
                }
                Some(Binding::Expression(text)) => {
                    value.kind = Kind::Number;
                    value.text.clone_from(text);
                }
                Some(Binding::Unknown) => {
                    let name = short(&token.text);
                    return Err(ImportError::at(line, format!("The value of \"{name}\" cannot be worked out.")));
                }
                Some(Binding::Symbol) => symbols.push(short(&token.text)),
                None if constant => {}
                None => symbols.push(short(&token.text)),
            }
            out.push(value);
            if out.iter().map(|token| token.text.len()).sum::<usize>() > MAX_EXPRESSION_CHARS {
                return Err(too_long());
            }
        }
        // A name on its own needs no brackets around its value.
        if let ([_], [value]) = (tokens, out.as_mut_slice()) {
            if let Some(inner) = value.text.strip_prefix('(').and_then(|text| text.strip_suffix(')')) {
                value.text = inner.to_string();
            }
        }
        angle_text(&out, line)
    }

    /// What `name = value` leaves in `name`.
    fn binding(&self, value: &[Token], line: usize) -> Binding {
        if let Some(number) = self.integer(value) {
            return Binding::Integer(number);
        }
        if whole_call(value).is_some_and(|(call, _)| call == "Parameter") {
            return Binding::Symbol;
        }
        match self.angle(value, line, &mut Vec::new()) {
            Ok(text) => {
                let atom = text.chars().all(|c| c.is_alphanumeric() || c == '.' || c == '_');
                Binding::Expression(if atom { text } else { format!("({text})") })
            }
            Err(_) => Binding::Unknown,
        }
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

    /// A statement that must leave the circuit alone.
    fn other(&self, statement: &[Token]) -> Result<(), ImportError> {
        // The enclosing calls' names, one entry per open bracket.
        let mut calls: Vec<Option<&str>> = Vec::new();
        for (index, token) in statement.iter().enumerate() {
            if token.is("(") {
                let name = index.checked_sub(1).and_then(|before| statement.get(before));
                calls.push(name.filter(|name| name.kind == Kind::Word).map(|name| name.text.as_str()));
                continue;
            }
            if token.is("[") || token.is("{") {
                calls.push(calls.last().copied().flatten());
                continue;
            }
            if token.is(")") || token.is("]") || token.is("}") {
                calls.pop();
                continue;
            }
            if token.kind != Kind::Word || index > 0 && statement[index - 1].is(".") {
                continue;
            }
            let method = statement.get(index + 1).filter(|next| next.is(".")).and_then(|_| statement.get(index + 2));
            let method = method.map(|method| method.text.as_str());
            if Some(&token.text) == self.circuit.as_ref() {
                let allowed = match method {
                    // Their contents must not be changed through them either.
                    Some("qubits" | "clbits" | "parameters" | "metadata" | "layout") => {
                        !statement.get(index + 3).is_some_and(|next| next.is("."))
                    }
                    Some(method) => READ_ONLY.contains(&method),
                    None => calls.last().copied().flatten().is_some_and(|call| READERS.contains(&call)),
                };
                if !allowed {
                    return Err(refused(token.line, "Using the circuit this way"));
                }
            } else if self.derived.contains(&token.text) {
                if method.is_some_and(|method| !READ_ONLY.contains(&method) && !SIMULATOR.contains(&method)) {
                    let name = short(&token.text);
                    return Err(refused(token.line, &format!("Changing \"{name}\", another circuit,")));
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
        let binding = self.binding(value, line);
        let derived = self.is_derived(value);
        self.rebind(name, line)?;
        let register = |kind: &str| match kind {
            "QuantumRegister" | "AncillaRegister" => Some(true),
            "ClassicalRegister" => Some(false),
            _ => None,
        };
        if let Some((call, inner)) = whole_call(value) {
            if call == "QuantumCircuit" {
                return self.create(name, inner, line, notes);
            }
            if let Some(quantum) = register(call) {
                let parts = arguments(inner);
                let size = parts.first().map(|&part| match part {
                    [word, equals, rest @ ..] if word.is_word("size") && equals.is("=") => rest,
                    part => part,
                });
                let size = size.and_then(|size| self.integer(size));
                let limit = if quantum { CircuitDocument::MAX_ROWS } else { MAX_BITS };
                let size = size.and_then(|size| usize::try_from(size).ok()).filter(|&size| size <= limit);
                let Some(size) = size else {
                    return Err(ImportError::at(line, format!("A register needs a whole number of at most {limit}.")));
                };
                self.registers.insert(name.to_string(), Declared { quantum, size, offset: None });
                return Ok(());
            }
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
            Kind::Word => match self.variables.get(&token.text) {
                Some(&Binding::Integer(number)) => Some(number),
                _ => None,
            },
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
                    [open, inner @ .., close] if open.is("[") && close.is("]") => Ok(vec![index(inner, count)?]),
                    _ => Err(bad()),
                }
            }
            [name] if self.register(&name.text, quantum).is_some() => {
                let register = self.register(&name.text, quantum).ok_or_else(bad)?;
                Ok((register.offset..register.offset + register.size).collect())
            }
            [name, open, inner @ .., close] if open.is("[") && close.is("]") => {
                let register = self.register(&name.text, quantum).ok_or_else(bad)?;
                Ok(vec![register.offset + index(inner, register.size)?])
            }
            _ => Ok(vec![index(tokens, count)?]),
        }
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
                        notes.add(line, "Gate labels (label=) are not kept.");
                    }
                    "ctrl_state" => ctrl_state = Some(value),
                    _ => return Err(refused(line, &format!("The keyword argument \"{}\"", short(&word.text)))),
                },
                part => positional.push(part),
            }
        }

        match name.as_str() {
            "barrier" => {
                notes.add(line, "Barriers are ignored.");
                return self.other(inner);
            }
            "measure_all" => {
                if !positional.is_empty() || condition.is_some() {
                    return Err(refused(line, "This form of measure_all"));
                }
                let first = self.bits;
                self.bits = self.bits.saturating_add(self.qubits);
                self.check_counts(line)?;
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
            "rx" | "ry" | "rz" | "p" | "u1" | "cp" | "cu1" | "rxx" | "ryy" | "rzz" | "crx" | "cry" | "crz" | "rzx" => 1,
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

        let applications: Vec<Vec<usize>> = if matches!(name.as_str(), "mcx" | "mct") {
            // The first argument lists the controls; they are not broadcast.
            match targets.as_mut_slice() {
                [controls, target] if target.len() == 1 && !controls.is_empty() => {
                    controls.append(target);
                    vec![std::mem::take(controls)]
                }
                _ => return Err(refused(line, "This form of mcx")),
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
            gate.open_controls = open_controls;
            debug_assert!(gate.operation != GateType::Measurement);
            self.push(Op { line, gate, bit: None, condition })?;
        }
        Ok(())
    }

    /// The controls a `ctrl_state` leaves open. Bit `k` of the value, or the
    /// `k`th character from the right of a bit string, belongs to control `k`.
    fn open_controls(&self, name: &str, wires: &[usize], state: &[Token], line: usize) -> Result<Vec<usize>, ImportError> {
        let bad = || refused(line, "This \"ctrl_state\"");
        let controls = match name {
            "cx" | "cnot" | "CX" | "cy" | "cz" | "ch" | "cp" | "cu1" | "cphase" | "crx" | "cry" | "crz" | "cu3" | "cu"
            | "cswap" | "csx" => 1,
            "ccx" | "ccz" | "toffoli" => 2,
            "c3x" | "c4x" | "mcx" | "mct" => wires.len().saturating_sub(1),
            _ => return Err(bad()),
        };
        if controls > wires.len() {
            return Err(bad());
        }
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
        // These are drawn as boxes, which cannot show an open control.
        let boxed = matches!(name, "cy" | "ch" | "crx" | "cry" | "crz" | "cu3" | "cu" | "cswap" | "csx" | "ccz");
        if boxed && !open.is_empty() {
            let what = format!("Open controls on \"{name}\" are not supported: it is drawn as a labelled box.");
            return Err(ImportError::at(line, what));
        }
        Ok(open)
    }
}
