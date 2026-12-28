//! Parsing RLE strings into known-cell constraints.
//!
//! This module accepts standard RLE (with or without the `x = ..., y = ...`
//! header), an optional `?` token for unknown cells, and Golly extended
//! Generations state letters. Multiple generations can be separated by `!`.

use crate::{CellState, KnownCell};
use std::collections::HashSet;

/// Maximum total number of known cells emitted by a single [`parse_rle`] call.
///
/// This bounds memory deterministically even on systems with overcommitting
/// allocators, where `try_reserve` alone could succeed before pages are written.
const MAX_PARSED_CELLS: usize = 16 * 1024 * 1024;

/// An error that occurs when parsing or importing RLE known cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum RleError {
    /// The `x = ..., y = ...` header is malformed.
    #[error("invalid RLE header")]
    InvalidHeader,
    /// The RLE body contains an unexpected character.
    #[error("unexpected character `{0}` in RLE")]
    InvalidCharacter(char),
    /// A state letter or multi-character state code is malformed.
    #[error("invalid state code in RLE")]
    InvalidState,
    /// A run count is zero or left dangling without a token.
    #[error("invalid run count in RLE")]
    InvalidRunCount,
    /// A state number is larger than 255.
    #[error("RLE state number {0} is out of range (0..=255)")]
    StateOutOfRange(u64),
    /// A cell state is not valid for the number of states of the rule.
    #[error("state {state} is out of range for a rule with {num_states} states")]
    StateExceedsRuleStates {
        /// The state number from the RLE.
        state: u64,
        /// The number of states of the rule.
        num_states: u64,
    },
    /// A coordinate or run count overflowed the supported integer range.
    #[error("RLE coordinates or run count are too large")]
    Overflow,
    /// Too many cells are requested by the RLE.
    #[error("too many cells to import from RLE")]
    TooManyCells,
    /// A known cell falls outside the world bounds.
    #[error("RLE known cell ({x}, {y}, {t}) is outside the world bounds")]
    OutOfBounds {
        /// Horizontal coordinate of the offending cell.
        x: i64,
        /// Vertical coordinate of the offending cell.
        y: i64,
        /// Generation of the offending cell.
        t: u64,
    },
}

/// One generation of a parsed RLE input.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RleBlock {
    /// The dimensions of the block: `(x, y)` from the header if both were
    /// given, otherwise the extent of the explicitly written tokens.
    pub size: (u32, u32),
    /// Known cells as `(x, y, state)` in block-local coordinates. Cells marked
    /// `?` are not included.
    pub cells: Vec<(i32, i32, CellState)>,
}

/// How imported known cells are combined with existing known cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RleMergeMode {
    /// Overlay imported cells: an imported cell replaces an existing cell at
    /// the same `(x, y, t)`, and other existing cells are kept.
    #[default]
    Merge,
    /// Replace entire generations: all existing cells in the generations
    /// covered by the RLE blocks are removed before inserting imported cells.
    Replace,
}

/// Options for converting RLE blocks into [`KnownCell`] values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RleImportOptions {
    /// Horizontal offset added to block-local `x` coordinates.
    pub origin_x: i32,
    /// Vertical offset added to block-local `y` coordinates.
    pub origin_y: i32,
    /// Generation assigned to the first RLE block; block `k` gets `start_t + k`.
    pub start_t: u32,
    /// World bounds as `(width, height, period)`. When `None`, only coordinate
    /// representability in `u32` is checked.
    pub world: Option<(u32, u32, u32)>,
    /// When `true`, return an error on out-of-bounds cells instead of skipping
    /// and counting them.
    pub reject_out_of_bounds: bool,
    /// If set, reject states whose number is `>= num_states`.
    pub rule_states: Option<u64>,
}

impl Default for RleImportOptions {
    fn default() -> Self {
        Self {
            origin_x: 0,
            origin_y: 0,
            start_t: 0,
            world: None,
            reject_out_of_bounds: true,
            rule_states: None,
        }
    }
}

/// Parse an RLE string into one [`RleBlock`] per generation.
///
/// Input may omit the `x = ..., y = ...` header and the `!` terminator of the
/// last block, skip `#` comment lines, and contain arbitrary whitespace.
/// Symbol meanings:
///
/// - `?`: unknown cell (advances the column cursor without constraining it);
/// - `b` or `.`: `Dead` (state 0);
/// - `o`: `Alive` (state 1);
/// - `A`..=`Z`: states 1..=26 (`A` equals `o`);
/// - `p`..=`y` followed by `A`..=`X`: Golly extended states (`pA` is 25).
///
/// When a block has both `x = W` and `y = H` in its header, cells inside that
/// `W` by `H` rectangle that were omitted at line ends or by `$` row jumps are
/// filled with `Dead`; only explicit `?` cells stay unknown. Without a full
/// header, omitted trailing cells stay unknown.
///
/// Blocks terminated by `!` map to consecutive generation indices starting at
/// 0. Interior empty blocks (e.g. from `!!`) are kept as empty blocks so that
/// later blocks keep their generation index. A trailing empty block after the
/// last `!` is not returned.
///
/// # Errors
///
/// Returns an [`RleError`] if the header, characters, state codes, run counts,
/// or coordinate sizes are invalid, or too many cells are requested.
pub fn parse_rle(input: &str) -> Result<Vec<RleBlock>, RleError> {
    let bytes = input.as_bytes();
    let mut pos = 0;
    let mut blocks = Vec::new();
    let mut budget = MAX_PARSED_CELLS;

    loop {
        // Between-block state: skip blank lines, `#` comments and headers.
        let mut bbox = None;
        while pos < bytes.len() {
            let line_end = next_line_end(bytes, pos);
            let trimmed = input[pos..line_end].trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                pos = advance_past_newline(bytes, line_end);
                continue;
            }
            if is_header_line(trimmed) {
                let (x, y) = parse_header_line(trimmed)?;
                bbox = x.zip(y);
                pos = advance_past_newline(bytes, line_end);
                continue;
            }
            break;
        }

        if pos >= bytes.len() {
            break;
        }

        // Body state: scan tokens until `!` or end of input.
        let mut cells = Vec::new();
        let mut cur_x = 0i32;
        let mut cur_y = 0i32;
        let mut max_x = 0i32;
        let mut max_row = 0i32;
        let mut saw_token = false;
        let mut run: Option<u64> = None;
        let mut prefix: Option<u8> = None;

        loop {
            if pos >= bytes.len() {
                if prefix.is_some() {
                    return Err(RleError::InvalidState);
                }
                if run.is_some() {
                    return Err(RleError::InvalidRunCount);
                }
                finish_block(&mut cells, cur_x, cur_y, bbox, &mut budget)?;
                let size = block_size(max_x, max_row, saw_token, cur_y, bbox)?;
                blocks.push(RleBlock { size, cells });
                return Ok(blocks);
            }

            let b = bytes[pos];
            if b == b'\n' || b == b'\r' {
                pos += 1;
                skip_body_comment_lines(input, &mut pos);
                continue;
            }
            if b.is_ascii_whitespace() {
                pos += 1;
                continue;
            }
            if prefix.is_none() && b.is_ascii_digit() {
                let prev = run.unwrap_or(0);
                let next = prev
                    .checked_mul(10)
                    .and_then(|v| v.checked_add(u64::from(b - b'0')))
                    .ok_or(RleError::Overflow)?;
                run = Some(next);
                pos += 1;
                continue;
            }
            if prefix.is_none() && matches!(b, b'p'..=b'y') {
                prefix = Some(b);
                pos += 1;
                continue;
            }

            if let Some(p) = prefix {
                if !(b'A'..=b'X').contains(&b) {
                    return Err(RleError::InvalidState);
                }
                let state_num = 24 * u64::from(p - b'o') + u64::from(b.wrapping_sub(b'A')) + 1;
                let state = state_from_rle_number(state_num)?;
                let count = take_run(&mut run)?;
                push_run(&mut cells, &mut cur_x, cur_y, state, count, &mut budget)?;
                prefix = None;
            } else {
                match b {
                    b'?' => {
                        let count = take_run(&mut run)?;
                        advance_x(&mut cur_x, count)?;
                    }
                    b'b' | b'.' => {
                        let count = take_run(&mut run)?;
                        push_run(
                            &mut cells,
                            &mut cur_x,
                            cur_y,
                            CellState::Dead,
                            count,
                            &mut budget,
                        )?;
                    }
                    b'o' => {
                        let count = take_run(&mut run)?;
                        push_run(
                            &mut cells,
                            &mut cur_x,
                            cur_y,
                            CellState::Alive,
                            count,
                            &mut budget,
                        )?;
                    }
                    b'A'..=b'Z' => {
                        let state_num = u64::from(b - b'A' + 1);
                        let state = state_from_rle_number(state_num)?;
                        let count = take_run(&mut run)?;
                        push_run(&mut cells, &mut cur_x, cur_y, state, count, &mut budget)?;
                    }
                    b'$' => {
                        let rows = take_run(&mut run)?;
                        if let Some((w, h)) = bbox {
                            if cur_y < h {
                                fill_dead_range(&mut cells, cur_x, w, cur_y, &mut budget)?;
                            }
                            let next_y = advance_y(cur_y, rows)?;
                            let start_ry = cur_y.saturating_add(1);
                            let end_ry = next_y.min(h);
                            fill_rows_dead(&mut cells, w, start_ry, end_ry, &mut budget)?;
                            cur_y = next_y;
                        } else {
                            cur_y = advance_y(cur_y, rows)?;
                        }
                        cur_x = 0;
                        pos += 1;
                        continue;
                    }
                    b'!' => {
                        if run.is_some() {
                            return Err(RleError::InvalidRunCount);
                        }
                        finish_block(&mut cells, cur_x, cur_y, bbox, &mut budget)?;
                        let size = block_size(max_x, max_row, saw_token, cur_y, bbox)?;
                        blocks.push(RleBlock { size, cells });
                        pos += 1;
                        break;
                    }
                    _ => return Err(RleError::InvalidCharacter(char_at(input, pos))),
                }
            }

            max_x = max_x.max(cur_x);
            max_row = max_row.max(cur_y);
            saw_token = true;
            pos += 1;
        }
    }

    Ok(blocks)
}

/// Parse an RLE string and convert it to world coordinates as [`KnownCell`]s.
///
/// Returns `(cells, skipped)` where `skipped` is the number of cells dropped
/// because they were out of bounds when
/// [`RleImportOptions::reject_out_of_bounds`] is `false`.
///
/// # Errors
///
/// Returns an [`RleError`] if the RLE is invalid, a kept cell has a state not
/// allowed by [`RleImportOptions::rule_states`], or (with
/// `reject_out_of_bounds`) a cell lies outside `world`.
pub fn parse_known_cells_rle(
    input: &str,
    options: &RleImportOptions,
) -> Result<(Vec<KnownCell>, usize), RleError> {
    let (cells, skipped, _) = collect_known_cells(input, options)?;
    Ok((cells, skipped))
}

/// Parse an RLE string and apply it to `existing` according to `mode`.
///
/// `existing` is left unchanged if parsing or validation fails. Returns
/// `(imported, skipped)` with the number of cells written and the number of
/// out-of-bounds cells skipped.
///
/// # Errors
///
/// Returns the same [`RleError`] values as [`parse_known_cells_rle`].
pub fn import_known_cells_rle(
    existing: &mut Vec<KnownCell>,
    input: &str,
    options: &RleImportOptions,
    mode: RleMergeMode,
) -> Result<(usize, usize), RleError> {
    let (imported_cells, skipped, block_count) = collect_known_cells(input, options)?;

    let mut merged = Vec::with_capacity(existing.len() + imported_cells.len());
    match mode {
        RleMergeMode::Merge => {
            let imported_coords: HashSet<(u32, u32, u32)> =
                imported_cells.iter().map(|c| (c.x, c.y, c.t)).collect();
            merged.extend(
                existing
                    .iter()
                    .copied()
                    .filter(|c| !imported_coords.contains(&(c.x, c.y, c.t))),
            );
        }
        RleMergeMode::Replace => {
            let max_t = options.world.map_or(u64::MAX, |(_, _, p)| u64::from(p));
            merged.extend(existing.iter().copied().filter(|c| {
                let t = u64::from(c.t);
                let start = u64::from(options.start_t);
                let end = start.saturating_add(block_count as u64);
                !(t >= start && t < end && t < max_t)
            }));
        }
    }
    merged.extend(imported_cells.iter().copied());
    *existing = merged;

    Ok((imported_cells.len(), skipped))
}

/// Format the known cells of one generation `t` as non-compact RLE.
///
/// Every cell in `0..width` by `0..height` is written explicitly (`?` for cells
/// without a known state, `.` for `Dead`, `o` for `Alive`, Golly state letters
/// for dying states), with an `x = ..., y = ...` header and `!` terminator, so
/// [`parse_known_cells_rle`] recovers exactly the input cells at generation `t`.
#[must_use]
pub fn format_known_cells_rle(cells: &[KnownCell], width: u32, height: u32, t: u32) -> String {
    let mut out = format!("x = {width}, y = {height}\n");
    for y in 0..height {
        for x in 0..width {
            let state = cells
                .iter()
                .find(|c| (c.x, c.y, c.t) == (x, y, t))
                .map(|c| c.state);
            match state {
                None => out.push('?'),
                Some(CellState::Dead) => out.push('.'),
                Some(CellState::Alive) => out.push('o'),
                Some(CellState::Dying(s)) => {
                    push_state_code(&mut out, u32::from(s));
                }
            }
        }
        out.push(if y + 1 < height { '$' } else { '!' });
        out.push('\n');
    }
    out
}

fn push_state_code(out: &mut String, state_num: u32) {
    if state_num <= 24 {
        out.push(char::from_u32(u32::from(b'A') + state_num.saturating_sub(1)).unwrap_or('A'));
    } else {
        let prefix = b'o' + u8::try_from((state_num - 1) / 24).unwrap_or(0);
        let letter = b'A' + u8::try_from((state_num - 1) % 24).unwrap_or(0);
        out.push(char::from(prefix));
        out.push(char::from(letter));
    }
}

fn collect_known_cells(
    input: &str,
    options: &RleImportOptions,
) -> Result<(Vec<KnownCell>, usize, usize), RleError> {
    let blocks = parse_rle(input)?;
    let block_count = blocks.len();
    let mut cells = Vec::new();
    let mut skipped = 0usize;

    for (k, block) in blocks.into_iter().enumerate() {
        let t64 = u64::from(options.start_t).saturating_add(k as u64);
        for (lx, ly, state) in block.cells {
            let x = i64::from(options.origin_x) + i64::from(lx);
            let y = i64::from(options.origin_y) + i64::from(ly);
            let in_bounds = match options.world {
                Some((w, h, p)) => {
                    x >= 0 && y >= 0 && x < i64::from(w) && y < i64::from(h) && t64 < u64::from(p)
                }
                None => {
                    x >= 0
                        && y >= 0
                        && x <= i64::from(u32::MAX)
                        && y <= i64::from(u32::MAX)
                        && t64 <= u64::from(u32::MAX)
                }
            };

            if !in_bounds {
                if options.reject_out_of_bounds {
                    return Err(RleError::OutOfBounds { x, y, t: t64 });
                }
                skipped += 1;
                continue;
            }

            if let Some(num_states) = options.rule_states {
                let state_num = u64::from(state.number());
                if state_num >= num_states {
                    return Err(RleError::StateExceedsRuleStates {
                        state: state_num,
                        num_states,
                    });
                }
            }

            let x = u32::try_from(x).map_err(|_| RleError::Overflow)?;
            let y = u32::try_from(y).map_err(|_| RleError::Overflow)?;
            let t = u32::try_from(t64).map_err(|_| RleError::Overflow)?;
            cells.push(KnownCell::new(x, y, t, state));
        }
    }

    Ok((cells, skipped, block_count))
}

fn state_from_rle_number(state_num: u64) -> Result<CellState, RleError> {
    let n = u8::try_from(state_num).map_err(|_| RleError::StateOutOfRange(state_num))?;
    Ok(CellState::from_number(n))
}

const fn next_line_end(bytes: &[u8], start: usize) -> usize {
    let mut i = start;
    while i < bytes.len() && bytes[i] != b'\n' {
        i += 1;
    }
    i
}

const fn advance_past_newline(bytes: &[u8], line_end: usize) -> usize {
    if line_end < bytes.len() && bytes[line_end] == b'\n' {
        line_end + 1
    } else {
        line_end
    }
}

fn skip_body_comment_lines(input: &str, pos: &mut usize) {
    let bytes = input.as_bytes();
    while *pos < bytes.len() {
        let line_end = next_line_end(bytes, *pos);
        let trimmed = input[*pos..line_end].trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            *pos = advance_past_newline(bytes, line_end);
        } else {
            break;
        }
    }
}

fn is_header_line(trimmed: &str) -> bool {
    let Some(rest) = trimmed.strip_prefix('x') else {
        return false;
    };
    rest.trim_start().starts_with('=')
}

fn parse_header_line(trimmed: &str) -> Result<(Option<i32>, Option<i32>), RleError> {
    let mut x = None;
    let mut y = None;
    for part in trimmed.split(',') {
        let Some((key, value)) = part.split_once('=') else {
            continue;
        };
        let key = key.trim();
        if key != "x" && key != "y" {
            continue;
        }
        let v: i64 = value.trim().parse().map_err(|_| RleError::InvalidHeader)?;
        if !(0..=i64::from(i32::MAX)).contains(&v) {
            return Err(RleError::InvalidHeader);
        }
        let v = i32::try_from(v).map_err(|_| RleError::InvalidHeader)?;
        if key == "x" {
            x = Some(v);
        } else {
            y = Some(v);
        }
    }
    if x.is_none() {
        return Err(RleError::InvalidHeader);
    }
    Ok((x, y))
}

fn char_at(input: &str, pos: usize) -> char {
    input
        .get(pos..)
        .and_then(|s| s.chars().next())
        .unwrap_or('\u{FFFD}')
}

const fn take_run(run: &mut Option<u64>) -> Result<u64, RleError> {
    match run.take() {
        None => Ok(1),
        Some(0) => Err(RleError::InvalidRunCount),
        Some(n) => Ok(n),
    }
}

fn advance_x(cur_x: &mut i32, count: u64) -> Result<(), RleError> {
    let count = i32::try_from(count).map_err(|_| RleError::Overflow)?;
    *cur_x = cur_x.checked_add(count).ok_or(RleError::Overflow)?;
    Ok(())
}

fn advance_y(cur_y: i32, count: u64) -> Result<i32, RleError> {
    let count = i32::try_from(count).map_err(|_| RleError::Overflow)?;
    cur_y.checked_add(count).ok_or(RleError::Overflow)
}

fn push_run(
    cells: &mut Vec<(i32, i32, CellState)>,
    cur_x: &mut i32,
    y: i32,
    state: CellState,
    count: u64,
    budget: &mut usize,
) -> Result<(), RleError> {
    let count_usize = usize::try_from(count).map_err(|_| RleError::Overflow)?;
    if count_usize > *budget {
        return Err(RleError::TooManyCells);
    }
    let mut next_x = *cur_x;
    advance_x(&mut next_x, count)?;
    cells
        .try_reserve(count_usize)
        .map_err(|_| RleError::TooManyCells)?;
    for x in *cur_x..next_x {
        cells.push((x, y, state));
    }
    *cur_x = next_x;
    *budget -= count_usize;
    Ok(())
}

fn fill_dead_range(
    cells: &mut Vec<(i32, i32, CellState)>,
    x_start: i32,
    x_end: i32,
    y: i32,
    budget: &mut usize,
) -> Result<(), RleError> {
    if x_start >= x_end {
        return Ok(());
    }
    let count = usize::try_from(x_end - x_start).map_err(|_| RleError::Overflow)?;
    if count > *budget {
        return Err(RleError::TooManyCells);
    }
    cells
        .try_reserve(count)
        .map_err(|_| RleError::TooManyCells)?;
    for x in x_start..x_end {
        cells.push((x, y, CellState::Dead));
    }
    *budget -= count;
    Ok(())
}

fn fill_rows_dead(
    cells: &mut Vec<(i32, i32, CellState)>,
    w: i32,
    y_start: i32,
    y_end: i32,
    budget: &mut usize,
) -> Result<(), RleError> {
    if y_start >= y_end || w <= 0 {
        return Ok(());
    }
    let rows = i64::from(y_end) - i64::from(y_start);
    let per_row = usize::try_from(w).map_err(|_| RleError::Overflow)?;
    let total = usize::try_from(rows)
        .map_err(|_| RleError::Overflow)?
        .checked_mul(per_row)
        .ok_or(RleError::TooManyCells)?;
    if total > *budget {
        return Err(RleError::TooManyCells);
    }
    cells
        .try_reserve(total)
        .map_err(|_| RleError::TooManyCells)?;
    for y in y_start..y_end {
        for x in 0..w {
            cells.push((x, y, CellState::Dead));
        }
    }
    *budget -= total;
    Ok(())
}

fn finish_block(
    cells: &mut Vec<(i32, i32, CellState)>,
    cur_x: i32,
    cur_y: i32,
    bbox: Option<(i32, i32)>,
    budget: &mut usize,
) -> Result<(), RleError> {
    if let Some((w, h)) = bbox {
        if cur_y < h {
            fill_dead_range(cells, cur_x, w, cur_y, budget)?;
        }
        let start_ry = cur_y.saturating_add(1);
        fill_rows_dead(cells, w, start_ry, h, budget)?;
    }
    Ok(())
}

fn block_size(
    max_x: i32,
    max_row: i32,
    saw_token: bool,
    cur_y: i32,
    bbox: Option<(i32, i32)>,
) -> Result<(u32, u32), RleError> {
    if let Some((w, h)) = bbox {
        return Ok((
            u32::try_from(w).map_err(|_| RleError::Overflow)?,
            u32::try_from(h).map_err(|_| RleError::Overflow)?,
        ));
    }
    let h = if saw_token {
        max_row.max(cur_y).saturating_add(1)
    } else {
        0
    };
    Ok((
        u32::try_from(max_x).map_err(|_| RleError::Overflow)?,
        u32::try_from(h).map_err(|_| RleError::Overflow)?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Config, World};
    use std::collections::BTreeSet;

    fn cell_set(cells: &[KnownCell]) -> BTreeSet<(u32, u32, u32, CellState)> {
        cells.iter().map(|c| (c.x, c.y, c.t, c.state)).collect()
    }

    fn strict_opts(w: u32, h: u32, p: u32) -> RleImportOptions {
        RleImportOptions {
            world: Some((w, h, p)),
            reject_out_of_bounds: true,
            ..RleImportOptions::default()
        }
    }

    #[test]
    fn glider_with_header_fills_bbox_and_keeps_explicit_cells() {
        let input = "#N Glider\n#O Richard K. Guy\nx = 3, y = 3, rule = B3/S23\nbob$2bo$3o!";
        let blocks = parse_rle(input).unwrap();
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0].size, (3, 3));
        assert_eq!(blocks[0].cells.len(), 9);
        assert!(blocks[0].cells.contains(&(1, 1, CellState::Dead)));
        assert!(blocks[0].cells.contains(&(1, 0, CellState::Alive)));

        // Loose header spacing, no trailing newline or `!`.
        let loose = parse_rle("x=3,y=3\nbob$2bo$3o").unwrap();
        assert_eq!(loose, blocks);
    }

    #[test]
    fn without_header_only_explicit_tokens_are_kept() {
        let blocks = parse_rle("3o$bo").unwrap();
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0].size, (3, 2));
        assert_eq!(blocks[0].cells.len(), 5);
        assert!(!blocks[0].cells.iter().any(|&(x, y, _)| y == 1 && x == 2));

        // Same row body with a full header fills the omitted trailing cell.
        let blocks = parse_rle("x = 3, y = 2\n3o$bo!").unwrap();
        assert_eq!(blocks[0].cells.len(), 6);
        assert!(blocks[0].cells.contains(&(2, 1, CellState::Dead)));
    }

    #[test]
    fn question_mark_cells_are_unknown_even_inside_header_bbox() {
        let blocks = parse_rle("x = 8, y = 1\n5?o?b!").unwrap();
        let cells = &blocks[0].cells;
        assert_eq!(cells.len(), 2);
        assert_eq!(cells[0], (5, 0, CellState::Alive));
        assert_eq!(cells[1], (7, 0, CellState::Dead));
        assert!(!cells.iter().any(|&(x, _, _)| x < 5 || x == 6));

        // `?` gaps in the middle stay unknown while omitted trailing cells fill.
        let blocks = parse_rle("x = 10, y = 1\n5?o2?b!").unwrap();
        assert_eq!(blocks[0].cells.len(), 3);
        assert!(blocks[0].cells.contains(&(5, 0, CellState::Alive)));
        assert!(blocks[0].cells.contains(&(8, 0, CellState::Dead)));
        assert!(blocks[0].cells.contains(&(9, 0, CellState::Dead)));
    }

    #[test]
    fn multi_generation_blocks_and_empty_interior_blocks() {
        let input = "x = 2, y = 1\noo!\n# comment\nx = 2, y = 1\nb?!";
        let (cells, skipped) = parse_known_cells_rle(input, &RleImportOptions::default()).unwrap();
        assert_eq!(skipped, 0);
        assert!(cells.contains(&KnownCell::new(0, 0, 0, CellState::Alive)));
        assert!(cells.contains(&KnownCell::new(1, 0, 0, CellState::Alive)));
        assert!(cells.contains(&KnownCell::new(0, 0, 1, CellState::Dead)));
        assert!(!cells.contains(&KnownCell::new(1, 0, 1, CellState::Dead)));

        // Same-line `!` separation and leading `!` leaving generation 0 free.
        let (cells, _) = parse_known_cells_rle("!3o!", &RleImportOptions::default()).unwrap();
        assert_eq!(cells.len(), 3);
        assert!(cells.iter().all(|c| c.t == 1));

        // Interior `!!` advances the block index; all-`?` block at EOF is kept
        // in block count via parse_rle, and emits no cells.
        let blocks = parse_rle("3o!!2b!").unwrap();
        assert_eq!(blocks.len(), 3);
        assert!(blocks[1].cells.is_empty());

        let blocks = parse_rle("3o!5?").unwrap();
        assert_eq!(blocks.len(), 2);
        assert!(blocks[1].cells.is_empty());
        assert_eq!(blocks[1].size, (5, 1));

        assert!(parse_rle("").unwrap().is_empty());
        assert!(parse_rle("# only comment\n").unwrap().is_empty());
        assert!(parse_rle("5?").unwrap().len() == 1);
    }

    #[test]
    fn skipped_rows_and_early_terminator_fill_within_bbox() {
        let blocks = parse_rle("x = 4, y = 3\n2o$$").unwrap();
        assert_eq!(blocks[0].cells.len(), 12);

        let blocks = parse_rle("x = 4, y = 3\no!").unwrap();
        assert_eq!(blocks[0].cells.len(), 12);
        assert_eq!(
            blocks[0]
                .cells
                .iter()
                .filter(|c| c.2 == CellState::Alive)
                .count(),
            1
        );

        // Body wider than the header does not get extra omitted cells.
        let blocks = parse_rle("x = 2, y = 1\n5o!").unwrap();
        assert_eq!(blocks[0].cells.len(), 5);
    }

    #[test]
    fn generations_states_and_golly_prefixes() {
        let (cells, _) =
            parse_known_cells_rle("o A B X Y Z pA wH 2pA", &RleImportOptions::default()).unwrap();
        let numbers: Vec<u8> = cells.iter().map(|c| c.state.number()).collect();
        assert_eq!(numbers, vec![1, 1, 2, 24, 25, 26, 25, 200, 25, 25]);
        assert_eq!(cells[2].state, CellState::Dying(2));

        // Lowercase `x` at line start is the prefix for state 217, not a header.
        let blocks = parse_rle("xA").unwrap();
        assert_eq!(blocks[0].cells, vec![(0, 0, CellState::from_number(217))]);

        assert_eq!(parse_rle("yX"), Err(RleError::StateOutOfRange(264)));
        assert_eq!(parse_rle("pb"), Err(RleError::InvalidState));
        assert_eq!(parse_rle("p"), Err(RleError::InvalidState));
        assert_eq!(parse_rle("p!"), Err(RleError::InvalidState));
        assert_eq!(parse_rle("p2A"), Err(RleError::InvalidState));
    }

    #[test]
    fn comments_inside_body_are_skipped_at_line_boundaries() {
        let input = "bob$\n# middle comment\nbo$3o!";
        let blocks = parse_rle(input).unwrap();
        assert_eq!(blocks[0].size, (3, 3));
        assert_eq!(blocks[0].cells.len(), 8);
        assert!(!blocks[0].cells.iter().any(|&(x, y, _)| x == 2 && y == 1));
    }

    #[test]
    fn offsets_bounds_and_rule_states() {
        let opts = RleImportOptions {
            origin_x: 2,
            origin_y: 1,
            start_t: 1,
            ..strict_opts(4, 3, 2)
        };
        let (cells, skipped) = parse_known_cells_rle("oo", &opts).unwrap();
        assert_eq!(skipped, 0);
        assert!(cells.contains(&KnownCell::new(2, 1, 1, CellState::Alive)));
        assert!(cells.contains(&KnownCell::new(3, 1, 1, CellState::Alive)));

        let trim_opts = RleImportOptions {
            reject_out_of_bounds: false,
            ..opts
        };
        let (cells, skipped) = parse_known_cells_rle("ooo", &trim_opts).unwrap();
        assert_eq!(cells.len(), 2);
        assert_eq!(skipped, 1);

        let err = parse_known_cells_rle("ooo", &opts).unwrap_err();
        assert_eq!(err, RleError::OutOfBounds { x: 4, y: 1, t: 1 });

        // `start_t + k >= period` is out of bounds, not reduced modulo period.
        let err = parse_known_cells_rle("o!o!", &opts).unwrap_err();
        assert_eq!(err, RleError::OutOfBounds { x: 2, y: 1, t: 2 });

        let gen_opts = RleImportOptions {
            rule_states: Some(2),
            ..RleImportOptions::default()
        };
        assert!(parse_known_cells_rle("oA", &gen_opts).is_ok());
        assert_eq!(
            parse_known_cells_rle("B", &gen_opts),
            Err(RleError::StateExceedsRuleStates {
                state: 2,
                num_states: 2
            })
        );
    }

    #[test]
    fn merge_and_replace_semantics_and_atomicity() {
        let base = vec![
            KnownCell::new(0, 0, 0, CellState::Dead),
            KnownCell::new(1, 0, 0, CellState::Alive),
            KnownCell::new(0, 0, 1, CellState::Alive),
        ];

        let mut merged = base.clone();
        let (n, skipped) = import_known_cells_rle(
            &mut merged,
            "o?",
            &RleImportOptions::default(),
            RleMergeMode::Merge,
        )
        .unwrap();
        assert_eq!((n, skipped), (1, 0));
        // Merge updates (0,0,0) to Alive and keeps (1,0,0) because `?` is skipped.
        assert!(merged.contains(&KnownCell::new(0, 0, 0, CellState::Alive)));
        assert!(merged.contains(&KnownCell::new(1, 0, 0, CellState::Alive)));
        assert!(merged.contains(&KnownCell::new(0, 0, 1, CellState::Alive)));
        assert_eq!(merged.len(), 3);

        let mut replaced = base.clone();
        import_known_cells_rle(
            &mut replaced,
            "o?",
            &RleImportOptions::default(),
            RleMergeMode::Replace,
        )
        .unwrap();
        assert!(replaced.contains(&KnownCell::new(0, 0, 0, CellState::Alive)));
        assert!(!replaced.contains(&KnownCell::new(1, 0, 0, CellState::Alive)));
        assert!(replaced.contains(&KnownCell::new(0, 0, 1, CellState::Alive)));
        assert_eq!(replaced.len(), 2);

        // All-`?` block in Replace mode still clears the covered generation.
        let mut cleared = base;
        import_known_cells_rle(
            &mut cleared,
            "??",
            &RleImportOptions::default(),
            RleMergeMode::Replace,
        )
        .unwrap();
        assert_eq!(cleared.len(), 1);
        assert_eq!(cleared[0].t, 1);

        // Parse error leaves `existing` untouched.
        let snapshot = cleared.clone();
        assert!(
            import_known_cells_rle(
                &mut cleared,
                "o$@",
                &RleImportOptions::default(),
                RleMergeMode::Replace,
            )
            .is_err()
        );
        assert_eq!(cleared, snapshot);
    }

    #[test]
    fn format_roundtrips_all_states_and_partial_world_rle() {
        let original = vec![
            KnownCell::new(0, 0, 1, CellState::Alive),
            KnownCell::new(3, 1, 1, CellState::Dying(2)),
            KnownCell::new(4, 1, 1, CellState::Dying(24)),
            KnownCell::new(0, 2, 1, CellState::Dying(25)),
            KnownCell::new(2, 3, 1, CellState::Dying(200)),
            KnownCell::new(4, 3, 1, CellState::Dead),
        ];
        let formatted = format_known_cells_rle(&original, 5, 4, 1);
        let opts = RleImportOptions {
            start_t: 1,
            rule_states: Some(255),
            ..strict_opts(5, 4, 2)
        };
        let (parsed, skipped) = parse_known_cells_rle(&formatted, &opts).unwrap();
        assert_eq!(skipped, 0);
        assert_eq!(cell_set(&parsed), cell_set(&original));

        // Roundtrip `World::rle` (both compact and non-compact) on a partial world.
        let world_cells = vec![
            KnownCell::new(0, 0, 0, CellState::Dead),
            KnownCell::new(1, 0, 0, CellState::Alive),
            KnownCell::new(5, 4, 0, CellState::Dead),
            KnownCell::new(2, 3, 1, CellState::Alive),
        ];
        let config = Config::new("B3/S23", 7, 6, 2).with_known_cells(world_cells.clone());
        let world = World::new(config).unwrap();
        for t in 0..2u32 {
            let opts = RleImportOptions {
                start_t: t,
                ..strict_opts(7, 6, 2)
            };
            for compact in [true, false] {
                let rle = world.rle(t as i32, compact);
                let (parsed, skipped) = parse_known_cells_rle(&rle, &opts).unwrap();
                assert_eq!(skipped, 0);
                let expected: Vec<KnownCell> =
                    world_cells.iter().copied().filter(|c| c.t == t).collect();
                assert_eq!(
                    cell_set(&parsed),
                    cell_set(&expected),
                    "t={t} compact={compact}"
                );
            }
        }
    }

    #[test]
    fn malformed_inputs_return_errors_without_panicking() {
        for bad in [
            "0b",
            "3o2!",
            "3o2",
            "99999999999999999999999b",
            "x = abc\n3o",
            "x =\n",
        ] {
            assert!(parse_rle(bad).is_err(), "expected error for {bad:?}");
        }
        // Trailing newline / blank lines without `!` terminate cleanly at EOF.
        assert_eq!(parse_rle("3o\n").unwrap()[0].cells.len(), 3);
        assert_eq!(parse_rle("3o\n\n# tail\n").unwrap().len(), 1);
        assert_eq!(parse_rle("999999999b"), Err(RleError::TooManyCells));
        assert_eq!(parse_rle("3o☺"), Err(RleError::InvalidCharacter('☺')));
        assert!(parse_rle("x=3\nxA!").is_ok());
    }

    #[test]
    fn random_inputs_never_panic_and_respect_bounds() {
        let alphabet: &[char] = &[
            'x', 'y', '=', ',', ' ', '\n', '#', '!', '$', '?', 'b', 'o', '.', 'A', 'B', 'X', 'Y',
            'Z', 'p', 'y', '0', '1', '2', '9', '-', '☺', '%', '*',
        ];
        let mut seed: u64 = 0x9E37_79B9_7F4A_7C15;
        for _ in 0..8000 {
            let mut s = String::new();
            let len = (next_rand(&mut seed) % 60) as usize;
            for _ in 0..len {
                let idx = (next_rand(&mut seed) as usize) % alphabet.len();
                s.push(alphabet[idx]);
            }
            let opts = RleImportOptions {
                origin_x: -2,
                origin_y: 1,
                start_t: 1,
                world: Some((8, 6, 3)),
                reject_out_of_bounds: false,
                rule_states: Some(6),
            };
            if let Ok((cells, _)) = parse_known_cells_rle(&s, &opts) {
                for c in cells {
                    assert!(c.x < 8 && c.y < 6 && c.t < 3);
                    assert!(u64::from(c.state.number()) < 6);
                }
            }
        }
    }

    fn next_rand(state: &mut u64) -> u64 {
        *state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        *state
    }
}
