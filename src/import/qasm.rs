//! Read OpenQASM 2.0 and 3: registers, standard gates with `ctrl`, `negctrl`
//! and `inv` modifiers, measurements, `reset`, `barrier` and `if` on one bit.

use std::collections::{HashMap, HashSet};

use super::{
    ImportError, MAX_GATES, Notes,
    builder::{Barrier, Condition, Op, Program, push_barrier, too_many_gates, too_many_wires},
    gates,
    lex::{Kind, Language, Token, angle_text, lex, short},
};
use crate::{models::CircuitDocument, qiskit_export::parse_angle, utils::GateType};

/// Most classical bits that may be declared.
const MAX_BITS: usize = 1_000;
/// Most modifiers, angles or operands in one statement.
const MAX_ITEMS: usize = CircuitDocument::MAX_ROWS + 1;
/// Standard names that Qiskit's dumpers define in the file because the
/// included library lacks them. A definition of any other standard name is the
/// source's own gate.
const QISKIT_DEFINED: [&str; 14] =
    ["rxx", "ryy", "rzz", "rzx", "sxdg", "iswap", "dcx", "ecr", "ccz", "mcx", "csx", "cu3", "c3x", "c4x"];

/// Longer definitions of `mcx`, one a line.
const MCX_DEFINITIONS: &str = include_str!("mcx.qasm");

/// The names of [`QISKIT_DEFINED`] that become gates of the editor, so whose
/// definitions must be one of [`LIBRARY`]'s.
const COMPARED: [&str; 6] = ["rxx", "ryy", "rzz", "mcx", "c3x", "c4x"];

/// Definitions of standard gates as `qelib1.inc` and Qiskit's dumpers write
/// them, as `(name, header, body)`.
const LIBRARY: &[(&str, &str, &str)] = &[
    ("u3", "(a,b,c) q", "U(a,b,c) q;"),
    ("u2", "(a,b) q", "U(pi/2,a,b) q;"),
    ("u1", "(a) q", "U(0,0,a) q;"),
    ("cx", "c,t", "CX c,t;"),
    ("id", "a", "U(0,0,0) a;"),
    ("u", "(a,b,c) q", "U(a,b,c) q;"),
    ("p", "(a) q", "U(0,0,a) q;"),
    ("x", "a", "u3(pi,0,pi) a;"),
    ("y", "a", "u3(pi,pi/2,pi/2) a;"),
    ("z", "a", "u1(pi) a;"),
    ("h", "a", "u2(0,pi) a;"),
    ("s", "a", "u1(pi/2) a;"),
    ("sdg", "a", "u1(-pi/2) a;"),
    ("t", "a", "u1(pi/4) a;"),
    ("tdg", "a", "u1(-pi/4) a;"),
    ("rx", "(t) a", "u3(t,-pi/2,pi/2) a;"),
    ("ry", "(t) a", "u3(t,0,0) a;"),
    ("rz", "(f) a", "u1(f) a;"),
    ("sx", "a", "sdg a; h a; sdg a;"),
    ("sxdg", "a", "s a; h a; s a;"),
    ("cz", "a,b", "h b; cx a,b; h b;"),
    ("cy", "a,b", "sdg b; cx a,b; s b;"),
    ("swap", "a,b", "cx a,b; cx b,a; cx a,b;"),
    ("ch", "a,b", "h b; sdg b; cx a,b; h b; t b; cx a,b; t b; h b; s b; x b; s a;"),
    (
        "ccx",
        "a,b,c",
        "h c; cx b,c; tdg c; cx a,c; t c; cx b,c; tdg c; cx a,c; t b; t c; h c; cx a,b; t a; tdg b; cx a,b;",
    ),
    ("cswap", "a,b,c", "cx c,b; ccx a,b,c; cx c,b;"),
    ("crx", "(l) a,b", "u1(pi/2) b; cx a,b; u3(-l/2,0,0) b; cx a,b; u3(l/2,-pi/2,0) b;"),
    ("cry", "(l) a,b", "ry(l/2) b; cx a,b; ry(-l/2) b; cx a,b;"),
    ("crz", "(l) a,b", "rz(l/2) b; cx a,b; rz(-l/2) b; cx a,b;"),
    ("cu1", "(l) a,b", "u1(l/2) a; cx a,b; u1(-l/2) b; cx a,b; u1(l/2) b;"),
    ("cp", "(l) a,b", "p(l/2) a; cx a,b; p(-l/2) b; cx a,b; p(l/2) b;"),
    (
        "cu3",
        "(a,b,l) c,t",
        "u1((l+b)/2) c; u1((l-b)/2) t; cx c,t; u3(-a/2,0,-(b+l)/2) t; cx c,t; u3(a/2,b,0) t;",
    ),
    ("csx", "a,b", "h b; cu1(pi/2) a,b; h b;"),
    (
        "cu",
        "(a,b,l,g) c,t",
        "p(g) c; p((l+b)/2) c; p((l-b)/2) t; cx c,t; u(-a/2,0,-(b+l)/2) t; cx c,t; u(a/2,b,0) t;",
    ),
    ("rxx", "(t) a,b", "u3(pi/2,t,0) a; h b; cx a,b; u1(-t) b; cx a,b; h b; u2(-pi,pi-t) a;"),
    ("rxx", "(t) a,b", "h a; h b; cx a,b; rz(t) b; cx a,b; h b; h a;"),
    ("rxx", "(t) a,b", "h a; h b; cx a,b; rz(t) b; cx a,b; h a; h b;"),
    ("ryy", "(t) a,b", "sxdg a; sxdg b; cx a,b; rz(t) b; cx a,b; sx a; sx b;"),
    ("ryy", "(t) a,b", "rx(pi/2) a; rx(pi/2) b; cx a,b; rz(t) b; cx a,b; rx(-pi/2) a; rx(-pi/2) b;"),
    ("rzz", "(t) a,b", "cx a,b; u1(t) b; cx a,b;"),
    ("rzz", "(t) a,b", "cx a,b; rz(t) b; cx a,b;"),
    (
        "c4x",
        "a,b,c,d,e",
        "h e; cu1(pi/2) d,e; h e; c3x a,b,c,d; h e; cu1(-pi/2) d,e; h e; c3x a,b,c,d; c3sqrtx a,b,c,e;",
    ),
    (
        "c3sqrtx",
        "a,b,c,d",
        "h d; cu1(pi/8) a,d; h d; cx a,b; h d; cu1(-pi/8) b,d; h d; cx a,b; h d; cu1(pi/8) b,d; h d; cx b,c; h d; \
         cu1(-pi/8) c,d; h d; cx a,c; h d; cu1(pi/8) c,d; h d; cx b,c; h d; cu1(-pi/8) c,d; h d; cx a,c; h d; \
         cu1(pi/8) c,d; h d;",
    ),
    (
        "c3x",
        "a,b,c,d",
        "h d; p(pi/8) a; p(pi/8) b; p(pi/8) c; p(pi/8) d; cx a,b; p(-pi/8) b; cx a,b; cx b,c; p(-pi/8) c; cx a,c; \
         p(pi/8) c; cx b,c; p(-pi/8) c; cx a,c; cx c,d; p(-pi/8) d; cx b,d; p(pi/8) d; cx c,d; p(-pi/8) d; cx a,d; \
         p(pi/8) d; cx c,d; p(-pi/8) d; cx b,d; p(pi/8) d; cx c,d; p(-pi/8) d; cx a,d; h d;",
    ),
];

/// A definition's tokens with its parameters and qubits numbered.
fn canonical(header: &[Token], body: &[Token]) -> String {
    let close = header.iter().position(|token| token.is(")"));
    let split = close.map_or(0, |close| close + 1);
    let names = |part: &[Token]| -> Vec<String> {
        part.iter().filter(|token| token.kind == Kind::Word).map(|token| token.text.clone()).collect()
    };
    let parameters = names(header.get(..split).unwrap_or_default());
    let qubits = names(header.get(split..).unwrap_or_default());
    let mut out = format!("{} {}", parameters.len(), qubits.len());
    let mut first = true;
    for token in body {
        let formal = |list: &[String]| list.iter().position(|name| token.kind == Kind::Word && *name == token.text);
        out.push(' ');
        // The first word of a statement names a gate.
        match (first, formal(&parameters), formal(&qubits)) {
            (false, Some(index), _) => out.push_str(&format!("%p{index}")),
            (false, None, Some(index)) => out.push_str(&format!("%q{index}")),
            _ => out.push_str(&token.text),
        }
        first = token.is(";");
    }
    out
}

#[derive(Clone, Copy)]
struct Register {
    offset: usize,
    size: usize,
}

/// One gate or measurement argument: a whole register, or a single element.
struct Argument {
    wires: Vec<usize>,
    whole: bool,
}

/// A definition that is a standard controlled gate with some controls open, as
/// Qiskit writes them: `cx_o0`, `ccx_o2` and so on.
struct OpenGate {
    base: &'static str,
    /// Per control, `false` when it is open.
    closed: Vec<bool>,
    /// The angle written into the body instead of a parameter.
    angle: Option<String>,
}

#[derive(Default)]
struct Parser {
    tokens: Vec<Token>,
    at: usize,
    qubits: HashMap<String, Register>,
    bits: HashMap<String, Register>,
    qubit_count: usize,
    bit_count: usize,
    defined: HashSet<String>,
    /// Definitions that repeat a library's, so are read as the standard gate.
    stock: HashSet<String>,
    open_gates: HashMap<String, OpenGate>,
    /// OpenQASM 2, where `^` is a power. In OpenQASM 3 it is exclusive or.
    version_2: bool,
    ops: Vec<Op>,
    barriers: Vec<Barrier>,
}

pub(super) fn parse(source: &str, notes: &mut Notes) -> Result<Program, ImportError> {
    let mut parser = Parser { tokens: lex(source, Language::Qasm)?, ..Default::default() };
    while parser.at < parser.tokens.len() {
        parser.statement(None, notes)?;
    }
    Ok(Program { qubits: parser.qubit_count, bits: parser.bit_count, ops: parser.ops, barriers: parser.barriers })
}

impl Parser {
    fn line(&self) -> usize {
        self.tokens.get(self.at).or_else(|| self.tokens.last()).map_or(1, |token| token.line)
    }

    fn peek_is(&self, punct: &str) -> bool {
        self.tokens.get(self.at).is_some_and(|token| token.is(punct))
    }

    fn eat(&mut self, punct: &str) -> bool {
        let found = self.peek_is(punct);
        if found {
            self.at += 1;
        }
        found
    }

    fn next(&mut self) -> Result<Token, ImportError> {
        let token = self.tokens.get(self.at).cloned();
        self.at += 1;
        token.ok_or_else(|| ImportError::at(self.line(), "The program ends in the middle of a statement."))
    }

    fn expect(&mut self, punct: &str) -> Result<(), ImportError> {
        let line = self.line();
        if self.eat(punct) { Ok(()) } else { Err(ImportError::at(line, format!("Expected \"{punct}\"."))) }
    }

    fn word(&mut self) -> Result<String, ImportError> {
        let token = self.next()?;
        if token.kind == Kind::Word {
            Ok(token.text)
        } else {
            Err(ImportError::at(token.line, format!("Expected a name, not \"{}\".", short(&token.text))))
        }
    }

    /// A non-negative integer no larger than `limit`.
    fn integer(&mut self) -> Result<usize, ImportError> {
        let token = self.next()?;
        let value = (token.kind == Kind::Number).then(|| token.text.parse::<usize>().ok()).flatten();
        value.ok_or_else(|| ImportError::at(token.line, "Expected a whole number of a sensible size."))
    }

    /// Skip the rest of a statement, including its `;`.
    fn skip_statement(&mut self) -> Result<(), ImportError> {
        while !self.next()?.is(";") {}
        Ok(())
    }

    fn skip_line(&mut self, line: usize) {
        while self.tokens.get(self.at).is_some_and(|token| token.line == line) {
            self.at += 1;
        }
    }

    /// The tokens up to the matching `close`, which is consumed. The opening
    /// bracket has already been read.
    fn group(&mut self, open: &str, close: &str) -> Result<Vec<Token>, ImportError> {
        let start = self.at;
        let mut depth = 0usize;
        loop {
            let token = self.next()?;
            if token.is(open) {
                depth += 1;
            } else if token.is(close) {
                let Some(less) = depth.checked_sub(1) else {
                    return Ok(self.tokens.get(start..self.at - 1).unwrap_or_default().to_vec());
                };
                depth = less;
            }
        }
    }

    fn statement(&mut self, condition: Option<Condition>, notes: &mut Notes) -> Result<(), ImportError> {
        let line = self.line();
        let token = self.next()?;
        if token.is("@") || token.is("#") && self.tokens.get(self.at).is_some_and(|token| token.is_word("pragma")) {
            notes.add(line, "Pragmas and annotations are ignored.");
            self.skip_line(line);
            return Ok(());
        }
        if token.is(";") {
            return Ok(());
        }
        if token.kind != Kind::Word {
            return Err(ImportError::at(line, format!("Unexpected \"{}\".", short(&token.text))));
        }
        let name = token.text;
        let declaration = ["OPENQASM", "include", "qreg", "creg", "qubit", "bit", "gate", "opaque", "if"];
        if condition.is_some() && declaration.contains(&name.as_str()) {
            return Err(ImportError::at(line, format!("\"{name}\" is not supported inside \"if\".")));
        }
        match name.as_str() {
            "OPENQASM" => {
                let version = self.next()?;
                if !["2", "2.0", "3", "3.0", "3.1"].contains(&version.text.as_str()) {
                    return Err(ImportError::at(line, "Only OpenQASM 2.0 and 3 can be imported."));
                }
                self.version_2 = version.text.starts_with('2');
                self.expect(";")
            }
            "include" => {
                let file = self.next()?;
                let library = file.text.strip_prefix("./").unwrap_or(&file.text);
                if file.kind != Kind::Str || !["stdgates.inc", "qelib1.inc"].contains(&library) {
                    return Err(ImportError::at(line, "Only stdgates.inc and qelib1.inc can be included."));
                }
                self.expect(";")
            }
            "pragma" => {
                notes.add(line, "Pragmas and annotations are ignored.");
                self.skip_line(line);
                Ok(())
            }
            "qreg" | "creg" => {
                let register = self.word()?;
                let size = if self.eat("[") {
                    let size = self.integer()?;
                    self.expect("]")?;
                    size
                } else {
                    1
                };
                self.declare(register, size, name == "qreg", line)?;
                self.expect(";")
            }
            "qubit" | "bit" => self.declaration(name == "qubit", line),
            "gate" => {
                let defined = self.word()?;
                let mut header = Vec::new();
                loop {
                    let token = self.next()?;
                    if token.is("{") {
                        break;
                    }
                    header.push(token);
                }
                let body = self.group("{", "}")?;
                let recognised = open_gate(&defined, &header, &body)
                    .filter(|gate| !self.is_own("x") && !self.is_own(gate.base));
                // A copy of a library's definition means what the library's does.
                let stock = self.is_stock(&defined, &header, &body);
                let compared = COMPARED.contains(&defined.as_str());
                if QISKIT_DEFINED.contains(&defined.as_str()) && (stock || !compared) {
                    notes.add_first(line, format!("The definition of \"{}\" is ignored; the standard gate is used.", short(&defined)));
                }
                if !self.defined.insert(defined.clone()) {
                    return Err(ImportError::at(line, format!("\"{}\" is defined twice.", short(&defined))));
                }
                if stock {
                    self.stock.insert(defined.clone());
                }
                if let Some(gate) = recognised {
                    self.open_gates.insert(defined, gate);
                }
                Ok(())
            }
            "opaque" => {
                let defined = self.word()?;
                self.defined.insert(defined);
                self.skip_statement()
            }
            "barrier" => self.barrier(line, condition, notes),
            "delay" => {
                notes.add(line, "Delays are ignored.");
                self.skip_statement()
            }
            "gphase" => {
                notes.add(line, "Global phase is ignored.");
                self.skip_statement()
            }
            "reset" => {
                let argument = self.argument(true)?;
                self.expect(";")?;
                for qubit in argument.wires {
                    self.push(Op { line, gate: gates::reset(qubit), bit: None, condition })?;
                }
                Ok(())
            }
            "measure" => {
                let source = self.argument(true)?;
                let destination = if self.eat("->") { Some(self.argument(false)?) } else { None };
                self.expect(";")?;
                self.measure(source, destination, line, condition)
            }
            "if" => self.conditional(line, notes),
            "for" | "while" | "def" | "defcal" | "defcalgrammar" | "cal" | "box" | "let" | "const" | "input"
            | "output" | "int" | "uint" | "float" | "angle" | "bool" | "duration" | "stretch" | "complex" | "array"
            | "return" | "extern" | "switch" | "break" | "continue" | "end" | "else" => {
                Err(ImportError::at(line, format!("\"{name}\" is not supported; only straight-line circuits can be imported.")))
            }
            _ if self.bits.contains_key(&name) => {
                // `c[0] = measure q[0];`
                self.at -= 1;
                let destination = self.argument(false)?;
                self.expect("=")?;
                if !self.tokens.get(self.at).is_some_and(|token| token.is_word("measure")) {
                    return Err(ImportError::at(line, "Only a measurement can be assigned to a bit."));
                }
                self.at += 1;
                let source = self.argument(true)?;
                self.expect(";")?;
                self.measure(source, Some(destination), line, condition)
            }
            _ => self.call(name, line, condition, notes),
        }
    }

    /// Whether `name` is a gate the source defines itself, not one to read as
    /// the standard gate.
    fn is_own(&self, name: &str) -> bool {
        self.defined.contains(name)
            && !self.stock.contains(name)
            && (!QISKIT_DEFINED.contains(&name) || COMPARED.contains(&name))
    }

    /// Whether a definition is one of [`LIBRARY`]'s, up to the names of its
    /// parameters and qubits, using no gate the source redefined.
    fn is_stock(&self, name: &str, header: &[Token], body: &[Token]) -> bool {
        let longer = MCX_DEFINITIONS.lines().filter_map(|line| {
            let (header, rest) = line.strip_prefix("gate mcx ")?.split_once('{')?;
            Some(("mcx", header, rest.rsplit_once('}')?.0))
        });
        // `mcx` on three controls is written as the library's `c3x`.
        let stock = LIBRARY.iter().map(|&(known, header, body)| (known, header, body));
        let mcx = LIBRARY.iter().filter(|entry| entry.0 == "c3x").map(|&(_, header, body)| ("mcx", header, body));
        let known: Vec<_> = stock.chain(mcx).chain(longer).filter(|entry| entry.0 == name).collect();
        if known.is_empty() {
            return false;
        }
        let calls = body.split(|token| token.is(";")).filter_map(<[Token]>::first);
        if calls.into_iter().any(|call| self.is_own(&call.text)) {
            return false;
        }
        let written = canonical(header, body);
        known.iter().any(|&(_, header, body)| {
            let read = |text| lex(text, Language::Qasm).unwrap_or_default();
            canonical(&read(header), &read(body)) == written
        })
    }

    /// An angle expression, as label text.
    fn angle(&self, tokens: &[Token], line: usize, notes: &mut Notes) -> Result<String, ImportError> {
        if !self.version_2 && tokens.iter().any(|token| token.is("^")) {
            return Err(ImportError::at(line, "\"^\" means exclusive or in OpenQASM 3; write ** for a power."));
        }
        for (index, token) in tokens.iter().enumerate() {
            let called = tokens.get(index + 1).is_some_and(|next| next.is("("));
            let constant = ["pi", "π", "tau", "τ", "euler", "ℇ"].contains(&token.text.as_str());
            let function = [
                "sin", "cos", "tan", "exp", "ln", "log", "sqrt", "arcsin", "arccos", "arctan", "asin", "acos", "atan",
                "pow", "mod",
            ];
            if token.kind == Kind::Word && called && !function.contains(&token.text.as_str()) {
                let name = short(&token.text);
                notes.add(line, format!("\"{name}(..)\" is not a known function; it is kept as written in the label."));
            }
            if token.kind == Kind::Word && !called && !constant && parse_angle(&token.text).is_ok() {
                let name = short(&token.text);
                return Err(ImportError::at(line, format!("The name \"{name}\" would read as a number.")));
            }
            if token.kind == Kind::Word && !called && !constant {
                notes.add(line, format!("\"{}\" has no value here; it is kept as a symbol in the label.", short(&token.text)));
            }
        }
        angle_text(tokens, line)
    }

    fn declaration(&mut self, quantum: bool, line: usize) -> Result<(), ImportError> {
        let size = if self.eat("[") {
            let size = self.integer()?;
            self.expect("]")?;
            size
        } else {
            1
        };
        let register = self.word()?;
        self.declare(register.clone(), size, quantum, line)?;
        if !quantum && self.eat("=") {
            if !self.tokens.get(self.at).is_some_and(|token| token.is_word("measure")) {
                return Err(ImportError::at(line, "Only a measurement can initialise a bit."));
            }
            self.at += 1;
            let source = self.argument(true)?;
            let destination = self.bits.get(&register).map(|register| Argument {
                wires: (register.offset..register.offset + register.size).collect(),
                whole: true,
            });
            self.measure(source, destination, line, None)?;
        }
        self.expect(";")
    }

    fn declare(&mut self, name: String, size: usize, quantum: bool, line: usize) -> Result<(), ImportError> {
        if self.qubits.contains_key(&name) || self.bits.contains_key(&name) {
            return Err(ImportError::at(line, format!("\"{}\" is declared twice.", short(&name))));
        }
        if size == 0 {
            return Err(ImportError::at(line, "A register cannot be empty."));
        }
        let (count, limit) = if quantum {
            (&mut self.qubit_count, CircuitDocument::MAX_ROWS)
        } else {
            (&mut self.bit_count, MAX_BITS)
        };
        let total = count.checked_add(size).filter(|&total| total <= limit);
        let Some(total) = total else {
            return Err(if quantum {
                too_many_wires(line)
            } else {
                ImportError::at(line, format!("More than {MAX_BITS} classical bits are declared."))
            });
        };
        let register = Register { offset: *count, size };
        *count = total;
        if quantum { &mut self.qubits } else { &mut self.bits }.insert(name, register);
        Ok(())
    }

    /// `name` or `name[index]` of a quantum or classical register.
    fn argument(&mut self, quantum: bool) -> Result<Argument, ImportError> {
        let line = self.line();
        if self.peek_is("$") {
            return Err(ImportError::at(line, "Physical qubits such as $0 are not supported."));
        }
        let name = self.word()?;
        let registers = if quantum { &self.qubits } else { &self.bits };
        let Some(register) = registers.get(&name).copied() else {
            let kind = if quantum { "quantum" } else { "classical" };
            return Err(ImportError::at(line, format!("\"{}\" is not a declared {kind} register.", short(&name))));
        };
        if !self.eat("[") {
            return Ok(Argument { wires: (register.offset..register.offset + register.size).collect(), whole: true });
        }
        let negative = self.eat("-");
        let index = self.integer()?;
        let index = if negative { register.size.checked_sub(index).filter(|_| index > 0) } else { Some(index) };
        let index = index.filter(|&index| index < register.size);
        let Some(index) = index else {
            return Err(ImportError::at(line, format!("This index is outside \"{}\".", short(&name))));
        };
        if !self.eat("]") {
            return Err(ImportError::at(line, "Only a single number is supported as an index."));
        }
        Ok(Argument { wires: vec![register.offset + index], whole: false })
    }

    fn push(&mut self, op: Op) -> Result<(), ImportError> {
        if self.ops.len() >= MAX_GATES {
            return Err(too_many_gates(op.line));
        }
        self.ops.push(op);
        Ok(())
    }

    fn measure(
        &mut self,
        source: Argument,
        destination: Option<Argument>,
        line: usize,
        condition: Option<Condition>,
    ) -> Result<(), ImportError> {
        if destination.as_ref().is_some_and(|bits| bits.wires.len() != source.wires.len()) {
            return Err(ImportError::at(line, "The measured qubits and the bits differ in number."));
        }
        for (index, &qubit) in source.wires.iter().enumerate() {
            let bit = destination.as_ref().and_then(|bits| bits.wires.get(index).copied());
            self.push(Op { line, gate: gates::measurement(qubit), bit, condition })?;
        }
        Ok(())
    }

    /// `barrier;`, `barrier q;` or a list of qubits. One whose qubits cannot
    /// be read is left out with a note.
    fn barrier(&mut self, line: usize, condition: Option<Condition>, notes: &mut Notes) -> Result<(), ImportError> {
        let start = self.at;
        let mut qubits = Vec::new();
        let read = if self.eat(";") {
            qubits.extend(0..self.qubit_count);
            true
        } else {
            loop {
                let Ok(argument) = self.argument(true) else { break false };
                qubits.extend(argument.wires);
                if qubits.len() > CircuitDocument::MAX_ROWS * CircuitDocument::MAX_ROWS {
                    break false;
                }
                if self.eat(";") {
                    break true;
                }
                if !self.eat(",") {
                    break false;
                }
            }
        };
        if !read {
            self.at = start;
            notes.add(line, "A barrier whose qubits could not be read was left out.");
            return self.skip_statement();
        }
        if condition.is_some() {
            notes.add(line, "A barrier inside \"if\" is kept as an unconditional barrier.");
        }
        push_barrier(&mut self.barriers, Barrier { line, at: self.ops.len(), qubits })
    }

    /// `if (c[0]) ...`, `if (c == 1) { ... }` and the OpenQASM 2 form.
    fn conditional(&mut self, line: usize, notes: &mut Notes) -> Result<(), ImportError> {
        self.expect("(")?;
        let negated = self.eat("!");
        let bits = self.argument(false)?;
        let &[bit] = bits.wires.as_slice() else {
            return Err(ImportError::at(line, "A condition can test only a single bit, not a whole register."));
        };
        let mut value = !negated;
        let equal = self.eat("==");
        if equal || self.eat("!=") {
            let token = self.next()?;
            let compared = match token.text.as_str() {
                "1" | "true" => true,
                "0" | "false" => false,
                _ => return Err(ImportError::at(line, "A bit can only be compared with 0 or 1.")),
            };
            if negated {
                return Err(ImportError::at(line, "This condition is too complex."));
            }
            value = compared == equal;
        }
        if !self.eat(")") {
            return Err(ImportError::at(line, "Only a test of one bit is supported as a condition."));
        }
        let condition = Some(Condition { bit, value });
        if self.eat("{") {
            while !self.eat("}") {
                if self.at >= self.tokens.len() {
                    return Err(ImportError::at(line, "This \"if\" block is never closed."));
                }
                self.statement(condition, notes)?;
            }
        } else {
            self.statement(condition, notes)?;
        }
        if self.tokens.get(self.at).is_some_and(|token| token.is_word("else")) {
            return Err(ImportError::at(self.line(), "\"else\" is not supported."));
        }
        Ok(())
    }

    /// A gate call, with any modifiers.
    fn call(&mut self, mut name: String, line: usize, condition: Option<Condition>, notes: &mut Notes) -> Result<(), ImportError> {
        // Added controls, in operand order: `true` for `ctrl`, `false` for `negctrl`.
        let mut controls: Vec<bool> = Vec::new();
        let mut inverse = false;
        while matches!(name.as_str(), "ctrl" | "negctrl" | "inv" | "pow") {
            if name == "pow" {
                return Err(ImportError::at(line, "The \"pow\" modifier is not supported."));
            }
            if name == "inv" {
                inverse = !inverse;
            } else {
                let count = if self.eat("(") {
                    let count = self.integer()?;
                    self.expect(")")?;
                    count
                } else {
                    1
                };
                if count == 0 || count > MAX_ITEMS - controls.len().min(MAX_ITEMS) {
                    return Err(ImportError::at(line, "This number of controls is not possible."));
                }
                controls.resize(controls.len() + count, name == "ctrl");
            }
            self.expect("@")?;
            name = self.word()?;
        }

        let mut angles = Vec::new();
        if self.eat("(") {
            let inner = self.group("(", ")")?;
            let mut depth = 0i64;
            let mut start = 0;
            for (index, token) in inner.iter().enumerate() {
                depth += i64::from(token.is("(")) - i64::from(token.is(")"));
                if depth == 0 && token.is(",") {
                    angles.push(self.angle(inner.get(start..index).unwrap_or_default(), line, notes)?);
                    start = index + 1;
                }
                if angles.len() >= MAX_ITEMS {
                    return Err(ImportError::at(line, "This gate has too many arguments."));
                }
            }
            if !inner.is_empty() {
                angles.push(self.angle(inner.get(start..).unwrap_or_default(), line, notes)?);
            }
        }

        let mut arguments = Vec::new();
        while !self.eat(";") {
            if !arguments.is_empty() {
                self.expect(",")?;
            }
            arguments.push(self.argument(true)?);
            if arguments.len() > MAX_ITEMS {
                return Err(ImportError::at(line, "This gate has too many qubits."));
            }
        }

        // Whole registers are applied element by element.
        let mut times = None;
        for argument in arguments.iter().filter(|argument| argument.whole) {
            let size = argument.wires.len();
            if times.is_some_and(|times| times != size) {
                return Err(ImportError::at(line, "The registers in this statement differ in size."));
            }
            times = Some(size);
        }

        // A user's own gate has no known meaning, unless it shadows a standard name.
        let own = self.is_own(&name);
        if own && (!controls.is_empty() || inverse) {
            return Err(ImportError::at(line, "Modifiers on a custom gate are not supported."));
        }

        for application in 0..times.unwrap_or(1) {
            let wires: Vec<usize> = arguments
                .iter()
                .filter_map(|argument| argument.wires.get(if argument.whole { application } else { 0 }).copied())
                .collect();
            let plain = controls.is_empty() && !inverse;
            let open = self.open_gates.get(&name).filter(|open| {
                plain && open.angle.as_ref().is_none_or(|angle| angles.first() == Some(angle))
            });
            let gate = if let Some(open) = open {
                let mut gate = gates::gate(open.base, &angles, wires, line, notes)?;
                gate.open_controls =
                    gate.wires.iter().zip(&open.closed).filter(|(_, closed)| !**closed).map(|(&wire, _)| wire).collect();
                gate
            } else if own {
                gates::custom(&name, &angles, wires, line, notes)?
            } else if plain {
                gates::gate(&name, &angles, wires, line, notes)?
            } else {
                modified(&name, &angles, wires, &controls, inverse, line, notes)?
            };
            self.push(Op { line, gate, bit: None, condition })?;
        }
        Ok(())
    }
}

/// Recognise `name_o<state>` only when its body is exactly the standard gate
/// with `x` before and after each control that `state` leaves open. Anything
/// else is an ordinary custom gate.
fn open_gate(name: &str, header: &[Token], body: &[Token]) -> Option<OpenGate> {
    let (base, state) = name.rsplit_once("_o")?;
    let base = ["cx", "cz", "cp", "ccx", "mcx"].into_iter().find(|&known| known == base)?;
    let state: u128 = state.parse().ok()?;
    // `(p0) a, b` or `a, b`.
    let (parameters, qubits) = match header.iter().position(|token| token.is(")")) {
        Some(close) if header.first()?.is("(") => (header.get(1..close)?, header.get(close + 1..)?),
        _ => (&header[..0], header),
    };
    let qubits: Vec<&str> = qubits.iter().filter(|token| !token.is(",")).map(|token| token.text.as_str()).collect();
    let controls = qubits.len().checked_sub(1).filter(|&controls| (1..=MAX_ITEMS).contains(&controls))?;
    if controls < 128 && state >> controls != 0 {
        return None;
    }
    let closed: Vec<bool> = (0..controls).map(|k| k >= 128 || state >> k & 1 == 1).collect();
    let open: HashSet<&str> = qubits.iter().zip(&closed).filter(|(_, closed)| !**closed).map(|(&q, _)| q).collect();

    let mut statements: Vec<&[Token]> = body.split(|token| token.is(";")).collect();
    statements.pop().filter(|rest| rest.is_empty())?;
    if open.is_empty() || statements.len() != 2 * open.len() + 1 {
        return None;
    }
    let flips = |part: &[&[Token]]| {
        let flipped: Option<HashSet<&str>> = part
            .iter()
            .map(|statement| match statement {
                [x, qubit] if x.is_word("x") => Some(qubit.text.as_str()),
                _ => None,
            })
            .collect();
        flipped.is_some_and(|flipped| flipped == open)
    };
    if !flips(&statements[..open.len()]) || !flips(&statements[open.len() + 1..]) {
        return None;
    }

    let (first, mut rest) = statements[open.len()].split_first()?;
    if !first.is_word(base) {
        return None;
    }
    let mut angle = None;
    if rest.first().is_some_and(|token| token.is("(")) {
        let close = rest.iter().rposition(|token| token.is(")"))?;
        let inner = rest.get(1..close)?;
        let formal = matches!((inner, parameters), ([a], [b]) if a.text == b.text);
        if !formal {
            angle = Some(angle_text(inner, first.line).ok()?);
        }
        rest = rest.get(close + 1..)?;
    }
    let operands = rest.iter().filter(|token| !token.is(",")).map(|token| token.text.as_str());
    operands.eq(qubits.iter().copied()).then_some(OpenGate { base, closed, angle })
}

/// A standard gate under `ctrl`, `negctrl` or `inv`, where the editor can show
/// the result.
fn modified(
    name: &str,
    angles: &[String],
    wires: Vec<usize>,
    controls: &[bool],
    inverse: bool,
    line: usize,
    notes: &mut Notes,
) -> Result<super::builder::GateOp, ImportError> {
    let unsupported = || {
        ImportError::at(line, format!("This modifier on \"{}\" is not supported.", short(name)))
    };
    let name = match (inverse, name) {
        (false, name) => name,
        (true, "s") => "sdg",
        (true, "sdg") => "s",
        (true, "t") => "tdg",
        (true, "tdg") => "t",
        (true, name @ ("h" | "x" | "y" | "z" | "cx" | "ccx" | "cz" | "swap")) => name,
        _ => return Err(unsupported()),
    };
    if controls.is_empty() {
        return gates::gate(name, angles, wires, line, notes);
    }
    if wires.len() <= controls.len() || (1..wires.len()).any(|i| wires[..i].contains(&wires[i])) {
        return Err(ImportError::at(line, "The controls and targets of this gate do not add up."));
    }
    let base: Vec<usize> = (0..wires.len() - controls.len()).collect();
    let targets = wires[controls.len()..].to_vec();
    // Check the base gate's own angle and qubit counts.
    let inner = gates::gate(name, angles, base, line, notes)?;
    let open_controls: Vec<usize> =
        controls.iter().zip(&wires).filter(|(closed, _)| !**closed).map(|(_, &wire)| wire).collect();
    let single_x = inner.operation == GateType::SingleQubit && inner.label == "X";
    let single_z = inner.operation == GateType::SingleQubit && inner.label == "Z";
    let phase = matches!(name, "p" | "u1" | "phase");
    let mut gate = if single_x || inner.operation == GateType::CNOT {
        let mut gate = super::builder::GateOp::new(GateType::CNOT, wires.clone(), "");
        gate.control_count = controls.len() + if single_x { 0 } else { inner.control_count };
        gate
    } else if single_z && controls.len() == 1 && targets.len() == 1 {
        super::builder::GateOp::new(GateType::CZ, wires.clone(), "")
    } else if phase && controls.len() == 1 {
        let angle = angles.first().cloned().unwrap_or_default();
        super::builder::GateOp::new(GateType::ControlledPhase, wires.clone(), angle)
    } else {
        return Err(unsupported());
    };
    gate.open_controls = open_controls;
    Ok(gate)
}
