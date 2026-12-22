//! Geometry of barriers and slices, shared by the canvas and the figure exports.

use std::{collections::HashMap, ops::RangeInclusive};

use crate::{
    layout::{ColumnLayout, LabelSize, Rect},
    models::{CircuitDocument, LineId, RenderSettings},
    utils::GateId,
};

/// Clear space kept each side of a line, between it and the columns.
const CLEARANCE: f32 = 2.0;
/// Narrowest gap holding a line. The whole gap selects the line, so it is wide
/// enough to click and never takes clicks from a gate.
const MIN_GAP: f32 = 12.0;

#[derive(Debug, Clone, PartialEq)]
pub struct LineLayout {
    pub id: LineId,
    pub barrier: bool,
    /// Centre of the line.
    pub x: f32,
    pub y_start: f32,
    pub y_end: f32,
    /// The area that selects the line: the whole gap, between the columns.
    pub hit: Rect,
    /// Where a slice's title is drawn.
    pub title: Option<Rect>,
}

impl LineLayout {
    /// The rectangles of the dashed stroke.
    pub fn dashes(&self, settings: &RenderSettings) -> Vec<Rect> {
        let width = settings.line_thickness;
        dashes(self.barrier, self.y_start, self.y_end, settings.zoom())
            .into_iter()
            .map(|(from, to)| Rect { x: self.x - width / 2.0, y: from, width, height: to - from })
            .collect()
    }
}

/// Dashes from `start` to `end`, with one at each end. A slice's are shorter
/// than a barrier's, which tells the two apart.
pub fn dashes(barrier: bool, start: f32, end: f32, zoom: f32) -> Vec<(f32, f32)> {
    let (dash, gap) = if barrier { (6.0, 3.0) } else { (3.0, 3.0) };
    let (dash, gap) = (dash * zoom, gap * zoom);
    let length = end - start;
    if length <= dash {
        return vec![(start, end)];
    }
    let count = ((length + gap) / (dash + gap)).round().max(2.0);
    let step = (length - dash) / (count - 1.0);
    (0..count as usize).map(|i| start + i as f32 * step).map(|y| (y, y + dash)).collect()
}

/// The top and bottom of a line over `wires`: just short of halfway to the next
/// wire, so barriers one above another stay apart.
pub fn line_y_range(settings: &RenderSettings, wires: &RangeInclusive<usize>) -> (f32, f32) {
    let pitch = crate::layout::row_pitch(settings);
    let beyond = (settings.row_gap / 2.0 - settings.zoom()).max(0.0);
    (*wires.start() as f32 * pitch - beyond, *wires.end() as f32 * pitch + settings.gate_size + beyond)
}

/// How much wider the gap at each boundary (0 to `columns`) is than the column
/// gap: enough for a line there to touch nothing and to be clicked. Boundaries
/// without a line are not widened.
pub fn boundary_extra(document: &CircuitDocument, settings: &RenderSettings) -> Vec<f32> {
    let needed = (settings.line_thickness + 2.0 * CLEARANCE * settings.zoom()).max(MIN_GAP * settings.zoom());
    let extra = (needed - settings.column_gap).max(0.0).ceil();
    let mut extras = vec![0.0; document.columns() + 1];
    for line in document.lines() {
        if let Some(at) = extras.get_mut(line.boundary()) {
            *at = extra;
        }
    }
    extras
}

/// Place every line between the laid-out `columns`. Titles that would run into
/// each other are stacked, and a title that would cover one of the `obstacles`
/// (the connector labels) moves above it.
pub fn line_layouts(
    document: &CircuitDocument,
    settings: &RenderSettings,
    columns: &[ColumnLayout],
    titles: &HashMap<GateId, LabelSize>,
    obstacles: &[Rect],
) -> Vec<LineLayout> {
    let zoom = settings.zoom();
    let extras = boundary_extra(document, settings);
    let mut lines: Vec<LineLayout> = document
        .lines()
        .filter_map(|line| {
            let boundary = line.boundary();
            let gap = settings.column_gap + extras.get(boundary).copied()?;
            let x = match columns.get(boundary) {
                Some(column) => column.x - gap / 2.0,
                None => columns.last().map(|column| column.x + column.width + gap / 2.0)?,
            };
            let wires = line.wires(document.rows());
            let (y_start, y_end) = line_y_range(settings, &wires);
            Some(LineLayout {
                id: line.id(),
                barrier: line.is_barrier(),
                x,
                y_start,
                y_end,
                hit: Rect { x: x - gap / 2.0, y: y_start, width: gap, height: y_end - y_start },
                title: None,
            })
        })
        .collect();
    lines.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y_start.total_cmp(&b.y_start)));

    let size_of = |line: &LineLayout| titles.get(&line.id).copied().filter(|size| !line.barrier && size.width > 0.0);
    let tallest = lines.iter().filter_map(size_of).map(|size| size.height).fold(0.0, f32::max);
    // The right edge of the last title on each level.
    let mut levels: Vec<f32> = Vec::new();
    let mut placed: Vec<Rect> = Vec::new();
    for line in &mut lines {
        let Some(size) = size_of(line) else { continue };
        let left = line.x - size.width / 2.0;
        let level = levels.iter().position(|&right| right + 2.0 * CLEARANCE * zoom <= left).unwrap_or(levels.len());
        if level == levels.len() {
            levels.push(0.0);
        }
        levels[level] = left + size.width;
        let bottom = line.y_start - CLEARANCE * zoom - level as f32 * (tallest + CLEARANCE * zoom);
        let mut title = Rect { x: left, y: bottom - size.height, width: size.width, height: size.height };
        // Each move is upwards, past one more of them, so this ends.
        while let Some(below) = obstacles.iter().chain(&placed).find(|other| overlap(&title, other)) {
            title.y = below.y - CLEARANCE * zoom - title.height;
        }
        placed.push(title);
        line.title = Some(title);
    }
    lines
}

fn overlap(a: &Rect, b: &Rect) -> bool {
    a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height
}

#[cfg(test)]
#[path = "layout_lines_tests.rs"]
mod tests;
