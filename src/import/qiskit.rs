//! Read a straight-line Qiskit script as text. **Nothing is executed.**
//!
//! The reader understands one `QuantumCircuit`, its registers, integer
//! constants, the gate methods and `with qc.if_test(..)`. Imports, comments and
//! statements that only read the circuit are skipped. Everything else that
//! could change the circuit is refused with its line.

use std::collections::HashMap;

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

/// Added to refusals of constructs a static reader cannot follow.
const HINT: &str = "Run `qiskit.qasm3.dumps(qc)` and import its output instead.";

/// Circuit attributes and methods that leave it unchanged.
const READ_ONLY: [&str; 16] = [
    "draw", "depth", "size", "width", "count_ops", "num_qubits", "num_clbits", "num_nonlocal_gates", "qubits",
    "clbits", "name", "copy", "decompose", "inverse", "to_gate", "to_instruction",
];

/// Functions that may be given the circuit without changing it.
const READERS: [&str; 16] = [
    "print", "display", "transpile", "Statevector", "Operator", "DensityMatrix", "from_instruction", "from_circuit",
    "run", "circuit_drawer", "dumps", "dump", "len", "str", "repr", "execute",
];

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
    integers: HashMap<String, i64>,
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

/// The logical lines of a script, with `;` also ending a statement.
fn statements(tokens: &[Token]) -> Vec<&[Token]> {
    let mut statements = Vec::new();
    let mut depth = 0usize;
    let mut start = 0;
    for (index, token) in tokens.iter().enumerate() {
        if token.is("(") || token.is("[") || token.is("{") {
            depth += 1;
        } else if token.is(")") || token.is("]") || token.is("}") {
            depth = depth.saturating_sub(1);
        }
        if token.kind == Kind::Newline || depth == 0 && token.is(";") {
            if index > start {
                statements.push(&tokens[start..index]);
            }
            start = index + 1;
        }
    }
    if tokens.len() > start {
        statements.push(&tokens[start..]);
    }
    statements
}

pub(super) fn parse(source: &str, notes: &mut Notes) -> Result<Program, ImportError> {
    let tokens = lex(source, Language::Python)?;
    let statements = statements(&tokens);
    let mut script = Script::default();
    let base = statements.first().and_then(|statement| statement.first()).map_or(0, |token| token.indent);
    let mut at = 0;
    while let Some(&statement) = statements.get(at) {
        at += 1;
        let Some(first) = statement.first() else { continue };
        if first.indent != base {
            return Err(refused(first.line, "Indented code outside \"with ... if_test\""));
        }
        if let Some(dynamic) = statement.iter().find(|token| {
            token.kind == Kind::Word && ["exec", "eval", "globals", "locals", "getattr", "setattr", "vars"].contains(&token.text.as_str())
        }) {
            return Err(refused(dynamic.line, &format!("\"{}\"", dynamic.text)));
        }
        if first.is_word("with") {
            let (condition, body) = script.if_test(statement)?;
            if !body.is_empty() {
                script.simple(body, Some(condition), notes)?;
            } else {
                while let Some(&inner) = statements.get(at) {
                    let Some(token) = inner.first().filter(|token| token.indent > base) else { break };
                    if token.is_word("with") {
                        return Err(refused(token.line, "A nested \"with\" block"));
                    }
                    script.simple(inner, Some(condition), notes)?;
                    at += 1;
                }
            }
            continue;
        }
        script.simple(statement, None, notes)?;
    }
    if script.circuit.is_none() {
        return Err(ImportError::general("No \"QuantumCircuit(...)\" was found in this script."));
    }
    Ok(Program { qubits: script.qubits, bits: script.bits, ops: script.ops })
}

impl Script {
    /// `with qc.if_test((bit, value)):` and whatever follows on the same line.
    fn if_test<'a>(&self, statement: &'a [Token]) -> Result<(Condition, &'a [Token]), ImportError> {
        let line = statement.first().map_or(1, |token| token.line);
        let is_circuit = statement.get(1).is_some_and(|token| Some(&token.text) == self.circuit.as_ref());
        let is_if_test = statement.get(2).is_some_and(|token| token.is("."))
            && statement.get(3).is_some_and(|token| token.is_word("if_test"))
            && statement.get(4).is_some_and(|token| token.is("("));
        let end = (is_circuit && is_if_test).then(|| closing(statement, 4)).flatten();
        let Some(end) = end.filter(|&end| statement.get(end + 1).is_some_and(|token| token.is(":"))) else {
            return Err(refused(line, "A \"with\" block other than \"with qc.if_test((bit, 1)):\""));
        };
        let outer = arguments(&statement[5..end]);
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
        if statement.iter().all(|token| token.kind == Kind::Str) || first.is_word("pass") {
            return Ok(());
        }
        // A bare name, as a notebook cell uses to show the circuit.
        if statement.len() == 1 && first.kind == Kind::Word && Some(&first.text) == self.circuit.as_ref() {
            return Ok(());
        }
        if first.is_word("import") || first.is_word("from") {
            return Ok(());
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

        let circuit_call = self.circuit.as_ref().is_some_and(|circuit| {
            &first.text == circuit
                && statement.get(1).is_some_and(|token| token.is("."))
                && statement.get(3).is_some_and(|token| token.is("("))
        });
        if circuit_call {
            return self.method(statement, condition, notes);
        }
        if condition.is_some() && !first.is_word("print") {
            return Err(refused(line, "Anything but gate calls inside \"if_test\""));
        }

        // The first `=` outside brackets makes this an assignment.
        let mut depth = 0usize;
        let assignment = statement.iter().position(|token| {
            if token.is("(") || token.is("[") || token.is("{") {
                depth += 1;
            } else if token.is(")") || token.is("]") || token.is("}") {
                depth = depth.saturating_sub(1);
            }
            depth == 0 && ["=", "+=", "-=", "*=", "/="].iter().any(|op| token.is(op))
        });
        // `&=`, `|=` and the like are two tokens ending in `=`.
        let Some(assignment) = assignment else { return self.other(statement) };
        let (target, value) = (&statement[..assignment], &statement[assignment + 1..]);
        let plain = statement[assignment].is("=");
        if let [name] = target {
            if plain && name.kind == Kind::Word {
                return self.assign(&name.text, value, line, notes);
            }
        }
        let touches = |token: &Token| {
            token.kind == Kind::Word && (Some(&token.text) == self.circuit.as_ref() || self.registers.contains_key(&token.text))
        };
        if target.iter().any(touches) {
            let attribute = target.get(2).map(|token| token.text.as_str());
            match attribute {
                Some("global_phase") => notes.add(line, "Global phase is ignored."),
                Some("name") => {}
                _ => return Err(refused(line, "Changing the circuit this way")),
            }
            return Ok(());
        }
        for token in target.iter().filter(|token| token.kind == Kind::Word) {
            self.integers.remove(&token.text);
        }
        self.other(value)
    }

    /// A statement that must leave the circuit alone.
    fn other(&self, statement: &[Token]) -> Result<(), ImportError> {
        const MUTATORS: [&str; 30] = [
            "h", "x", "y", "z", "s", "t", "sdg", "tdg", "rx", "ry", "rz", "p", "u", "cx", "cz", "ccx", "mcx", "swap",
            "cp", "rxx", "ryy", "rzz", "measure", "measure_all", "reset", "append", "compose", "initialize",
            "unitary", "barrier",
        ];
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
            let called = statement.get(index + 3).is_some_and(|next| next.is("("));
            if Some(&token.text) == self.circuit.as_ref() {
                let read_only = method.is_some_and(|method| READ_ONLY.contains(&method.text.as_str()));
                let given = method.is_none()
                    && calls.last().copied().flatten().is_some_and(|call| READERS.contains(&call));
                if !(read_only || given) {
                    return Err(refused(token.line, "Using the circuit this way"));
                }
            } else if self.circuit.is_some() && called && method.is_some_and(|method| MUTATORS.contains(&method.text.as_str())) {
                return Err(refused(token.line, &format!("A gate on \"{}\", which is not the circuit,", short(&token.text))));
            }
        }
        Ok(())
    }

    fn assign(&mut self, name: &str, value: &[Token], line: usize, notes: &mut Notes) -> Result<(), ImportError> {
        let call = whole_call(value);
        let register = |kind: &str| match kind {
            "QuantumRegister" | "AncillaRegister" => Some(true),
            "ClassicalRegister" => Some(false),
            _ => None,
        };
        if Some(name) == self.circuit.as_deref() {
            return Err(refused(line, "Building a second circuit, or replacing the first,"));
        }
        if self.registers.get(name).is_some_and(|register| register.offset.is_some()) {
            return Err(refused(line, "Replacing a register of the circuit"));
        }
        self.integers.remove(name);
        self.registers.remove(name);
        if let Some((call, inner)) = call {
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
        match self.integer(value) {
            Some(number) => {
                self.integers.insert(name.to_string(), number);
                Ok(())
            }
            None => self.other(value),
        }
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
            Kind::Word => self.integers.get(&token.text).copied(),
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
            // `qc.draw()`, `qc.draw("mpl").savefig(..)` and the like.
            return Ok(());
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

        let mut positional = Vec::new();
        let mut ctrl_state = None;
        for part in arguments(inner) {
            match part {
                [word, equals, value @ ..] if word.kind == Kind::Word && equals.is("=") => match word.text.as_str() {
                    "label" => {}
                    "ctrl_state" => ctrl_state = Some(value),
                    _ => return Err(refused(line, &format!("The keyword argument \"{}\"", short(&word.text)))),
                },
                part => positional.push(part),
            }
        }

        match name.as_str() {
            "barrier" => {
                notes.add(line, "Barriers are ignored.");
                return Ok(());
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
        let angles =
            positional[..angle_count].iter().map(|part| angle_text(part, line)).collect::<Result<Vec<_>, _>>()?;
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
