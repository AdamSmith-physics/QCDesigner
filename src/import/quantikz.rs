//! Read the first `quantikz` environment of a LaTeX source. Columns are kept:
//! the first column holds wire labels, unless it holds a gate.
//!
//! Wire types follow our exporter: `\setwiretype` (and the older `\cw`) changes
//! the wire entering its cell, and in a meter's cell or the cells after a meter
//! it says what the measurement leaves behind.

use std::collections::BTreeMap;

use super::{
    ImportError, MAX_GATES, Notes,
    builder::{GateOp, Layout, Placed, Route, Source, too_many_gates, too_many_wires},
    gates,
    lex::short,
};
use crate::{
    models::{CircuitDocument, WireLabel},
    utils::{GateType, MeterOutput, ResultStyle},
};

/// Longest label taken from a cell.
const MAX_LABEL_CHARS: usize = 200;

/// Commands that only decorate the figure.
const DECORATION: [&str; 16] = [
    "slice", "gategroup", "ghost", "hphantom", "vphantom", "phantom", "hspace", "vspace", "quad", "qquad", ",", ";",
    ":", "!", " ", "noalign",
];

/// Commands that can start a cell of a circuit (rather than a bare label).
const CELL_COMMANDS: [&str; 26] = [
    "gate", "ctrl", "octrl", "control", "ocontrol", "targ", "targX", "swap", "phase", "meter", "measure", "meterD",
    "measureD", "lstick", "rstick", "qwbundle", "setwiretype", "qw", "cw", "wire", "arrow", "vcw", "vqw", "cwbend", "slice", "gategroup",
];

#[derive(Debug)]
struct Command {
    name: String,
    /// `[..]` arguments and `{..}` arguments, each in order.
    options: Vec<String>,
    arguments: Vec<String>,
}

impl Command {
    fn argument(&self) -> &str {
        self.arguments.first().map_or("", |argument| argument.trim())
    }
}

/// The text of one cell and the line it starts on.
struct RawCell {
    text: Vec<char>,
    line: usize,
}

/// Remove comments, keeping line breaks.
fn strip_comments(source: &str) -> Vec<char> {
    let mut out = Vec::with_capacity(source.len());
    let mut escaped = false;
    let mut comment = false;
    for c in source.chars() {
        if c == '\n' {
            comment = false;
        } else if comment {
            continue;
        } else if c == '%' && !escaped {
            comment = true;
            continue;
        }
        escaped = c == '\\' && !escaped;
        out.push(c);
    }
    out
}

fn find(text: &[char], from: usize, pattern: &str) -> Option<usize> {
    let pattern: Vec<char> = pattern.chars().collect();
    (from..text.len()).find(|&at| text[at..].starts_with(&pattern))
}

/// The end (index of the closer) of the group opened at `open`. Braces protect
/// their contents, and `\` escapes the next character.
fn group_end(text: &[char], open: usize) -> Option<usize> {
    let close = if text.get(open) == Some(&'[') { ']' } else { '}' };
    let mut braces = 0usize;
    let mut brackets = 0usize;
    let mut at = open + 1;
    while let Some(&c) = text.get(at) {
        match c {
            '\\' => at += 1,
            c if c == close && braces == 0 && brackets == 0 => return Some(at),
            '{' => braces += 1,
            '}' => braces = braces.checked_sub(1)?,
            '[' if close == ']' && braces == 0 => brackets += 1,
            ']' if close == ']' && braces == 0 => brackets = brackets.saturating_sub(1),
            _ => {}
        }
        at += 1;
    }
    None
}

/// Split at commas outside braces, brackets and quotes.
fn split_options(text: &str) -> Vec<(String, String)> {
    let mut parts = vec![String::new()];
    let mut depth = 0usize;
    let mut quoted = false;
    for c in text.chars() {
        match c {
            '{' | '[' => depth += 1,
            '}' | ']' => depth = depth.saturating_sub(1),
            '"' => quoted = !quoted,
            ',' if depth == 0 && !quoted => {
                parts.push(String::new());
                continue;
            }
            _ => {}
        }
        if let Some(part) = parts.last_mut() {
            part.push(c);
        }
    }
    parts
        .iter()
        .filter(|part| !part.trim().is_empty())
        .map(|part| match part.split_once('=') {
            Some((key, value)) => (key.trim().to_string(), value.trim().to_string()),
            None => (part.trim().to_string(), String::new()),
        })
        .collect()
}

/// The commands of a cell, or `None` when it holds other text.
fn commands(cell: &RawCell) -> Result<Option<Vec<Command>>, ImportError> {
    let text = &cell.text;
    let mut commands = Vec::new();
    let mut at = 0;
    while let Some(&c) = text.get(at) {
        if c.is_whitespace() || c == '~' {
            at += 1;
            continue;
        }
        if c != '\\' {
            return Ok(None);
        }
        at += 1;
        let mut name: String = text[at..].iter().take_while(|c| c.is_ascii_alphabetic()).collect();
        if name.is_empty() {
            name = text.get(at).map(ToString::to_string).unwrap_or_default();
        }
        at += name.chars().count();
        if text.get(at) == Some(&'*') {
            at += 1;
        }
        let mut command = Command { name, options: Vec::new(), arguments: Vec::new() };
        loop {
            let next = at + text[at.min(text.len())..].iter().take_while(|c| c.is_whitespace()).count();
            let Some(&open @ ('[' | '{')) = text.get(next) else { break };
            let end = group_end(text, next)
                .ok_or_else(|| ImportError::at(cell.line, "A bracket in this cell is never closed."))?;
            let inner: String = text[next + 1..end].iter().collect();
            if open == '[' { &mut command.options } else { &mut command.arguments }.push(inner);
            at = end + 1;
        }
        commands.push(command);
    }
    Ok(Some(commands))
}

/// Split the environment's body into rows of cells.
fn split_cells(body: &[char], first_line: usize) -> Result<Vec<Vec<RawCell>>, ImportError> {
    let mut rows: Vec<Vec<RawCell>> = Vec::new();
    let mut row: Vec<RawCell> = Vec::new();
    let mut line = first_line;
    let mut cell = RawCell { text: Vec::new(), line };
    let mut depth = 0usize;
    let mut cells = 0usize;
    let mut at = 0;
    // Nothing but white space in the cell so far.
    let mut blank = true;
    let too_large = |line| {
        ImportError::at(line, format!("The circuit is too large: more than {} grid cells.", CircuitDocument::MAX_CELLS))
    };
    while let Some(&c) = body.get(at) {
        if blank && !c.is_whitespace() {
            cell.line = line;
            blank = false;
        }
        match c {
            '\n' => line += 1,
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            _ => {}
        }
        if c == '\\' && depth == 0 && body.get(at + 1) == Some(&'\\') {
            row.push(std::mem::replace(&mut cell, RawCell { text: Vec::new(), line }));
            rows.push(std::mem::take(&mut row));
            if rows.len() > CircuitDocument::MAX_ROWS {
                return Err(too_many_wires(line));
            }
            at += 2;
            blank = true;
            // `\\[2pt]` adjusts the spacing.
            if body.get(at) == Some(&'[') {
                at = group_end(body, at).map_or(at, |end| end + 1);
            }
            continue;
        }
        if c == '\\' {
            cell.text.push(c);
            if let Some(&next) = body.get(at + 1) {
                cell.text.push(next);
                line += usize::from(next == '\n');
            }
            at += 2;
            continue;
        }
        if c == '&' && depth == 0 {
            row.push(std::mem::replace(&mut cell, RawCell { text: Vec::new(), line }));
            cells += 1;
            blank = true;
            // Allow for a label column and a closing one on every row.
            if cells > CircuitDocument::MAX_CELLS + 3 * CircuitDocument::MAX_ROWS {
                return Err(too_large(line));
            }
        } else {
            cell.text.push(c);
        }
        at += 1;
    }
    row.push(cell);
    rows.push(row);
    // A final `\\` leaves an empty row.
    if rows.len() > 1 && rows.last().is_some_and(|row| row.len() == 1 && row.iter().all(|cell| cell.text.iter().all(|c| c.is_whitespace()))) {
        rows.pop();
    }
    if rows.len() > CircuitDocument::MAX_ROWS {
        return Err(too_many_wires(line));
    }
    Ok(rows)
}

/// Undo the exporter's escaping of plain text.
fn unescape(text: &str) -> String {
    let mut rest = text;
    let mut out = String::new();
    while let Some(c) = rest.chars().next() {
        let spelled = [(r"\textbackslash{}", '\\'), (r"\textasciitilde{}", '~'), (r"\textasciicircum{}", '^')]
            .into_iter()
            .find(|(from, _)| rest.starts_with(from));
        if let Some((from, to)) = spelled {
            out.push(to);
            rest = &rest[from.len()..];
            continue;
        }
        rest = &rest[c.len_utf8()..];
        match rest.chars().next() {
            Some(next) if c == '\\' && "&%$#_{}".contains(next) => {
                out.push(next);
                rest = &rest[1..];
            }
            _ => out.push(c),
        }
    }
    out
}

/// The argument of `\name{..}` when that is all of `text`.
fn wrapped<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    let inner = text.strip_prefix(name)?;
    let chars: Vec<char> = inner.chars().collect();
    (chars.first() == Some(&'{') && group_end(&chars, 0) == Some(chars.len() - 1)).then(|| &inner[1..inner.len() - 1])
}

/// Label text and whether it is LaTeX. `text_mode` is for `\lstick`, whose
/// argument is ordinary text unless it uses math.
fn label(source: &str, text_mode: bool, line: usize) -> Result<(String, bool), ImportError> {
    let source = source.replace(['\n', '\r', '\t'], " ");
    let mut text = source.trim();
    if text.chars().count() > MAX_LABEL_CHARS {
        return Err(ImportError::at(line, "This label is too long."));
    }
    let mut math = false;
    if let Some(inner) = wrapped(text, r"\ensuremath") {
        (text, math) = (inner.trim(), true);
    }
    if let Some(inner) = text.strip_prefix('$').and_then(|text| text.strip_suffix('$')) {
        (text, math) = (inner.trim_matches('$').trim(), true);
    }
    if let Some(inner) = wrapped(text, r"\text") {
        return Ok((unescape(inner), false));
    }
    let plain = text_mode && !math && !text.contains(['\\', '$', '^', '_']);
    let latex = !text.is_empty() && !plain;
    Ok((if latex { text.replace('$', "") } else { text.to_string() }, latex))
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Wire {
    Quantum,
    Classical,
    Hidden,
}

/// What a cell puts on the circuit.
enum Item {
    /// A box over this many wires.
    Gate { wires: usize, label: String, latex: bool },
    Control { offset: Option<isize>, open: bool, classical: bool },
    Target,
    Cross { offset: Option<isize> },
    Phase { label: String, latex: bool },
    Meter,
    Reset { label: String, latex: bool },
}

struct Cell {
    line: usize,
    item: Option<Item>,
    /// The wire type this cell switches to.
    switch: Option<Wire>,
    /// Vertical classical wire from a meter: rows below (positive) or above.
    route: Option<isize>,
    /// Ends of arrowhead decorations, as row offsets.
    arrow: Option<isize>,
    connector_label: Option<String>,
}

fn offset(text: &str, line: usize) -> Result<isize, ImportError> {
    let offset = text.trim().parse::<isize>().ok();
    offset
        .filter(|offset| *offset != 0 && offset.unsigned_abs() < CircuitDocument::MAX_ROWS)
        .ok_or_else(|| ImportError::at(line, "A control, swap or wire reaches outside the circuit."))
}

/// Whether a control is an open one (conditioned on 0).
fn is_open(command: &Command) -> bool {
    command.name.starts_with('o')
        || command.options.iter().any(|option| {
            split_options(option).iter().any(|(key, value)| key == "open" || value.contains("fill=white"))
        })
}

fn read_cell(commands: Vec<Command>, line: usize, notes: &mut Notes) -> Result<Cell, ImportError> {
    let mut cell = Cell { line, item: None, switch: None, route: None, arrow: None, connector_label: None };
    for command in commands {
        let name = command.name.as_str();
        let set = |cell: &mut Cell, item: Item| match cell.item.replace(item) {
            None => Ok(()),
            Some(_) => Err(ImportError::at(line, "Two gates share one cell.")),
        };
        match name {
            "qw" => {}
            "cw" => cell.switch = Some(Wire::Classical),
            "setwiretype" => {
                cell.switch = Some(match command.argument() {
                    "q" => Wire::Quantum,
                    "c" => Wire::Classical,
                    "n" => Wire::Hidden,
                    "b" => {
                        notes.add(line, "Bundled wires are drawn as single wires.");
                        Wire::Quantum
                    }
                    _ => return Err(ImportError::at(line, "This wire type is not supported.")),
                });
            }
            "gate" => {
                let mut wires = 1;
                for option in &command.options {
                    for (key, value) in split_options(option) {
                        let count = if key == "wires" { Some(value.as_str()) } else { key.parse::<usize>().ok().map(|_| key.as_str()) };
                        if let Some(count) = count {
                            wires = count
                                .parse()
                                .ok()
                                .filter(|&n| n >= 1 && n <= CircuitDocument::MAX_ROWS)
                                .ok_or_else(|| ImportError::at(line, "This gate's number of wires is not possible."))?;
                        } else if key == "nwires" || key == "cwires" || key == "swap" {
                            return Err(ImportError::at(line, format!("The gate option \"{key}\" is not supported.")));
                        } else {
                            notes.add(line, "Gate styling is ignored.");
                        }
                    }
                }
                let (label, latex) = label(command.argument(), false, line)?;
                set(&mut cell, Item::Gate { wires, label, latex })?;
            }
            "ctrl" | "octrl" | "control" | "ocontrol" => {
                let classical = command.options.iter().any(|option| {
                    split_options(option).iter().any(|(key, value)| key == "vertical wire" && value == "c")
                });
                let reach = match name {
                    "ctrl" | "octrl" if command.argument() != "0" => Some(offset(command.argument(), line)?),
                    _ => None,
                };
                set(&mut cell, Item::Control { offset: reach, open: is_open(&command), classical })?;
            }
            // The older spelling of a classical control with its bending wire.
            "cwbend" => {
                let reach = Some(offset(command.argument(), line)?);
                set(&mut cell, Item::Control { offset: reach, open: false, classical: true })?;
            }
            "targ" => set(&mut cell, Item::Target)?,
            "targX" => set(&mut cell, Item::Cross { offset: None })?,
            "swap" => {
                let reach = offset(command.argument(), line)?;
                set(&mut cell, Item::Cross { offset: Some(reach) })?;
            }
            "phase" => {
                let (label, latex) = label(command.argument(), false, line)?;
                set(&mut cell, Item::Phase { label, latex })?;
            }
            "meter" | "measure" | "meterD" | "measureD" => {
                if name != "meter" || !command.argument().is_empty() {
                    notes.add(line, "Measurement shapes and basis labels are not kept; plain meters are used.");
                }
                set(&mut cell, Item::Meter)?;
            }
            "lstick" => {
                if !command.options.is_empty() {
                    notes.add(line, "A label spanning several wires is put on the first of them.");
                }
                let (label, latex) = label(command.argument(), true, line)?;
                set(&mut cell, Item::Reset { label, latex })?;
            }
            "rstick" => notes.add(line, "Labels at the end of wires (\\rstick) are ignored."),
            "wire" | "vcw" => {
                let option = |i: usize| command.options.get(i).map_or("", |option| option.trim());
                let (direction, length, style, kind) = if name == "vcw" {
                    ("d", command.argument(), "", "c")
                } else {
                    (option(0), option(1), option(2), command.argument())
                };
                let length = if length.is_empty() { 1 } else { offset(length, line)? };
                let reach = match direction {
                    "d" => length,
                    "u" => -length,
                    _ => return Err(ImportError::at(line, "Only vertical wires (\\wire[d] and \\wire[u]) are supported.")),
                };
                let arrowhead = ["Stealth", "->", "-{", "-latex"].iter().any(|mark| style.contains(mark));
                if arrowhead && kind == "q" {
                    cell.arrow = Some(reach);
                } else if kind == "c" {
                    if cell.route.replace(reach).is_some() {
                        return Err(ImportError::at(line, "Two classical wires leave one cell."));
                    }
                } else {
                    return Err(ImportError::at(line, "A vertical quantum wire has no equivalent."));
                }
            }
            "arrow" => {
                let option = command.options.first().map_or("", String::as_str);
                let phantom = split_options(option).iter().any(|(key, _)| key == "phantom");
                let chars: Vec<char> = option.chars().collect();
                let quoted = find(&chars, 0, "\"{").and_then(|at| {
                    let end = group_end(&chars, at + 1)?;
                    Some(chars[at + 2..end].iter().collect::<String>())
                });
                let Some(quoted) = quoted.filter(|_| phantom) else {
                    return Err(ImportError::at(line, "\\arrow is supported only as a connector label."));
                };
                cell.connector_label = Some(label(&quoted, false, line)?.0);
            }
            name if DECORATION.contains(&name) => notes.add(line, "Decoration such as \\slice, \\gategroup and spacing is ignored."),
            "qwbundle" => notes.add(line, "Bundled wires are drawn as single wires."),
            _ => {
                let what = short(name);
                return Err(ImportError::at(line, format!("\"\\{what}\" is not supported.")));
            }
        }
    }
    Ok(cell)
}

/// The environment's options; returns the initial wire types.
fn environment_options(options: &str, line: usize, notes: &mut Notes) -> Result<Vec<Wire>, ImportError> {
    let mut types = Vec::new();
    for (key, value) in split_options(options) {
        if key == "wire types" {
            let list = value.trim_start_matches('{').trim_end_matches('}');
            for kind in list.split(',').take(CircuitDocument::MAX_ROWS) {
                types.push(match kind.trim() {
                    "q" => Wire::Quantum,
                    "c" => Wire::Classical,
                    "n" => Wire::Hidden,
                    "b" => {
                        notes.add(line, "Bundled wires are drawn as single wires.");
                        Wire::Quantum
                    }
                    _ => return Err(ImportError::at(line, "This wire type is not supported.")),
                });
            }
        } else if key == "vertical wire" {
            return Err(ImportError::at(line, "The option \"vertical wire\" is not supported on the whole circuit."));
        } else {
            notes.add(line, "Layout options of the environment are ignored.");
        }
    }
    Ok(types)
}

pub(super) fn parse(source: &str, notes: &mut Notes) -> Result<Layout, ImportError> {
    const BEGIN: &str = r"\begin{quantikz}";
    const END: &str = r"\end{quantikz}";
    let text = strip_comments(source);
    let begin = find(&text, 0, BEGIN)
        .ok_or_else(|| ImportError::general("No \"\\begin{quantikz}\" environment was found."))?;
    let line_of = |at: usize| 1 + text[..at].iter().filter(|&&c| c == '\n').count();
    let begin_line = line_of(begin);
    let mut start = begin + BEGIN.len();
    let end = find(&text, start, END)
        .ok_or_else(|| ImportError::at(begin_line, "The quantikz environment is never closed."))?;
    if find(&text, end, BEGIN).is_some() {
        notes.add(line_of(end), "Only the first quantikz environment is imported.");
    }
    let after_space = start + text[start..end].iter().take_while(|c| c.is_whitespace()).count();
    let mut types = Vec::new();
    if text.get(after_space) == Some(&'[') {
        let close = group_end(&text[..end], after_space)
            .ok_or_else(|| ImportError::at(begin_line, "The environment's options are never closed."))?;
        let options: String = text[after_space + 1..close].iter().collect();
        types = environment_options(&options, begin_line, notes)?;
        start = close + 1;
    }
    let raw = split_cells(&text[start..end], line_of(start))?;
    read_grid(raw, types, notes)
}

fn read_grid(raw: Vec<Vec<RawCell>>, types: Vec<Wire>, notes: &mut Notes) -> Result<Layout, ImportError> {
    let rows = raw.len();
    let width = raw.iter().map(Vec::len).max().unwrap_or(0);
    let mut grid: Vec<Vec<Cell>> = Vec::with_capacity(rows);
    let mut labels = vec![WireLabel::default(); rows];
    for (row, cells) in raw.into_iter().enumerate() {
        let mut read = Vec::with_capacity(cells.len());
        for (column, raw) in cells.into_iter().enumerate() {
            let parsed = commands(&raw)?;
            let bare_label = column == 0
                && parsed.as_ref().is_none_or(|commands| {
                    commands.first().is_some_and(|command| {
                        let name = command.name.as_str();
                        !CELL_COMMANDS.contains(&name) && !DECORATION.contains(&name)
                    })
                });
            let cell = if bare_label {
                // Older style: the label stands alone, as in `\ket{0} & \gate{H}`.
                let text: String = raw.text.iter().collect();
                let (label, latex) = label(&text, true, raw.line)?;
                Cell {
                    line: raw.line,
                    item: Some(Item::Reset { label, latex }),
                    switch: None,
                    route: None,
                    arrow: None,
                    connector_label: None,
                }
            } else {
                let parsed = parsed.ok_or_else(|| {
                    let text: String = raw.text.iter().collect();
                    ImportError::at(raw.line, format!("\"{}\" is not a quantikz command.", short(text.trim())))
                })?;
                read_cell(parsed, raw.line, notes)?
            };
            read.push(cell);
        }
        labels[row].classical = types.get(row) == Some(&Wire::Classical);
        grid.push(read);
    }
    // Column 0 is the label column unless something other than a label is in it.
    let offset = usize::from(grid.iter().all(|cells| {
        cells.first().is_none_or(|cell| matches!(cell.item, None | Some(Item::Reset { .. })))
    }));
    for (row, cells) in grid.iter_mut().enumerate() {
        if let Some(cell) = cells.first_mut() {
            // In the first column, `\lstick` names the wire.
            if let Some(Item::Reset { .. }) = cell.item {
                if let Some(Item::Reset { label, latex }) = cell.item.take() {
                    labels[row].text = label;
                    labels[row].render_latex = latex;
                }
            }
        }
    }
    let grid = Grid {
        cells: grid,
        offset,
        width,
        placed: Vec::new(),
        meters: vec![None; rows],
        measured: vec![None; rows],
    };
    grid.read(labels, &types, notes)
}

struct Grid {
    cells: Vec<Vec<Cell>>,
    offset: usize,
    width: usize,
    placed: Vec<Placed>,
    /// For each row, the latest measurement that routes its result there.
    meters: Vec<Option<usize>>,
    /// For each row, the measurement of that wire itself, until a gate or
    /// Reset follows it.
    measured: Vec<Option<usize>>,
}

/// Give every result that a gate reads a classical wire, and widen columns where
/// the new connectors would overlap or a gate shares its measurement's column.
fn finish(mut wires: Vec<WireLabel>, mut gates: Vec<Placed>, notes: &mut Notes) -> Result<Layout, ImportError> {
    // Measurements that need a wire, with the line that asks for it, in the
    // order they appear.
    let mut unrouted = BTreeMap::new();
    let mut changed = false;
    for gate in &gates {
        let Some(source) = &gate.condition else { continue };
        let Some(meter) = gates.get(source.measurement) else { continue };
        changed |= meter.column >= gate.column;
        if meter.route.is_none() {
            unrouted.entry(source.measurement).or_insert(gate.line);
        }
    }
    for (meter, line) in unrouted {
        if wires.len() >= CircuitDocument::MAX_ROWS {
            return Err(too_many_wires(line));
        }
        if let Some(meter) = gates.get_mut(meter) {
            meter.route = Some(Route { row: wires.len(), style: ResultStyle::Arrow });
            wires.push(WireLabel { classical: true, ..Default::default() });
            changed = true;
            notes.add(line, "A classical wire was added to carry a measurement result to the gate it controls.");
        }
    }
    if changed {
        spread(&wires, &mut gates)?;
    }
    Ok(Layout { wires, gates })
}

/// Reassign columns, keeping their order: each old column becomes as many as
/// its gates need not to overlap, with a condition after its measurement.
fn spread(wires: &[WireLabel], gates: &mut [Placed]) -> Result<(), ImportError> {
    let limit = CircuitDocument::MAX_CELLS / wires.len().max(1);
    let mut order: Vec<usize> = (0..gates.len()).collect();
    order.sort_by_key(|&index| (gates[index].column, gates[index].condition.is_some()));
    let old: Vec<usize> = gates.iter().map(|gate| gate.column).collect();
    // The first new column of the old column being laid out, and one past the last.
    let (mut current, mut base, mut end) = (0, 0, 0);
    let mut occupied: Vec<u128> = Vec::new();
    for index in order {
        if old[index] != current {
            // Old columns that held nothing stay empty.
            base = end.max(base) + (old[index] - current - 1) + usize::from(end <= base);
            current = old[index];
        }
        let gate = &gates[index];
        let source = gate.condition.as_ref().and_then(|source| gates.get(source.measurement));
        let rows = gate
            .gate
            .wires
            .iter()
            .copied()
            .chain(gate.route.as_ref().map(|route| route.row))
            .chain(source.and_then(|meter| meter.route.as_ref()).map(|route| route.row));
        // At most 100 rows, so one bit per row fits.
        let (top, bottom) = rows.fold((usize::MAX, 0), |(top, bottom), row| (top.min(row), bottom.max(row)));
        let mask = (top..=bottom).fold(0u128, |mask, row| mask | (1 << row));
        let mut column = source.map_or(base, |meter| base.max(meter.column + 1));
        while occupied.get(column).is_some_and(|&taken| taken & mask != 0) {
            column += 1;
        }
        if column >= limit {
            return Err(ImportError::at(gate.line, "The circuit is too large once classical wires are added."));
        }
        if column >= occupied.len() {
            occupied.resize(column + 1, 0);
        }
        occupied[column] |= mask;
        end = end.max(column + 1);
        gates[index].column = column;
    }
    Ok(())
}

/// A connector or symbol in one column.
struct Special<'a> {
    row: usize,
    line: usize,
    item: &'a Item,
    /// A control reading a classical wire or a measured wire.
    classical: bool,
}

/// A classical wire drawn from a measurement to a gate, without a wire of its
/// own to carry the result.
struct Link {
    measurement: usize,
    target: usize,
    value: bool,
    line: usize,
}

impl Grid {
    fn read(mut self, mut labels: Vec<WireLabel>, types: &[Wire], notes: &mut Notes) -> Result<Layout, ImportError> {
        let rows = self.cells.len();
        let cells = std::mem::take(&mut self.cells);
        let mut states: Vec<Wire> = (0..rows).map(|row| types.get(row).copied().unwrap_or(Wire::Quantum)).collect();
        // Whether anything has acted on the wire, and its meter whose outcome
        // the following wire types describe.
        let mut touched = vec![false; rows];
        let mut own_meter: Vec<Option<usize>> = vec![None; rows];
        // Wires made visible although the source hides them.
        let mut hidden: Vec<usize> = Vec::new();
        for (row, state) in states.iter_mut().enumerate() {
            if *state == Wire::Hidden {
                *state = Wire::Quantum;
                hidden.push(row);
            }
        }

        for column in 0..self.width {
            let at = |row: usize| cells[row].get(column);
            // Wire types first: they describe the wire entering the cell.
            let mut after_meter: Vec<(usize, Wire, usize)> = Vec::new();
            for row in 0..rows {
                let Some(cell) = at(row) else { continue };
                let Some(switch) = cell.switch else { continue };
                match &cell.item {
                    // A Reset cell has no wire entering it.
                    Some(Item::Reset { .. }) if column >= self.offset && switch != Wire::Classical => continue,
                    Some(Item::Meter) => after_meter.push((row, switch, cell.line)),
                    _ => self.switch(row, switch, cell.line, &mut states, &mut touched, &own_meter, &mut labels, &mut hidden)?,
                }
            }
            if column < self.offset {
                if let Some(cell) = (0..rows).filter_map(at).find(|cell| cell.route.is_some()) {
                    return Err(ImportError::at(cell.line, "A classical wire is supported only from a meter."));
                }
                continue;
            }
            let mut specials = Vec::new();
            let mut covered = vec![false; rows];
            // Rows at either end of a classical wire in this column.
            let mut route_ends = vec![false; rows];
            for row in 0..rows {
                if let Some(reach) = at(row).and_then(|cell| cell.route) {
                    route_ends[row] = true;
                    if let Some(end) = row.checked_add_signed(reach).filter(|&end| end < rows) {
                        route_ends[end] = true;
                    }
                }
            }
            for row in 0..rows {
                let Some(cell) = at(row) else { continue };
                let Some(item) = &cell.item else { continue };
                if covered[row] {
                    return Err(ImportError::at(cell.line, "This cell is under a multi-wire gate and must be empty."));
                }
                touched[row] = true;
                own_meter[row] = None;
                let line = cell.line;
                let state = states[row];
                let on_quantum = |line| match state {
                    Wire::Quantum => Ok(()),
                    _ => Err(ImportError::at(line, "This gate is on a classical or hidden wire.")),
                };
                match item {
                    Item::Gate { wires, label, latex } => {
                        let below = row + wires;
                        if below > rows {
                            return Err(ImportError::at(line, "This gate reaches past the last wire."));
                        }
                        for covered_row in row..below {
                            covered[covered_row] = true;
                            touched[covered_row] = true;
                            own_meter[covered_row] = None;
                            self.measured[covered_row] = None;
                            if states[covered_row] != Wire::Quantum {
                                return Err(ImportError::at(line, "This gate is on a classical or hidden wire."));
                            }
                        }
                        if *wires == 1 {
                            specials.push(Special { row, line, item, classical: false });
                        } else {
                            let mut gate = GateOp::new(GateType::MultiQubit, (row..below).collect(), label.clone());
                            gate.latex = *latex;
                            self.place(line, column, gate)?;
                        }
                    }
                    Item::Meter => {
                        on_quantum(line)?;
                        let index = self.place(line, column, gates::measurement(row))?;
                        own_meter[row] = Some(index);
                        self.measured[row] = Some(index);
                    }
                    Item::Reset { label, latex } => {
                        if state == Wire::Classical {
                            return Err(ImportError::at(line, "A Reset is on a classical wire."));
                        }
                        let mut gate = gates::reset(row);
                        gate.label = label.clone();
                        gate.latex = *latex;
                        self.place(line, column, gate)?;
                        states[row] = Wire::Quantum;
                        self.measured[row] = None;
                    }
                    Item::Control { offset, classical, .. } => {
                        // Drawn as classical on a wire that was just measured.
                        let classical = state == Wire::Classical || *classical && self.measured[row].is_some();
                        if state == Wire::Hidden || !classical && matches!(item, Item::Control { classical: true, .. }) {
                            return Err(ImportError::at(line, "A classical control must be on a classical or measured wire."));
                        }
                        if !classical {
                            self.measured[row] = None;
                        }
                        // A dot at the end of a `\wire` belongs to that wire.
                        if !(classical && offset.is_none() && route_ends[row]) {
                            specials.push(Special { row, line, item, classical });
                        }
                    }
                    Item::Target | Item::Cross { .. } | Item::Phase { .. } => {
                        on_quantum(line)?;
                        self.measured[row] = None;
                        specials.push(Special { row, line, item, classical: false });
                    }
                }
            }
            for (row, switch, line) in after_meter {
                self.switch(row, switch, line, &mut states, &mut touched, &own_meter, &mut labels, &mut hidden)?;
            }
            let first_new = self.placed.partition_point(|placed| placed.column < column - self.offset);
            self.connect(column, &specials, rows, notes)?;
            self.routes(column, first_new, &cells, &mut states, &mut touched, &mut labels, notes)?;
        }

        for row in hidden {
            if let Some(gate) = self.placed.iter().find(|placed| placed.gate.wires.contains(&row)) {
                return Err(ImportError::at(gate.line, "This gate is on a hidden wire, which cannot be shown."));
            }
            notes.add(1, "Hidden wires are shown as ordinary wires.");
        }
        finish(labels, self.placed, notes)
    }

    #[allow(clippy::too_many_arguments)]
    fn switch(
        &mut self,
        row: usize,
        switch: Wire,
        line: usize,
        states: &mut [Wire],
        touched: &mut [bool],
        own_meter: &[Option<usize>],
        labels: &mut [WireLabel],
        hidden: &mut Vec<usize>,
    ) -> Result<(), ImportError> {
        if let Some(index) = own_meter[row] {
            if let Some(meter) = self.placed.get_mut(index) {
                meter.meter = match switch {
                    Wire::Quantum => MeterOutput::Quantum,
                    Wire::Classical => MeterOutput::Classical,
                    Wire::Hidden => MeterOutput::End,
                };
            }
        } else if states[row] != switch {
            match switch {
                Wire::Classical if !touched[row] => labels[row].classical = true,
                Wire::Hidden if !touched[row] => {
                    hidden.push(row);
                    return Ok(());
                }
                Wire::Quantum if !touched[row] => labels[row].classical = false,
                _ => {
                    return Err(ImportError::at(line, "The wire changes type here without a measurement or Reset."));
                }
            }
        }
        states[row] = switch;
        Ok(())
    }

    fn place(&mut self, line: usize, column: usize, gate: GateOp) -> Result<usize, ImportError> {
        if self.placed.len() >= MAX_GATES {
            return Err(too_many_gates(line));
        }
        let meter = MeterOutput::Quantum;
        self.placed.push(Placed {
            line,
            column: column - self.offset,
            gate,
            meter,
            route: None,
            condition: None,
            connector_label: String::new(),
        });
        Ok(self.placed.len() - 1)
    }

    /// Join the controls, targets, swaps and boxes of one column into gates.
    fn connect(
        &mut self,
        column: usize,
        specials: &[Special],
        rows: usize,
        notes: &mut Notes,
    ) -> Result<(), ImportError> {
        let target_row = |row: usize, reach: isize, line: usize| {
            row.checked_add_signed(reach)
                .filter(|&target| target < rows)
                .ok_or_else(|| ImportError::at(line, "A control or swap reaches outside the circuit."))
        };
        // Connector lines as `(top, bottom, line)`; controls on classical wires
        // make conditions instead.
        let mut spans = Vec::new();
        let mut conditions = Vec::new();
        // Dots on classical wires that join nothing themselves: they condition
        // the gate whose line passes through them.
        let mut dots = Vec::new();
        let mut ends = vec![false; rows];
        for special in specials {
            let reach = match special.item {
                Item::Control { offset, .. } | Item::Cross { offset } => *offset,
                _ => None,
            };
            let classical = special.classical;
            if classical && !matches!(special.item, Item::Control { .. }) {
                return Err(ImportError::at(special.line, "This gate is on a classical wire."));
            }
            let Some(reach) = reach else {
                if classical {
                    let value = !matches!(special.item, Item::Control { open: true, .. });
                    dots.push((special.row, value, special.line));
                }
                continue;
            };
            let target = target_row(special.row, reach, special.line)?;
            if let Item::Control { open, .. } = special.item {
                if classical {
                    conditions.push((special.row, target, !*open, special.line));
                    continue;
                }
            }
            ends[target] = true;
            spans.push((special.row.min(target), special.row.max(target), special.line));
        }
        spans.sort_unstable();
        let mut merged: Vec<(usize, usize, usize)> = Vec::new();
        for (top, bottom, line) in spans {
            match merged.last_mut() {
                Some(last) if top <= last.1 => last.1 = last.1.max(bottom),
                _ => merged.push((top, bottom, line)),
            }
        }

        let mut group: Vec<Option<usize>> = vec![None; rows];
        for (index, &(top, bottom, _)) in merged.iter().enumerate() {
            group[top..=bottom].fill(Some(index));
        }
        let mut members: Vec<Vec<&Special>> = merged.iter().map(|_| Vec::new()).collect();
        for special in specials {
            if special.classical {
                continue;
            }
            match group[special.row] {
                Some(index) => members[index].push(special),
                None => self.lone(column, special, notes)?,
            }
        }
        for (&(top, bottom, line), members) in merged.iter().zip(members) {
            if (top..=bottom).any(|row| ends[row] && !members.iter().any(|member| member.row == row)) {
                return Err(ImportError::at(line, "A control or swap points at a cell with nothing it can join (a control on a multi-wire gate has no equivalent)."));
            }
            self.joined(column, line, &members, &ends)?;
        }

        for (row, value, line) in dots {
            // Placed gates of this column whose wires pass around the dot.
            let around = |gate: &&Placed| {
                let wires = &gate.gate.wires;
                !wires.contains(&row) && wires.iter().any(|&wire| wire < row) && wires.iter().any(|&wire| wire > row)
            };
            let target = self.placed.iter().rev().take_while(|gate| gate.column == column - self.offset).find(around);
            let Some(target) = target.and_then(|gate| gate.gate.wires.first().copied()) else {
                return Err(ImportError::at(line, "This control on a classical wire joins nothing."));
            };
            conditions.push((row, target, value, line));
        }
        for (source_row, target, value, line) in conditions {
            let measurement = self.source(source_row, column - self.offset, line)?;
            self.condition(column - self.offset, Link { measurement, target, value, line })?;
        }
        Ok(())
    }

    /// The earlier measurement whose result `row` carries.
    fn source(&self, row: usize, column: usize, line: usize) -> Result<usize, ImportError> {
        let earlier = |index: &usize| self.placed.get(*index).is_some_and(|meter| meter.column < column);
        match (self.meters[row].filter(earlier), self.measured[row].filter(earlier)) {
            (Some(routed), Some(own)) if routed != own => Err(ImportError::at(
                line,
                "It is unclear which result this classical wire carries: it was measured and also receives another result.",
            )),
            (Some(measurement), _) | (None, Some(measurement)) => Ok(measurement),
            (None, None) => Err(ImportError::at(
                line,
                "This control is on a classical wire that no earlier measurement feeds.",
            )),
        }
    }

    /// Condition the gate this column has on the link's target.
    fn condition(&mut self, column: usize, link: Link) -> Result<(), ImportError> {
        let Link { measurement, target, value, line } = link;
        let found = self.placed.iter_mut().rev().take_while(|gate| gate.column == column).find(|gate| {
            gate.gate.operation.can_be_conditioned() && gate.gate.wires.contains(&target)
        });
        let Some(gate) = found else {
            return Err(ImportError::at(line, "Only a gate can be controlled by a classical wire."));
        };
        if gate.condition.is_some() {
            return Err(ImportError::at(line, "Two classical wires control one gate; only one condition is supported."));
        }
        gate.condition = Some(Source { measurement, value });
        Ok(())
    }

    /// A symbol with no connector: a box, or an unjoined target or phase dot.
    fn lone(&mut self, column: usize, special: &Special, notes: &mut Notes) -> Result<(), ImportError> {
        let (row, line) = (special.row, special.line);
        let gate = match special.item {
            Item::Gate { label, latex, .. } => {
                let mut gate = GateOp::new(GateType::SingleQubit, vec![row], label.clone());
                gate.latex = *latex;
                gate
            }
            Item::Target => GateOp::new(GateType::SingleQubit, vec![row], "X"),
            Item::Phase { label, latex } => {
                notes.add(line, "Phase dots on one wire are drawn as boxes labelled P(..).");
                let mut gate = GateOp::new(GateType::SingleQubit, vec![row], format!("P({label})"));
                gate.latex = *latex;
                gate
            }
            _ => return Err(ImportError::at(line, "This control or swap end is not joined to anything.")),
        };
        self.place(line, column, gate).map(|_| ())
    }

    /// The gate made by the symbols on one connector line.
    fn joined(&mut self, column: usize, line: usize, members: &[&Special], ends: &[bool]) -> Result<(), ImportError> {
        let unsupported = || ImportError::at(line, "This combination of controls and gates has no equivalent.");
        let mut controls = Vec::new();
        let mut open_controls = Vec::new();
        let mut targets = Vec::new();
        let mut crosses = Vec::new();
        let mut boxes = Vec::new();
        for member in members {
            match member.item {
                Item::Control { open, .. } => {
                    controls.push(member.row);
                    if *open {
                        open_controls.push(member.row);
                    }
                }
                Item::Target => targets.push(member.row),
                Item::Cross { .. } => crosses.push(member.row),
                // A box the line merely passes would be drawn over.
                Item::Gate { label, latex, .. } | Item::Phase { label, latex } if ends[member.row] => {
                    boxes.push((member.row, label, *latex));
                }
                _ => return Err(unsupported()),
            }
        }
        let mut gate = match (controls.len(), targets.len(), crosses.len(), boxes.as_slice()) {
            (0, 0, 2, []) => GateOp::new(GateType::Swap, crosses, ""),
            (count @ 1.., 1.., 0, []) => {
                controls.extend(targets);
                let mut gate = GateOp::new(GateType::CNOT, controls, "");
                gate.control_count = count;
                gate
            }
            (2, 0, 0, []) => GateOp::new(GateType::CZ, controls, ""),
            (1, 0, 0, &[(row, label, latex)]) => {
                controls.push(row);
                match label.as_str() {
                    "X" => {
                        let mut gate = GateOp::new(GateType::CNOT, controls, "");
                        gate.control_count = 1;
                        gate
                    }
                    "Z" => GateOp::new(GateType::CZ, controls, ""),
                    _ => {
                        let mut gate = GateOp::new(GateType::ControlledPhase, controls, label.clone());
                        gate.latex = latex;
                        gate
                    }
                }
            }
            _ => return Err(unsupported()),
        };
        gate.open_controls = open_controls;
        self.place(line, column, gate).map(|_| ())
    }

    /// Classical wires leaving this column's meters, and connector labels.
    #[allow(clippy::too_many_arguments)]
    fn routes(
        &mut self,
        column: usize,
        first_new: usize,
        cells: &[Vec<Cell>],
        states: &mut [Wire],
        touched: &mut [bool],
        labels: &mut [WireLabel],
        notes: &mut Notes,
    ) -> Result<(), ImportError> {
        let rows = cells.len();
        let at = |row: usize| cells[row].get(column);
        let grid_column = column - self.offset;
        // Rows an arrowhead ends on.
        let mut arrows = vec![false; rows];
        for row in 0..rows {
            if let Some(reach) = at(row).and_then(|cell| cell.arrow) {
                if let Some(end) = row.checked_add_signed(reach).filter(|&end| end < rows) {
                    arrows[end] = true;
                }
            }
        }
        let meter_at = |placed: &[Placed], row: usize| {
            placed[first_new..]
                .iter()
                .position(|placed| {
                    placed.column == grid_column
                        && placed.gate.operation == GateType::Measurement
                        && placed.gate.wires == [row]
                })
                .map(|index| first_new + index)
        };
        let item = |row: usize| at(row).and_then(|cell| cell.item.as_ref());
        let mut written = Vec::new();
        let mut links = Vec::new();
        for row in 0..rows {
            let Some(cell) = at(row) else { continue };
            let Some(reach) = cell.route else { continue };
            let line = cell.line;
            let other = row
                .checked_add_signed(reach)
                .filter(|&other| other < rows)
                .ok_or_else(|| ImportError::at(line, "A classical wire reaches outside the circuit."))?;
            // The wire may be drawn from either end.
            let ends = match (meter_at(&self.placed, row), meter_at(&self.placed, other)) {
                (Some(meter), _) => Some((meter, other)),
                (None, Some(meter)) => Some((meter, row)),
                (None, None) => None,
            };
            if let Some((meter, destination)) = ends {
                if item(destination).is_some() {
                    let value = true;
                    links.push(Link { measurement: meter, target: destination, value, line });
                    continue;
                }
                if states[destination] != Wire::Classical {
                    if touched[destination] {
                        return Err(ImportError::at(line, "The result is sent to a wire that is not classical."));
                    }
                    notes.add(line, "A wire that receives a measurement result is made classical.");
                    labels[destination].classical = true;
                    states[destination] = Wire::Classical;
                }
                if self.placed[meter].route.is_some() {
                    return Err(ImportError::at(line, "A measurement sends its result to two classical wires."));
                }
                let style = if arrows[destination] { ResultStyle::Arrow } else { ResultStyle::Join };
                self.placed[meter].route = Some(Route { row: destination, style });
                written.push((destination, meter));
                continue;
            }
            // No meter in this column: one end is a gate, the other a classical
            // or measured wire, perhaps with a dot on it.
            let dot = |row: usize| matches!(item(row), None | Some(Item::Control { offset: None, .. }));
            let (source, target) = match (dot(row), dot(other)) {
                (false, true) => (other, row),
                (true, false) => (row, other),
                _ => return Err(ImportError::at(line, "A classical wire must join a measurement to a gate.")),
            };
            if states[source] != Wire::Classical && self.measured[source].is_none() {
                return Err(ImportError::at(line, "A classical wire is supported only from a meter or a measured wire."));
            }
            let value = !matches!(item(source), Some(Item::Control { open: true, .. }));
            let measurement = self.source(source, grid_column, line)?;
            links.push(Link { measurement, target, value, line });
        }
        for link in links {
            self.condition(grid_column, link)?;
        }
        for (destination, meter) in written {
            self.meters[destination] = Some(meter);
        }
        for row in 0..rows {
            let Some(cell) = at(row) else { continue };
            let Some(text) = &cell.connector_label else { continue };
            let meters = &self.meters;
            let connected = self.placed[first_new..].iter_mut().find(|placed| {
                placed.column == grid_column
                    && (placed.route.as_ref().is_some_and(|route| route.row == row)
                        || placed.condition.as_ref().is_some_and(|source| meters[row] == Some(source.measurement)))
            });
            match connected {
                Some(placed) => placed.connector_label = text.clone(),
                None => notes.add(cell.line, "A connector label with no connector is ignored."),
            }
        }
        Ok(())
    }
}
