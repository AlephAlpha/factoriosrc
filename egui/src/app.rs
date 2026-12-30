#[cfg(feature = "save")]
use crate::{platform, search::load_search};
use crate::{
    result_view::{ResultSourceKey, ResultView, ResultViewKey},
    search::{Event, Message, SearchApi, spawn_search},
    snapshot::{GenerationSnapshot, SearchSnapshot},
    theme,
};
use documented::{Documented, DocumentedFields};
use eframe::{App as EframeApp, Frame, glow::Context as GlowContext};
use egui::{CentralPanel, Context, Panel, Ui};
use factoriosrc_lib::{
    CellState, Config, KnownCell, RleImportOptions, RleMergeMode, Status, apgcode_from_rle,
    format_known_cells_rle, import_known_cells_rle,
};
#[cfg(feature = "save")]
use serde::{Deserialize, Serialize};
#[cfg(all(feature = "save", not(target_arch = "wasm32")))]
use std::path::{Path, PathBuf};
use std::time::Duration;

const NARROW_SCREEN_WIDTH: f32 = 720.0;

/// Whether the window is narrow enough to use the single-pane layout.
pub(crate) fn is_narrow(ctx: &Context) -> bool {
    ctx.content_rect().width() < NARROW_SCREEN_WIDTH
}

/// Configuration of the application.
#[derive(Debug, Clone, PartialEq, Eq, Documented, DocumentedFields)]
#[cfg_attr(feature = "save", derive(Serialize, Deserialize))]
pub struct AppConfig {
    /// The configuration of the search.
    pub config: Config,

    /// Display/update interval in search steps.
    pub step: usize,

    /// Restart with a slightly larger world after an exhausted search.
    ///
    /// If the diagonal width exists and is smaller than the width, it will be increased by 1.
    /// Otherwise, if the height is greater than the width, the width will increased by 1.
    /// Otherwise, the height will increased by 1.
    ///
    /// If the configuration requires a square world, both the width and the height will be
    /// increased by 1.
    ///
    /// When the world size is increased, the search will be restarted, and the current search
    /// status will be lost.
    pub increase_world_size: bool,

    /// Continue searching after the first solution.
    ///
    /// The search will continue until no more solutions exist, or paused by the user.
    pub no_stop: bool,

    /// A file-name template for exporting found solutions to RLE or apgcode files.
    ///
    /// [`None`] or an empty string means that result export is disabled.
    ///
    /// The template may contain `{placeholder}` fields: `rule`, `width`,
    /// `height`, `period`, `dx`, `dy`, `symmetry`, `transformation`, `index`,
    /// `generation`, and `population`. Numeric fields can be zero-padded with
    /// a format spec, e.g. `{index:04}`. The `rule`, `symmetry`, and
    /// `transformation` fields are sanitized for file names unless the `raw`
    /// spec is used. Parent directories are created as needed, and the
    /// `.rle` extension is appended if missing; templates ending in
    /// `.apgcode` write apgcode (two-state rules only) instead. If the period
    /// is greater than 1 and the template does not contain `{generation}`, a
    /// `_g<generation>` suffix is added before the extension.
    ///
    /// Only used on native platforms; the web UI cannot write files.
    #[cfg_attr(feature = "save", serde(default))]
    pub export: Option<String>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            config: Config::default(),
            step: 100_000,
            increase_world_size: false,
            no_stop: false,
            export: None,
        }
    }
}

/// Application modes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    /// The user is configuring the application.
    #[default]
    Configuring,
    /// The search is running.
    Running,
    /// The search is not started yet, finished, or paused by the user.
    Paused,
}

/// Visibility state for optional UI chrome.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ChromeState {
    /// Whether the configuration sidebar is visible outside setup mode.
    pub show_config: bool,
    /// Whether the details panel is visible.
    pub show_details: bool,
    /// Whether the result history panel is visible.
    pub show_history: bool,
    /// Whether the help window is visible.
    pub show_help: bool,
}

/// Working state for the known-cells editor.
#[derive(Debug, Clone, Default)]
pub struct KnownCellsEditor {
    /// The generation currently shown in the editor.
    pub generation: u32,
    /// Working copy of known cells.
    pub known_cells: Vec<KnownCell>,
    /// The drag target currently being painted.
    pub drag_target: Option<Option<CellState>>,
    /// The last cell touched while dragging.
    pub last_drag_cell: Option<(u32, u32, u32)>,
    /// Number of cells trimmed on the last synchronization.
    pub last_trimmed: usize,
    /// Text buffer for RLE import/export.
    pub rle_buffer: String,
    /// Generation assigned to the first RLE block on import.
    pub rle_start_t: u32,
    /// Horizontal offset for RLE import.
    pub rle_offset_x: i32,
    /// Vertical offset for RLE import.
    pub rle_offset_y: i32,
    /// Last RLE import error, if any.
    pub rle_error: Option<String>,
    /// Last RLE import summary, if any.
    pub rle_summary: Option<String>,
}

/// The main struct of the application.
#[derive(Debug, DocumentedFields)]
pub struct App {
    /// The configuration.
    pub config: AppConfig,
    /// Current mode of the application.
    pub mode: Mode,
    /// Visibility state for optional panels and overlays.
    pub chrome: ChromeState,
    /// Working state for the known-cells editor.
    pub known_cells_editor: Option<KnownCellsEditor>,
    /// A thread to run the search algorithm.
    pub search: Option<Box<dyn SearchApi>>,
    /// The current generation to display.
    pub generation: i32,
    /// The latest live snapshot from the search thread.
    pub live_snapshot: Option<SearchSnapshot>,
    /// Found solutions.
    pub solutions: Vec<SearchSnapshot>,
    /// The solution currently selected in the workspace, if any.
    pub viewing_solution: Option<usize>,
    /// An error message to display.
    pub error: Option<String>,
    /// Search status.
    pub status: Status,
    /// Time elapsed since the start of the search.
    pub elapsed: Duration,
    /// A proxy metric for search progress.
    pub cells_checked: usize,
    /// Whether the reset-configuration confirmation is open.
    pub confirm_reset_config: bool,
    /// Cached cell-grid view and its zoom state.
    pub(crate) result_view: ResultView,
    /// Incremented whenever the live result snapshot is replaced.
    result_live_revision: u64,
    /// Incremented whenever the stored solution set is replaced.
    result_solution_epoch: u64,
    /// A path to save the search state.
    #[cfg(all(feature = "save", not(target_arch = "wasm32")))]
    pub save: Option<PathBuf>,
}

impl Default for App {
    fn default() -> Self {
        Self {
            config: AppConfig::default(),
            mode: Mode::Configuring,
            chrome: ChromeState::default(),
            known_cells_editor: None,
            search: None,
            generation: 0,
            live_snapshot: None,
            solutions: Vec::new(),
            viewing_solution: None,
            error: None,
            status: Status::NotStarted,
            elapsed: Duration::default(),
            cells_checked: 0,
            confirm_reset_config: false,
            result_view: ResultView::default(),
            result_live_revision: 0,
            result_solution_epoch: 0,
            #[cfg(all(feature = "save", not(target_arch = "wasm32")))]
            save: None,
        }
    }
}

impl EframeApp for App {
    fn logic(&mut self, _ctx: &Context, _frame: &mut Frame) {
        #[cfg(all(target_arch = "wasm32", feature = "save"))]
        platform::poll_dropped_files(_ctx);
        self.receive();
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut Frame) {
        self.app_ui(ui);
    }

    fn on_exit(&mut self, _gl: Option<&GlowContext>) {
        if self.mode == Mode::Running || self.mode == Mode::Paused {
            self.stop();
        }
    }
}

impl App {
    /// Draw the full application into the root UI.
    pub(crate) fn app_ui(&mut self, ui: &mut Ui) {
        theme::apply_theme(ui.ctx());
        let narrow = is_narrow(ui.ctx());

        Panel::top("command_bar").show(ui, |ui| {
            self.command_bar(ui, narrow);
        });

        if !narrow {
            if self.mode == Mode::Configuring || self.chrome.show_config {
                Panel::left("setup_sidebar").show(ui, |ui| {
                    self.setup_panel(ui);
                });
            }

            if self.chrome.show_details {
                Panel::right("inspector_panel").show(ui, |ui| {
                    self.inspector_panel(ui);
                });
            }
        }

        Panel::bottom("status_panel").show(ui, |ui| {
            self.status_panel(ui, narrow);
        });

        CentralPanel::default().show(ui, |ui| {
            if narrow && (self.mode == Mode::Configuring || self.chrome.show_config) {
                self.setup_panel(ui);
            } else if narrow && self.chrome.show_details {
                self.inspector_panel(ui);
            } else {
                self.workspace_panel(ui);
            }
        });

        self.help_window(ui.ctx());
        self.known_cells_window(ui.ctx());
        self.reset_config_modal(ui.ctx());
    }

    /// Create a new search backend from the current configuration.
    pub fn new_search(&mut self) {
        assert!(self.mode == Mode::Configuring);
        self.known_cells_editor = None;
        let mut config = self.config.clone();
        if let Err(e) = config.config.check() {
            self.error = Some(e.to_string());
        } else {
            self.error = None;
            self.live_snapshot = None;
            self.solutions.clear();
            self.result_solution_epoch = self.result_solution_epoch.wrapping_add(1);
            self.viewing_solution = None;
            self.search = Some(spawn_search(config));
            self.mode = Mode::Paused;
            self.chrome.show_config = false;
        }
    }

    /// Open a file dialog to load a search state from a file.
    ///
    /// On the web, the result arrives asynchronously and is picked up
    /// by [`App::receive`].
    #[cfg(feature = "save")]
    pub fn load_search_dialog(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            if let Some(path) = platform::pick_load_path() {
                self.load_search(path);
            }
        }
        #[cfg(target_arch = "wasm32")]
        platform::request_load();
    }

    /// Create a new search backend from a file.
    #[cfg(all(feature = "save", not(target_arch = "wasm32")))]
    pub fn load_search(&mut self, path: impl AsRef<Path>) {
        assert!(self.mode == Mode::Configuring);
        self.known_cells_editor = None;

        if let Ok(string) = platform::read_search_state(path) {
            self.load_search_from_string(&string);
        } else {
            self.error = Some("Failed to open the save file.".to_string());
        }
    }

    /// Create a new search backend from a JSON string.
    #[cfg(feature = "save")]
    pub fn load_search_from_string(&mut self, string: &str) {
        assert!(self.mode == Mode::Configuring);
        self.known_cells_editor = None;

        if let Ok((search, config)) = load_search(string) {
            self.config = config;
            self.error = None;
            self.live_snapshot = None;
            self.solutions.clear();
            self.result_solution_epoch = self.result_solution_epoch.wrapping_add(1);
            self.viewing_solution = None;
            self.search = Some(search);
            self.mode = Mode::Paused;
            self.chrome.show_config = false;
        } else {
            self.error = Some("Failed to load the search state.".to_string());
        }
    }

    /// Start or resume the search.
    pub fn start(&mut self) {
        assert!(self.mode == Mode::Running || self.mode == Mode::Paused);

        if let Some(search) = &mut self.search {
            log::debug!("Sending the Start event.");
            search.send(Event::Start);
        }
    }

    /// Pause the search.
    pub fn pause(&mut self) {
        assert!(self.mode == Mode::Running || self.mode == Mode::Paused);

        if let Some(search) = &mut self.search {
            log::debug!("Sending the Pause event.");
            search.send(Event::Pause);
        }
    }

    /// Stop the search and reset the application to the configuring mode.
    pub fn stop(&mut self) {
        assert!(self.mode == Mode::Running || self.mode == Mode::Paused);

        if let Some(search) = self.search.take() {
            search.terminate();
        }

        self.mode = Mode::Configuring;
        self.chrome.show_config = true;
        self.status = Status::NotStarted;
        self.live_snapshot = None;
        if self.viewing_solution.is_none()
            && let Some(last) = self
                .solutions
                .last()
                .and_then(SearchSnapshot::smallest_population)
        {
            self.generation = last.generation;
        }
        self.clamp_generation_to_active();
        self.generation = 0;
        self.cells_checked = 0;
    }

    /// Restore the editable search configuration to defaults.
    ///
    /// The current search, its results, and UI visibility are left unchanged.
    pub fn reset_config(&mut self) {
        self.config = AppConfig::default();
        self.confirm_reset_config = false;
    }

    /// Send an event to the search thread to save the current state.
    #[cfg(feature = "save")]
    pub fn save(&mut self) {
        assert!(self.mode == Mode::Running || self.mode == Mode::Paused);

        if let Some(search) = &mut self.search {
            search.send(Event::Save);
        }
    }

    /// Open a file dialog to save the current state to a file.
    ///
    /// On the web, this triggers a browser download instead.
    #[cfg(feature = "save")]
    pub fn save_dialog(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            if let Some(path) = platform::pick_save_path("save.json") {
                self.save = Some(path);
                self.save();
            }
        }
        #[cfg(target_arch = "wasm32")]
        self.save();
    }

    /// Handle a message from the search thread and update the application state.
    pub fn handle(&mut self, message: Message) {
        match message {
            Message::Snapshot(snapshot) => {
                let solved_snapshot = if snapshot.status == Status::Solved {
                    Some(snapshot.clone())
                } else {
                    None
                };

                self.status = snapshot.status;
                self.elapsed = snapshot.elapsed;
                self.cells_checked = snapshot.cells_checked;
                if snapshot.error.is_some() {
                    self.error = snapshot.error.clone();
                }
                self.live_snapshot = Some(snapshot);
                self.result_live_revision = self.result_live_revision.wrapping_add(1);

                if let Some(solution) = solved_snapshot {
                    self.solutions.push(solution);
                }

                self.clamp_generation_to_active();

                if self
                    .live_snapshot
                    .as_ref()
                    .is_some_and(|snapshot| snapshot.running)
                {
                    self.mode = Mode::Running;
                } else {
                    log::debug!("Search paused.");
                    self.mode = Mode::Paused;
                }
            }
            #[cfg(all(feature = "save", not(target_arch = "wasm32")))]
            Message::Save(string) => {
                if let Some(path) = &self.save.take() {
                    if let Err(e) = platform::write_search_state(path, &string) {
                        log::error!("Failed to save the search state: {e}");
                        self.error = Some("Failed to save the search state.".to_string());
                    } else {
                        log::info!("Search state saved to {}", path.display());
                    }
                }
            }
            #[cfg(all(feature = "save", target_arch = "wasm32"))]
            Message::Save(string) => {
                platform::download_search_state(&string);
            }
        }
    }

    /// Receive and handle a message from the search thread.
    pub fn receive(&mut self) {
        #[cfg(all(target_arch = "wasm32", feature = "save"))]
        for string in platform::take_pending_loads() {
            if self.mode == Mode::Configuring {
                self.load_search_from_string(&string);
            } else {
                log::info!("Ignoring a dropped save file: the search is still running.");
            }
        }

        if let Some(search) = &mut self.search
            && let Some(message) = search.try_recv()
        {
            self.handle(message);
        }
    }

    /// A short label for the current mode.
    pub const fn mode_label(&self) -> &'static str {
        match self.mode {
            Mode::Configuring => "Setup",
            Mode::Running => "Running",
            Mode::Paused => "Paused",
        }
    }

    /// Whether the workspace is currently showing the live snapshot.
    pub fn current_view_is_live(&self) -> bool {
        self.viewing_solution.is_none() && self.live_snapshot.is_some()
    }

    /// Whether a live snapshot is currently available.
    pub fn has_live_snapshot(&self) -> bool {
        self.live_snapshot.is_some()
    }

    /// Index of the solution currently active in the workspace.
    pub fn active_solution_index(&self) -> Option<usize> {
        self.viewing_solution.or_else(|| {
            if self.live_snapshot.is_none() {
                self.solutions.len().checked_sub(1)
            } else {
                None
            }
        })
    }

    /// Return the snapshot currently active in the workspace.
    pub fn active_snapshot(&self) -> Option<&SearchSnapshot> {
        if let Some(index) = self.active_solution_index() {
            self.solutions.get(index)
        } else {
            self.live_snapshot.as_ref()
        }
    }

    /// Return the generation currently shown in the workspace.
    pub fn current_generation_snapshot(&self) -> Option<&GenerationSnapshot> {
        self.active_snapshot()?.generation(self.generation)
    }

    /// Number of generations currently available in the workspace.
    pub fn active_generation_count(&self) -> usize {
        self.active_snapshot()
            .map_or(0, SearchSnapshot::generation_count)
    }

    /// Clamp the selected generation to the active snapshot.
    pub fn clamp_generation_to_active(&mut self) {
        let generation_count = self.active_generation_count();
        if generation_count == 0 {
            self.generation = 0;
        } else {
            let max_generation = generation_count.saturating_sub(1) as i32;
            self.generation = self.generation.clamp(0, max_generation);
        }
    }

    /// Return the population on the currently displayed generation.
    pub fn current_population(&self) -> Option<usize> {
        self.current_generation_snapshot()
            .map(|generation| generation.population)
    }

    /// Return the RLE currently shown in the workspace.
    pub fn current_rle(&self) -> Option<&str> {
        self.current_generation_snapshot()
            .map(|generation| generation.rle.as_str())
    }

    /// Identity of the generation currently shown, used to cache its grid.
    pub(crate) fn current_result_view_key(&self) -> Option<ResultViewKey> {
        let generation = self.current_generation_snapshot()?.generation;
        let source = if self.current_view_is_live() {
            ResultSourceKey::Live {
                revision: self.result_live_revision,
            }
        } else {
            ResultSourceKey::Solution {
                epoch: self.result_solution_epoch,
                index: self.active_solution_index()?,
            }
        };
        Some(ResultViewKey { source, generation })
    }

    /// Copy the currently displayed RLE text to the clipboard.
    pub fn copy_current_rle(&self, ctx: &Context) {
        if let Some(rle) = self.current_rle() {
            ctx.copy_text(rle.to_owned());
        }
    }

    /// Return the apgcode of the generation currently shown in the workspace.
    pub fn current_apgcode(&self) -> Option<String> {
        if self.config.config.parse_rule().ok()?.states > 2 {
            return None;
        }
        apgcode_from_rle(self.current_rle()?)
    }

    /// Copy the currently displayed generation's apgcode to the clipboard.
    pub fn copy_current_apgcode(&self, ctx: &Context) {
        if let Some(apgcode) = self.current_apgcode() {
            ctx.copy_text(apgcode);
        }
    }

    /// Select a stored solution in the workspace.
    pub fn select_solution(&mut self, index: usize) {
        if let Some(solution) = self.solutions.get(index) {
            self.viewing_solution = Some(index);
            if let Some(generation) = solution.smallest_population() {
                self.generation = generation.generation;
            }
            self.clamp_generation_to_active();
        }
    }

    /// Return the workspace to the live snapshot.
    pub fn show_live_view(&mut self) {
        self.viewing_solution = None;
        self.clamp_generation_to_active();
    }

    /// A compact label for the current result source.
    pub fn current_result_source_label(&self) -> String {
        if self.current_view_is_live() {
            "Live".to_string()
        } else if let Some(index) = self.active_solution_index() {
            format!("Solution {}/{}", index + 1, self.solutions.len())
        } else {
            "No data".to_string()
        }
    }

    /// Open the known-cells editor.
    pub fn open_known_cells_editor(&mut self) {
        let period = self.config.config.period.max(1);
        let generation = (self.generation.max(0) as u32).min(period - 1);
        self.known_cells_editor = Some(KnownCellsEditor {
            generation,
            known_cells: self.config.config.known_cells.clone(),
            drag_target: None,
            last_drag_cell: None,
            last_trimmed: 0,
            rle_buffer: String::new(),
            rle_start_t: generation,
            rle_offset_x: 0,
            rle_offset_y: 0,
            rle_error: None,
            rle_summary: None,
        });
    }

    /// Put the current editor generation's known cells into the RLE text box.
    pub fn load_editor_rle_from_current_generation(&mut self) {
        let width = self.config.config.width;
        let height = self.config.config.height;
        let Some(editor) = &mut self.known_cells_editor else {
            return;
        };
        editor.rle_buffer =
            format_known_cells_rle(&editor.known_cells, width, height, editor.generation);
        editor.rle_start_t = editor.generation;
        editor.rle_error = None;
        editor.rle_summary = None;
    }

    /// Import the RLE text into the editor working copy, trimming to the world.
    pub fn import_editor_rle(&mut self, mode: RleMergeMode) {
        let (width, height, period) = (
            self.config.config.width,
            self.config.config.height,
            self.config.config.period,
        );
        let rule_states = self.config.config.parse_rule().ok().map(|r| r.states);
        let Some(editor) = &mut self.known_cells_editor else {
            return;
        };
        let start_t = editor.rle_start_t.min(period.saturating_sub(1));
        editor.rle_start_t = start_t;
        let world = if width > 0 && height > 0 && period > 0 {
            Some((width, height, period))
        } else {
            None
        };
        let options = RleImportOptions {
            origin_x: editor.rle_offset_x,
            origin_y: editor.rle_offset_y,
            start_t,
            world,
            reject_out_of_bounds: false,
            rule_states,
        };
        match import_known_cells_rle(&mut editor.known_cells, &editor.rle_buffer, &options, mode) {
            Ok((imported, skipped)) => {
                editor.rle_summary = Some(if skipped > 0 {
                    format!("Imported {imported} cells ({skipped} out-of-bounds skipped)")
                } else {
                    format!("Imported {imported} cells")
                });
                editor.rle_error = None;
            }
            Err(err) => {
                editor.rle_error = Some(err.to_string());
                editor.rle_summary = None;
            }
        }
    }

    /// Remove out-of-bounds known cells from the live configuration.
    pub fn trim_config_known_cells_to_world(&mut self) -> usize {
        let width = self.config.config.width;
        let height = self.config.config.height;
        let period = self.config.config.period;
        let before = self.config.config.known_cells.len();
        self.config
            .config
            .known_cells
            .retain(|cell| cell.x < width && cell.y < height && cell.t < period);
        before.saturating_sub(self.config.config.known_cells.len())
    }

    /// Remove out-of-bounds known cells from the editor working copy.
    pub fn trim_editor_known_cells_to_world(&mut self) -> usize {
        let Some(editor) = &mut self.known_cells_editor else {
            return 0;
        };
        let width = self.config.config.width;
        let height = self.config.config.height;
        let period = self.config.config.period;
        let before = editor.known_cells.len();
        editor
            .known_cells
            .retain(|cell| cell.x < width && cell.y < height && cell.t < period);
        editor.generation = editor.generation.min(period.saturating_sub(1));
        let trimmed = before.saturating_sub(editor.known_cells.len());
        editor.last_trimmed = trimmed;
        trimmed
    }

    /// Save editor changes back to the live configuration.
    pub fn apply_known_cells_editor(&mut self) {
        if let Some(editor) = self.known_cells_editor.take() {
            self.config.config.known_cells = editor.known_cells;
            self.trim_config_known_cells_to_world();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editor_rle_import_merge_replace_and_atomic_error() {
        let mut app = App::default();
        app.config.config = Config::new("B3/S23", 8, 6, 2);
        app.generation = 1;
        app.config.config.known_cells = vec![KnownCell::new(0, 0, 1, CellState::Dead)];
        app.open_known_cells_editor();

        {
            let editor = app.known_cells_editor.as_mut().unwrap();
            assert_eq!(editor.rle_start_t, 1);
            editor.rle_buffer = "x = 3, y = 1\n?o?".to_string();
            editor.rle_offset_x = 2;
        }
        app.import_editor_rle(RleMergeMode::Merge);
        {
            let editor = app.known_cells_editor.as_ref().unwrap();
            assert!(editor.rle_error.is_none(), "{:?}", editor.rle_error);
            // Existing (0,0,1) kept by Merge, (3,0,1) pinned Alive by `o`.
            assert!(
                editor
                    .known_cells
                    .contains(&KnownCell::new(0, 0, 1, CellState::Dead))
            );
            assert!(
                editor
                    .known_cells
                    .contains(&KnownCell::new(3, 0, 1, CellState::Alive))
            );
            assert_eq!(editor.known_cells.len(), 2);
        }

        // Replace current generation 1 clears (0,0,1) and puts new cells there.
        {
            let editor = app.known_cells_editor.as_mut().unwrap();
            editor.rle_buffer = "o!".to_string();
            editor.rle_offset_x = 0;
        }
        app.import_editor_rle(RleMergeMode::Replace);
        {
            let editor = app.known_cells_editor.as_ref().unwrap();
            assert_eq!(
                editor.known_cells,
                vec![KnownCell::new(0, 0, 1, CellState::Alive)]
            );
        }

        // Bad RLE sets error and leaves draft untouched.
        {
            let editor = app.known_cells_editor.as_mut().unwrap();
            editor.rle_buffer = "o$@".to_string();
        }
        app.import_editor_rle(RleMergeMode::Replace);
        {
            let editor = app.known_cells_editor.as_ref().unwrap();
            assert!(editor.rle_error.is_some());
            assert_eq!(
                editor.known_cells,
                vec![KnownCell::new(0, 0, 1, CellState::Alive)]
            );
        }

        // Out-of-bounds cells are trimmed with a count summary.
        {
            let editor = app.known_cells_editor.as_mut().unwrap();
            editor.rle_buffer = "12o".to_string();
        }
        app.import_editor_rle(RleMergeMode::Merge);
        let editor = app.known_cells_editor.as_ref().unwrap();
        assert!(editor.rle_summary.as_deref().unwrap().contains("skipped"));
        assert!(editor.known_cells.iter().all(|c| c.x < 8));

        // Load current generation roundtrips through Merge back to same set.
        app.load_editor_rle_from_current_generation();
        let before = app.known_cells_editor.as_ref().unwrap().known_cells.clone();
        app.import_editor_rle(RleMergeMode::Replace);
        let editor = app.known_cells_editor.as_ref().unwrap();
        let mut after = editor.known_cells.clone();
        after.sort_by_key(|c| (c.x, c.y, c.t));
        let mut expected = before;
        expected.sort_by_key(|c| (c.x, c.y, c.t));
        assert_eq!(after, expected);
    }

    #[test]
    fn current_apgcode_reads_active_snapshot_and_respects_rule_states() {
        let mut app = App::default();
        app.config.config = Config::new("B3/S23", 3, 3, 1);
        let snapshot = |rle: &str| SearchSnapshot {
            status: Status::Solved,
            running: false,
            elapsed: Duration::ZERO,
            generations: vec![GenerationSnapshot {
                generation: 0,
                population: 4,
                rle: rle.to_string(),
            }],
            cells_checked: 0,
            error: None,
        };
        app.live_snapshot = Some(snapshot("x = 2, y = 2, rule = B3/S23\n2o$2o!"));
        assert_eq!(app.current_apgcode().as_deref(), Some("xs4_33"));

        // Stored solutions take precedence when viewing one.
        app.solutions = vec![snapshot("3o!")];
        app.viewing_solution = Some(0);
        assert_eq!(app.current_apgcode().as_deref(), Some("xs3_7"));

        // Generations rules return None even when a generation has no dying letters.
        app.viewing_solution = None;
        app.config.config = Config::new("3457/357/5", 3, 3, 1);
        app.live_snapshot = Some(snapshot("3o!"));
        assert_eq!(app.current_apgcode(), None);
    }

    #[test]
    fn result_view_key_ignores_live_updates_while_a_solution_is_selected() {
        let snapshot = |status: Status| SearchSnapshot {
            status,
            running: false,
            elapsed: Duration::ZERO,
            generations: vec![GenerationSnapshot {
                generation: 0,
                population: 1,
                rle: "x = 1, y = 1, rule = B3/S23\no!".to_string(),
            }],
            cells_checked: 0,
            error: None,
        };

        let mut app = App::default();
        assert_eq!(app.current_result_view_key(), None);

        app.handle(Message::Snapshot(snapshot(Status::Running)));
        let first_live = app.current_result_view_key().expect("live key");
        app.handle(Message::Snapshot(snapshot(Status::Running)));
        let second_live = app.current_result_view_key().expect("live key");
        assert_ne!(first_live, second_live);

        app.handle(Message::Snapshot(snapshot(Status::Solved)));
        app.select_solution(0);
        let solution = app.current_result_view_key().expect("solution key");

        app.handle(Message::Snapshot(snapshot(Status::Running)));
        assert_eq!(app.current_result_view_key(), Some(solution));

        app.show_live_view();
        assert!(
            app.current_result_view_key()
                .is_some_and(|key| key != solution)
        );
    }

    #[test]
    fn reset_config_restores_defaults_without_touching_ui_state() {
        let mut app = App::default();
        app.config.config = Config::new("B3/S23", 6, 4, 2);
        app.config.config.known_cells = vec![KnownCell::new(1, 1, 0, CellState::Alive)];
        app.config.config.max_population = Some(3);
        app.config.increase_world_size = true;
        app.config.no_stop = true;
        app.config.export = Some("results/{index}".to_string());
        app.confirm_reset_config = true;
        app.chrome.show_details = true;
        app.mode = Mode::Running;

        app.reset_config();

        assert_eq!(app.config, AppConfig::default());
        assert!(!app.confirm_reset_config);
        assert!(app.chrome.show_details);
        assert_eq!(app.mode, Mode::Running);
    }
}
