//! Cached cell-grid rendering for search results.

use crate::theme::Palette;
use egui::{
    Color32, ColorImage, Context, Pos2, Rect, ScrollArea, Sense, Stroke, StrokeKind, TextureHandle,
    TextureOptions, Ui, Vec2, vec2,
};
use std::fmt;

/// How the workspace displays the current result.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum ResultViewMode {
    /// Draw the result as a cell grid.
    #[default]
    Grid,
    /// Show the raw RLE text.
    Rle,
}

/// Identifies the source of a displayed result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ResultSourceKey {
    /// The live snapshot at a particular revision.
    Live { revision: u64 },
    /// A stored solution from a particular solution set.
    Solution { epoch: u64, index: usize },
}

/// Identifies the exact generation currently displayed in the workspace.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ResultViewKey {
    pub source: ResultSourceKey,
    pub generation: i32,
}

/// Minimum delay between rebuilding a live result grid in the UI.
///
/// The search thread and WebWorker never wait for this; they keep reporting at
/// their normal interval. Only the grid texture is throttled so a fast search
/// cannot make the UI parse and upload on every frame.
pub(crate) const LIVE_REFRESH_INTERVAL: f64 = 0.1;

const MAX_TEXTURE_SIDE: usize = 4096;
const MAX_GRID_CELLS: usize = 16 * 1024 * 1024;
const MIN_ZOOM: f32 = 1.0;
const MAX_ZOOM: f32 = 128.0;
const ZOOM_STEP: f32 = 1.25;
const VIEWPORT_PADDING: f32 = 2.0;

const GRID_DEAD: Color32 = Color32::from_rgb(238, 243, 245);
const GRID_ALIVE: Color32 = Color32::from_rgb(63, 145, 86);
const GRID_UNKNOWN: Color32 = Color32::from_rgb(126, 102, 179);
/// Warm sequence from early to late dying states.
const GRID_DYING: [Color32; 8] = [
    Color32::from_rgb(234, 190, 80),
    Color32::from_rgb(232, 160, 64),
    Color32::from_rgb(226, 126, 58),
    Color32::from_rgb(216, 94, 66),
    Color32::from_rgb(199, 68, 75),
    Color32::from_rgb(178, 54, 82),
    Color32::from_rgb(151, 47, 82),
    Color32::from_rgb(120, 43, 74),
];

/// A rendered result plus the state of the workspace controls.
pub(crate) struct ResultView {
    mode: ResultViewMode,
    zoom: f32,
    cache: Option<CachedGrid>,
    last_refresh: f64,
}

impl Default for ResultView {
    fn default() -> Self {
        Self {
            mode: ResultViewMode::default(),
            zoom: 1.0,
            cache: None,
            last_refresh: 0.0,
        }
    }
}

impl fmt::Debug for ResultView {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ResultView")
            .field("mode", &self.mode)
            .field("zoom", &self.zoom)
            .field("has_cache", &self.cache.is_some())
            .finish()
    }
}

struct CachedGrid {
    key: ResultViewKey,
    texture: Option<TextureHandle>,
    size: (u32, u32),
    error: Option<String>,
}

impl ResultView {
    pub(crate) const fn mode(&self) -> ResultViewMode {
        self.mode
    }

    pub(crate) const fn set_mode(&mut self, mode: ResultViewMode) {
        self.mode = mode;
    }

    /// Whether the cache no longer matches the displayed result.
    pub(crate) fn needs_refresh(&self, key: ResultViewKey) -> bool {
        self.cache.as_ref().is_none_or(|cache| cache.key != key)
    }

    /// Whether a changed result may be rebuilt at `now`.
    ///
    /// Only successive live snapshots of the same generation are throttled.
    /// The first result, paused results, and explicit source or generation
    /// changes are rebuilt immediately.
    pub(crate) fn can_refresh(&self, key: ResultViewKey, now: f64, live: bool) -> bool {
        let throttled = live
            && self.cache.as_ref().is_some_and(|cache| {
                cache.key.generation == key.generation
                    && matches!(cache.key.source, ResultSourceKey::Live { .. })
                    && matches!(key.source, ResultSourceKey::Live { .. })
            });
        !throttled || now < self.last_refresh || now - self.last_refresh >= LIVE_REFRESH_INTERVAL
    }

    /// Replace the cached grid, building its texture once.
    ///
    /// This is deliberately separate from drawing: while a fast search is
    /// updating snapshots, the UI can keep painting the previous texture until
    /// [`Self::can_refresh`] permits a rebuild.
    pub(crate) fn set_result(
        &mut self,
        key: ResultViewKey,
        grid: Result<RleGrid, GridParseError>,
        ctx: &Context,
        now: f64,
    ) {
        self.last_refresh = now;
        let (texture, size, error) = match grid {
            Ok(grid) => {
                let max_side = ctx
                    .input(|input| input.max_texture_side)
                    .clamp(1, MAX_TEXTURE_SIDE);
                let image = grid.to_image(max_side);
                let texture = ctx.load_texture("result_grid", image, TextureOptions::NEAREST);
                (Some(texture), (grid.width, grid.height), None)
            }
            Err(error) => (None, (0, 0), Some(error.to_string())),
        };
        self.cache = Some(CachedGrid {
            key,
            texture,
            size,
            error,
        });
    }

    /// Drop the cached texture when no result is displayed.
    pub(crate) fn clear(&mut self) {
        self.cache = None;
    }

    pub(crate) fn zoom_percent(&self) -> f32 {
        self.zoom * 100.0
    }

    pub(crate) const fn can_zoom_in(&self) -> bool {
        self.zoom < MAX_ZOOM
    }

    pub(crate) const fn can_zoom_out(&self) -> bool {
        self.zoom > MIN_ZOOM
    }

    pub(crate) fn zoom_in(&mut self) {
        self.zoom = (self.zoom * ZOOM_STEP).min(MAX_ZOOM);
    }

    pub(crate) fn zoom_out(&mut self) {
        self.zoom = (self.zoom / ZOOM_STEP).max(MIN_ZOOM);
    }

    pub(crate) const fn fit(&mut self) {
        self.zoom = MIN_ZOOM;
    }

    /// Draw the cached result grid with scrollbars when it exceeds the viewport.
    pub(crate) fn show_grid(&self, ui: &mut Ui) {
        let Some(cache) = &self.cache else {
            return;
        };
        if let Some(error) = &cache.error {
            ui.label(format!("Cannot render this result as a grid: {error}"));
            return;
        }
        let Some(texture) = &cache.texture else {
            return;
        };
        let (world_w, world_h) = cache.size;
        if world_w == 0 || world_h == 0 {
            return;
        }

        let viewport = vec2(
            ui.available_width().max(120.0),
            ui.available_height().clamp(140.0, 600.0),
        );
        let inner =
            (viewport - vec2(2.0 * VIEWPORT_PADDING, 2.0 * VIEWPORT_PADDING)).max(vec2(1.0, 1.0));
        let fit_cell = (inner.x / world_w as f32)
            .min(inner.y / world_h as f32)
            .clamp(0.001, 48.0);
        let cell_size = fit_cell * self.zoom;
        let image_size = vec2(world_w as f32 * cell_size, world_h as f32 * cell_size);
        let content_size =
            viewport.max(image_size + vec2(2.0 * VIEWPORT_PADDING, 2.0 * VIEWPORT_PADDING));

        ui.allocate_ui_with_layout(viewport, egui::Layout::top_down(egui::Align::Min), |ui| {
            ScrollArea::both()
                .id_salt("result_grid_scroll")
                .max_width(viewport.x)
                .max_height(viewport.y)
                .min_scrolled_width(16.0)
                .min_scrolled_height(16.0)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let (response, painter) = ui.allocate_painter(content_size, Sense::hover());
                    let image_rect = Rect::from_min_size(
                        response.rect.min + ((content_size - image_size) / 2.0).max(Vec2::ZERO),
                        image_size,
                    );

                    painter.image(
                        texture.id(),
                        image_rect,
                        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                        Color32::WHITE,
                    );
                    painter.rect_stroke(
                        image_rect,
                        0.0,
                        Stroke::new(1.0, Palette::new().line_end),
                        StrokeKind::Outside,
                    );

                    if cell_size >= 8.0 {
                        let visible = ui.clip_rect().intersect(image_rect);
                        if visible.is_positive() {
                            let line = Stroke::new(1.0, Color32::from_black_alpha(28));
                            let x0 = ((visible.left() - image_rect.left()) / cell_size)
                                .floor()
                                .clamp(0.0, world_w as f32)
                                as u32;
                            let x1 = ((visible.right() - image_rect.left()) / cell_size)
                                .ceil()
                                .clamp(0.0, world_w as f32)
                                as u32;
                            let y0 = ((visible.top() - image_rect.top()) / cell_size)
                                .floor()
                                .clamp(0.0, world_h as f32)
                                as u32;
                            let y1 = ((visible.bottom() - image_rect.top()) / cell_size)
                                .ceil()
                                .clamp(0.0, world_h as f32)
                                as u32;
                            for x in x0..=x1 {
                                let px = image_rect.left() + x as f32 * cell_size;
                                painter.line_segment(
                                    [
                                        Pos2::new(px, visible.top()),
                                        Pos2::new(px, visible.bottom()),
                                    ],
                                    line,
                                );
                            }
                            for y in y0..=y1 {
                                let py = image_rect.top() + y as f32 * cell_size;
                                painter.line_segment(
                                    [
                                        Pos2::new(visible.left(), py),
                                        Pos2::new(visible.right(), py),
                                    ],
                                    line,
                                );
                            }
                        }
                    }
                });
        });
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GridCell {
    Dead,
    Alive,
    Unknown,
    Dying(u8),
}

impl GridCell {
    const fn priority(self) -> u8 {
        match self {
            Self::Dead => 0,
            Self::Dying(_) => 1,
            Self::Alive => 2,
            Self::Unknown => 3,
        }
    }

    const fn color(self) -> Color32 {
        match self {
            Self::Dead => GRID_DEAD,
            Self::Alive => GRID_ALIVE,
            Self::Unknown => GRID_UNKNOWN,
            Self::Dying(state) => GRID_DYING[(state.saturating_sub(2) as usize) % GRID_DYING.len()],
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RleGrid {
    width: u32,
    height: u32,
    cells: Vec<GridCell>,
}

impl RleGrid {
    pub(crate) fn parse(rle: &str) -> Result<Self, GridParseError> {
        let (width, height, body_start) = parse_header(rle)?;
        let cell_count = (width as usize)
            .checked_mul(height as usize)
            .filter(|count| *count <= MAX_GRID_CELLS)
            .ok_or(GridParseError::TooLarge)?;
        let mut cells = vec![GridCell::Dead; cell_count];
        let bytes = rle.as_bytes();
        let width_usize = width as usize;
        let height_usize = height as usize;
        let mut x = 0usize;
        let mut y = 0usize;
        let mut run: Option<usize> = None;
        let mut prefix: Option<u8> = None;
        let mut i = body_start;

        while i < bytes.len() {
            let byte = bytes[i];
            i += 1;
            match byte {
                b' ' | b'\t' | b'\n' | b'\r' => {}
                b'!' => break,
                b'0'..=b'9' => {
                    let digit = usize::from(byte - b'0');
                    let next = run
                        .unwrap_or(0)
                        .checked_mul(10)
                        .and_then(|count| count.checked_add(digit))
                        .ok_or(GridParseError::RunTooLarge)?;
                    run = Some(next);
                }
                b'p'..=b'y' if prefix.is_none() => {
                    prefix = Some(byte);
                }
                b'A'..=b'Z' if prefix.is_some() => {
                    let p = prefix.take().expect("prefix checked above");
                    let state = 24 * u16::from(p - b'o') + u16::from(byte - b'A') + 1;
                    put_run(
                        &mut cells,
                        &mut x,
                        y,
                        width_usize,
                        height_usize,
                        run.take().unwrap_or(1),
                        state_to_cell(state),
                    )?;
                }
                b'$' => {
                    prefix = None;
                    let rows = run.take().unwrap_or(1);
                    y = y.checked_add(rows).ok_or(GridParseError::TooLarge)?;
                    x = 0;
                }
                b'b' | b'.' | b'o' | b'?' | b'A'..=b'Z' => {
                    prefix = None;
                    let cell = match byte {
                        b'b' | b'.' => GridCell::Dead,
                        b'o' => GridCell::Alive,
                        b'?' => GridCell::Unknown,
                        _ => state_to_cell(u16::from(byte - b'A') + 1),
                    };
                    put_run(
                        &mut cells,
                        &mut x,
                        y,
                        width_usize,
                        height_usize,
                        run.take().unwrap_or(1),
                        cell,
                    )?;
                }
                _ => return Err(GridParseError::InvalidCharacter(byte as char)),
            }
        }

        if prefix.is_some() {
            return Err(GridParseError::InvalidState);
        }
        if run.is_some() {
            return Err(GridParseError::InvalidRun);
        }

        Ok(Self {
            width,
            height,
            cells,
        })
    }

    fn to_image(&self, max_side: usize) -> ColorImage {
        let max_side = max_side.max(1);
        let mut downsample = 1usize;
        while self.width.div_ceil(downsample as u32) as usize > max_side
            || self.height.div_ceil(downsample as u32) as usize > max_side
        {
            downsample += 1;
        }

        if downsample == 1 {
            let pixels = self.cells.iter().map(|cell| cell.color()).collect();
            return ColorImage::new([self.width as usize, self.height as usize], pixels);
        }

        let width = self.width.div_ceil(downsample as u32) as usize;
        let height = self.height.div_ceil(downsample as u32) as usize;
        let mut pixels = Vec::with_capacity(width * height);
        for ty in 0..height {
            let y0 = ty * downsample;
            let y1 = (y0 + downsample).min(self.height as usize);
            for tx in 0..width {
                let x0 = tx * downsample;
                let x1 = (x0 + downsample).min(self.width as usize);
                let mut best = GridCell::Dead;
                for y in y0..y1 {
                    let row = y * self.width as usize;
                    for x in x0..x1 {
                        let cell = self.cells[row + x];
                        if cell.priority() > best.priority() {
                            best = cell;
                        }
                    }
                }
                pixels.push(best.color());
            }
        }
        ColorImage::new([width, height], pixels)
    }
}

const fn state_to_cell(state: u16) -> GridCell {
    if state <= 1 {
        GridCell::Alive
    } else if state > 255 {
        GridCell::Dying(255)
    } else {
        GridCell::Dying(state as u8)
    }
}

fn put_run(
    cells: &mut [GridCell],
    x: &mut usize,
    y: usize,
    width: usize,
    height: usize,
    count: usize,
    cell: GridCell,
) -> Result<(), GridParseError> {
    if count == 0 {
        return Err(GridParseError::InvalidRun);
    }
    if y >= height {
        return Err(GridParseError::OutOfBounds);
    }
    let end = x.checked_add(count).ok_or(GridParseError::OutOfBounds)?;
    if end > width {
        return Err(GridParseError::OutOfBounds);
    }
    cells[y * width + *x..y * width + end].fill(cell);
    *x = end;
    Ok(())
}

fn parse_header(rle: &str) -> Result<(u32, u32, usize), GridParseError> {
    let mut offset = 0usize;
    for line in rle.split_inclusive('\n') {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            offset += line.len();
            continue;
        }
        let mut width = None;
        let mut height = None;
        for field in trimmed.split(',') {
            let Some((name, value)) = field.split_once('=') else {
                continue;
            };
            let Ok(parsed) = value.trim().parse::<u32>() else {
                continue;
            };
            match name.trim() {
                "x" => width = Some(parsed),
                "y" => height = Some(parsed),
                _ => {}
            }
        }
        return match (width, height) {
            (Some(width), Some(height)) if width > 0 && height > 0 => {
                Ok((width, height, offset + line.len()))
            }
            (Some(_), Some(_)) => Err(GridParseError::InvalidSize),
            _ => Err(GridParseError::MissingHeader),
        };
    }
    Err(GridParseError::MissingHeader)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum GridParseError {
    MissingHeader,
    InvalidSize,
    TooLarge,
    RunTooLarge,
    InvalidRun,
    InvalidState,
    OutOfBounds,
    InvalidCharacter(char),
}

impl fmt::Display for GridParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingHeader => f.write_str("missing RLE size header"),
            Self::InvalidSize => f.write_str("invalid RLE size header"),
            Self::TooLarge => f.write_str("the result is too large to display"),
            Self::RunTooLarge => f.write_str("run count is too large"),
            Self::InvalidRun => f.write_str("invalid run count"),
            Self::InvalidState => f.write_str("invalid multi-state token"),
            Self::OutOfBounds => f.write_str("RLE data exceeds the grid size"),
            Self::InvalidCharacter(ch) => write!(f, "unexpected character `{ch}`"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_snapshot_rle_with_unknown_and_dying_states() {
        let grid = RleGrid::parse("x = 4, y = 3, rule = 23/3/3\n.o.?$2o$oB?A!").unwrap();
        assert_eq!(grid.width, 4);
        assert_eq!(grid.height, 3);
        assert_eq!(
            grid.cells,
            vec![
                GridCell::Dead,
                GridCell::Alive,
                GridCell::Dead,
                GridCell::Unknown,
                GridCell::Alive,
                GridCell::Alive,
                GridCell::Dead,
                GridCell::Dead,
                GridCell::Alive,
                GridCell::Dying(2),
                GridCell::Unknown,
                GridCell::Alive,
            ]
        );
    }

    #[test]
    fn rejects_incomplete_or_oversized_grids() {
        assert_eq!(RleGrid::parse("2o!"), Err(GridParseError::MissingHeader));
        assert_eq!(
            RleGrid::parse("x = 2, y = 1\n3o!"),
            Err(GridParseError::OutOfBounds)
        );
        assert_eq!(
            RleGrid::parse("x = 2, y = 2\n2o$"),
            Ok(RleGrid {
                width: 2,
                height: 2,
                cells: vec![
                    GridCell::Alive,
                    GridCell::Alive,
                    GridCell::Dead,
                    GridCell::Dead,
                ],
            })
        );
    }

    #[test]
    fn live_refreshes_are_throttled_but_other_views_are_not() {
        let key = ResultViewKey {
            source: ResultSourceKey::Live { revision: 1 },
            generation: 0,
        };
        let mut view = ResultView::default();
        assert!(view.can_refresh(key, 0.0, true));
        view.cache = Some(CachedGrid {
            key,
            texture: None,
            size: (1, 1),
            error: None,
        });
        view.last_refresh = 10.0;

        let next_live = ResultViewKey {
            source: ResultSourceKey::Live { revision: 2 },
            generation: 0,
        };
        assert!(!view.can_refresh(next_live, 10.05, true));
        assert!(view.can_refresh(next_live, 10.05, false));
        assert!(view.can_refresh(next_live, 10.15, true));
        assert!(view.can_refresh(
            ResultViewKey {
                source: key.source,
                generation: 1,
            },
            10.05,
            true
        ));
        assert!(view.needs_refresh(next_live));
    }

    #[test]
    fn dying_palette_is_distinct_from_other_cell_states() {
        let fixed = [
            GridCell::Dead.color(),
            GridCell::Alive.color(),
            GridCell::Unknown.color(),
        ];
        let mut dying: Vec<_> = (2..10)
            .map(|state| GridCell::Dying(state).color())
            .collect();
        assert!(dying.iter().all(|color| !fixed.contains(color)));
        dying.sort_by_key(|color| color.to_array());
        dying.dedup();
        assert_eq!(dying.len(), GRID_DYING.len());
    }

    #[test]
    fn downsamples_to_the_texture_limit_without_losing_live_cells() {
        let mut cells = vec![GridCell::Dead; 6 * 3];
        cells[10] = GridCell::Alive;
        let grid = RleGrid {
            width: 6,
            height: 3,
            cells,
        };
        let image = grid.to_image(3);
        assert_eq!(image.resolution(), [3, 2]);
        assert!(image.pixels().contains(&GridCell::Alive.color()));
    }
}
