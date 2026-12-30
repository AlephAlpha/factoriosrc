use crate::{
    app::{App, AppConfig, Mode, is_narrow},
    help,
    result_view::{ResultViewMode, RleGrid},
    theme::{Palette, badge_text, muted, rle_layout_job, section_title},
};
use egui::{
    Align, Button, CollapsingHeader, Color32, ComboBox, Context, CursorIcon, DragValue, Grid,
    Label, Layout, PopupCloseBehavior, RichText, ScrollArea, Sense, Slider, Stroke, StrokeKind,
    TextEdit, TextWrapMode, Ui, Window, vec2,
};
use factoriosrc_lib::{
    CellState, Config, ConfigHelpField, DEFAULT_EXPORT_TEMPLATE, KnownCell, NewState, RleMergeMode,
    SearchControlHelpField, SearchOrder, Status, Symmetry, Transformation, TranslationCondition,
};

#[derive(Debug, Clone, Default)]
struct ConfigPreview {
    rule_error: Option<String>,
    config_error: Option<String>,
    auto_search_order: Option<String>,
}

fn preview_config(config: &Config) -> ConfigPreview {
    let rule_error = config.parse_rule().err().map(|error| error.to_string());

    let mut preview = config.clone();
    let config_error = preview.check().err().map(|error| error.to_string());
    let auto_search_order = if config.search_order.is_none() && config_error.is_none() {
        preview
            .search_order
            .map(|search_order| search_order.to_string())
    } else {
        None
    };

    ConfigPreview {
        rule_error,
        config_error,
        auto_search_order,
    }
}

fn config_section(ui: &mut Ui, title: &str, add_contents: impl FnOnce(&mut Ui)) {
    ui.group(|ui| {
        ui.set_width(ui.available_width());
        ui.label(section_title(title));
        ui.add_space(4.0);
        add_contents(ui);
    });
    ui.add_space(6.0);
}

fn translation_condition_note(condition: TranslationCondition) -> Option<&'static str> {
    match condition {
        TranslationCondition::Any => None,
        TranslationCondition::NoHorizontal => {
            Some("Horizontal translation is locked by symmetry or transformation.")
        }
        TranslationCondition::NoVertical => {
            Some("Vertical translation is locked by symmetry or transformation.")
        }
        TranslationCondition::NoTranslation => {
            Some("Translation is locked by symmetry or transformation.")
        }
        TranslationCondition::Diagonal => Some("Diagonal translation forces dx = dy."),
        TranslationCondition::Antidiagonal => Some("Anti-diagonal translation forces dx = -dy."),
    }
}

fn normalize_translation(config: &mut Config) {
    match config.translation_condition() {
        TranslationCondition::Any => {}
        TranslationCondition::NoHorizontal => config.dx = 0,
        TranslationCondition::NoVertical => config.dy = 0,
        TranslationCondition::NoTranslation => {
            config.dx = 0;
            config.dy = 0;
        }
        TranslationCondition::Diagonal => config.dy = config.dx,
        TranslationCondition::Antidiagonal => config.dy = -config.dx,
    }
}

fn known_cell_state(known_cells: &[KnownCell], x: u32, y: u32, t: u32) -> Option<CellState> {
    known_cells
        .iter()
        .find(|cell| (cell.x, cell.y, cell.t) == (x, y, t))
        .map(|cell| cell.state)
}

fn set_known_cell(
    known_cells: &mut Vec<KnownCell>,
    x: u32,
    y: u32,
    t: u32,
    state: Option<CellState>,
) {
    known_cells.retain(|cell| (cell.x, cell.y, cell.t) != (x, y, t));
    if let Some(state) = state {
        known_cells.push(KnownCell::new(x, y, t, state));
    }
}

fn cycle_known_cell(known_cells: &mut Vec<KnownCell>, x: u32, y: u32, t: u32) -> Option<CellState> {
    let next = match known_cell_state(known_cells, x, y, t) {
        None => Some(CellState::Alive),
        Some(CellState::Alive) => Some(CellState::Dead),
        Some(CellState::Dead | CellState::Dying(_)) => None,
    };
    set_known_cell(known_cells, x, y, t, next);
    next
}

fn normalize_help_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();

    while let Some(ch) = chars.next() {
        match ch {
            '`' => {}
            '[' => {
                let mut label = String::new();
                for next in chars.by_ref() {
                    if next == ']' {
                        break;
                    }
                    if next != '`' {
                        label.push(next);
                    }
                }
                out.push_str(&label);

                if chars.peek() == Some(&'(') {
                    chars.next();
                    for next in chars.by_ref() {
                        if next == ')' {
                            break;
                        }
                    }
                }
            }
            _ => out.push(ch),
        }
    }

    out.replace("<sub>", "").replace("</sub>", "")
}

/// A tappable help trigger that opens its text in a popup.
///
/// The popup stays open until the trigger is tapped again, the user taps
/// elsewhere, or Escape is pressed.
fn help_button(ui: &mut Ui, help: &str) -> egui::Response {
    let palette = Palette::new();
    let response = ui
        .add(
            Button::new(RichText::new("?").strong().color(palette.accent))
                .frame(false)
                .min_size(vec2(28.0, 24.0)),
        )
        .on_hover_cursor(CursorIcon::Help);
    if response.clicked() {
        // The popup renders on the following frame.
        ui.ctx().request_repaint();
    }

    egui::Popup::from_toggle_button_response(&response)
        .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
        .gap(4.0)
        .show(|ui| {
            let width = (ui.ctx().content_rect().width() - 32.0).clamp(160.0, 280.0);
            ui.set_max_width(width);
            ui.label(help);
        });
    response
}

/// A command-bar button that never wraps its own label in compact mode.
///
/// Keeping the label on one line lets the surrounding `horizontal_wrapped`
/// move the whole button to the next row instead of squeezing it.
fn toolbar_button(ui: &mut Ui, text: &str, compact: bool, enabled: bool) -> egui::Response {
    let mut button = Button::new(text);
    if compact {
        button = button.wrap_mode(TextWrapMode::Extend);
    }
    ui.add_enabled(enabled, button)
}

/// A field label with both hover help and a tap-friendly help trigger.
fn help_label(ui: &mut Ui, label: &str, help: &str) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        ui.label(label).on_hover_text(help);
        help_button(ui, help);
    });
}

impl App {
    /// The setup sidebar shell.
    pub fn setup_panel(&mut self, ui: &mut Ui) {
        let palette = Palette::new();

        ui.heading(section_title("Config"));
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Mode").strong().color(palette.accent));
            let badge = match self.mode {
                Mode::Configuring => badge_text("SETUP", palette.accent),
                Mode::Running => badge_text("RUNNING", palette.warning),
                Mode::Paused => badge_text("PAUSED", palette.subtle_text),
            };
            ui.label(badge);
            ui.separator();
            ui.label(format!(
                "{} x {}  p{}",
                self.config.config.width, self.config.config.height, self.config.config.period,
            ));
        });
        ui.separator();

        ScrollArea::both()
            .id_salt("config_sidebar_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                self.config_panel(ui);
            });
    }

    /// The top command bar shell.
    pub fn command_bar(&mut self, ui: &mut Ui, narrow: bool) {
        let palette = Palette::new();
        let has_rle = self.current_rle().is_some();
        let has_apgcode = self.current_apgcode().is_some();

        if narrow {
            let max_width = (ui.ctx().content_rect().width() - 16.0).max(1.0);
            ui.set_max_width(max_width);
            ui.spacing_mut().button_padding = vec2(6.0, 4.0);
            ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
        }

        ui.horizontal_wrapped(|ui| {
            if !narrow {
                ui.heading(section_title("factoriosrc"));
                if cfg!(target_arch = "wasm32") {
                    ui.label(
                        RichText::new(format!("v{}", env!("CARGO_PKG_VERSION")))
                            .color(palette.subtle_text),
                    );
                    ui.hyperlink_to("GitHub", "https://github.com/AlephAlpha/factoriosrc");
                }
                ui.separator();
            }

            let badge = match self.mode {
                Mode::Configuring => badge_text("SETUP", palette.accent),
                Mode::Running => badge_text("RUNNING", palette.warning),
                Mode::Paused => match self.status {
                    Status::Solved => badge_text("SOLVED", palette.success),
                    Status::NoSolution => badge_text("EXHAUSTED", palette.danger),
                    _ => badge_text("PAUSED", palette.subtle_text),
                },
            };
            ui.label(badge);

            if narrow {
                ui.add_space(2.0);
            } else {
                ui.separator();
            }
            self.control_panel(ui, narrow);

            if narrow {
                ui.add_space(2.0);
            } else {
                ui.separator();
            }
            if (!narrow || has_rle)
                && toolbar_button(ui, "Copy RLE", narrow, has_rle)
                    .on_hover_text(help::COPY_RLE_TOOLTIP)
                    .clicked()
            {
                self.copy_current_rle(ui.ctx());
            }
            if (!narrow || has_apgcode)
                && toolbar_button(ui, "Copy apgcode", narrow, has_apgcode)
                    .on_hover_text(help::COPY_APGCODE_TOOLTIP)
                    .clicked()
            {
                self.copy_current_apgcode(ui.ctx());
            }

            if self.mode != Mode::Configuring {
                let config_label = if self.chrome.show_config {
                    "Hide Config"
                } else {
                    "Config"
                };
                if toolbar_button(ui, config_label, narrow, true)
                    .on_hover_text(help::CONFIG_TOGGLE_TOOLTIP)
                    .clicked()
                {
                    self.chrome.show_config = !self.chrome.show_config;
                    if narrow && self.chrome.show_config {
                        self.chrome.show_details = false;
                    }
                }
            }

            if !narrow || self.mode != Mode::Configuring {
                let details_label = if self.chrome.show_details {
                    "Hide Details"
                } else {
                    "Details"
                };
                if toolbar_button(ui, details_label, narrow, true)
                    .on_hover_text(help::DETAILS_TOGGLE_TOOLTIP)
                    .clicked()
                {
                    self.chrome.show_details = !self.chrome.show_details;
                    if narrow && self.chrome.show_details {
                        self.chrome.show_config = false;
                    }
                }
            }

            if toolbar_button(ui, "Help", narrow, true).clicked() {
                self.chrome.show_help = true;
            }
        });
    }

    /// The optional details panel.
    pub fn inspector_panel(&self, ui: &mut Ui) {
        let palette = Palette::new();

        ui.heading(section_title("Details"));
        ui.separator();

        ScrollArea::vertical()
            .id_salt("details_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let col_w = (ui.available_width() * 0.45).max(48.0);
                Grid::new("details_grid")
                    .num_columns(2)
                    .max_col_width(col_w)
                    .show(ui, |ui| {
                        ui.label(RichText::new("Status").strong().color(palette.accent));
                        ui.label(self.status.to_string());
                        ui.end_row();

                        ui.label(RichText::new("Mode").strong().color(palette.accent));
                        ui.label(self.mode_label());
                        ui.end_row();

                        ui.label(RichText::new("Rule").strong().color(palette.accent));
                        ui.label(&self.config.config.rule_str);
                        ui.end_row();

                        ui.label(RichText::new("World").strong().color(palette.accent));
                        ui.label(format!(
                            "{} x {}  p{}",
                            self.config.config.width,
                            self.config.config.height,
                            self.config.config.period,
                        ));
                        ui.end_row();

                        ui.label(RichText::new("Generation").strong().color(palette.accent));
                        ui.label(self.generation.to_string());
                        ui.end_row();

                        ui.label(RichText::new("Solutions").strong().color(palette.accent));
                        ui.label(self.solutions.len().to_string());
                        ui.end_row();

                        if let Some(population) = self.current_population() {
                            ui.label(RichText::new("Population").strong().color(palette.accent));
                            ui.label(population.to_string());
                            ui.end_row();
                        }

                        ui.label(RichText::new("Checked").strong().color(palette.accent));
                        ui.label(self.cells_checked.to_string());
                        ui.end_row();

                        ui.label(RichText::new("Elapsed").strong().color(palette.accent));
                        ui.label(format!("{:?}", self.elapsed));
                        ui.end_row();
                    });
            });
    }

    /// The main results workspace shell.
    pub fn workspace_panel(&mut self, ui: &mut Ui) {
        let palette = Palette::new();
        let generation_count = self.active_generation_count();
        let active_solution = self.active_solution_index();
        let narrow = is_narrow(ui.ctx());
        let source_badge = if self.current_view_is_live() {
            badge_text("LIVE", palette.accent)
        } else if active_solution.is_some() {
            badge_text("STORED", palette.success)
        } else {
            badge_text("EMPTY", palette.subtle_text)
        };

        if narrow {
            ui.horizontal_wrapped(|ui| {
                ui.heading(section_title("Results"));
                ui.separator();
                ui.label(source_badge.clone());
                ui.label(
                    RichText::new(self.current_result_source_label()).color(palette.subtle_text),
                );

                if self.has_live_snapshot() {
                    ui.separator();
                    if toolbar_button(ui, "Live", true, !self.current_view_is_live())
                        .on_hover_text(help::LIVE_VIEW_TOOLTIP)
                        .clicked()
                    {
                        self.show_live_view();
                    }
                }

                ui.separator();
                let history_label = if self.chrome.show_history {
                    "Hide History"
                } else {
                    "History"
                };
                if toolbar_button(ui, history_label, true, true)
                    .on_hover_text(help::HISTORY_TOGGLE_TOOLTIP)
                    .clicked()
                {
                    self.chrome.show_history = !self.chrome.show_history;
                }
            });

            ui.horizontal_wrapped(|ui| {
                if generation_count > 0 {
                    ui.label(RichText::new("Gen").strong().color(palette.accent))
                        .on_hover_text(help::GENERATION_TOOLTIP);
                    ui.spacing_mut().slider_width = (ui.available_width() * 0.3).clamp(64.0, 130.0);
                    ui.add(
                        Slider::new(
                            &mut self.generation,
                            0..=generation_count.saturating_sub(1) as i32,
                        )
                        .show_value(false),
                    );
                    ui.label(format!(
                        "{} / {}",
                        self.generation,
                        generation_count.saturating_sub(1)
                    ));
                }

                ui.separator();
                ui.label(RichText::new("Solutions").strong().color(palette.accent));
                ui.label(self.solutions.len().to_string());
                if let Some(population) = self.current_population() {
                    ui.separator();
                    ui.label(RichText::new("Pop").strong().color(palette.accent));
                    ui.label(population.to_string());
                }
            });
        } else {
            ui.horizontal_wrapped(|ui| {
                ui.heading(section_title("Results"));
                ui.separator();
                ui.label(source_badge);
                ui.label(
                    RichText::new(self.current_result_source_label()).color(palette.subtle_text),
                );

                if self.has_live_snapshot() {
                    ui.separator();
                    ui.add_enabled_ui(!self.current_view_is_live(), |ui| {
                        if ui
                            .button("Live")
                            .on_hover_text(help::LIVE_VIEW_TOOLTIP)
                            .clicked()
                        {
                            self.show_live_view();
                        }
                    });
                }

                if generation_count > 0 {
                    ui.separator();
                    ui.label(RichText::new("Gen").strong().color(palette.accent))
                        .on_hover_text(help::GENERATION_TOOLTIP);
                    ui.add(
                        Slider::new(
                            &mut self.generation,
                            0..=generation_count.saturating_sub(1) as i32,
                        )
                        .show_value(false)
                        .text("generation"),
                    );
                    ui.label(format!(
                        "{} / {}",
                        self.generation,
                        generation_count.saturating_sub(1)
                    ));
                }

                ui.separator();
                ui.label(RichText::new("Solutions").strong().color(palette.accent));
                ui.label(self.solutions.len().to_string());
                if let Some(population) = self.current_population() {
                    ui.separator();
                    ui.label(RichText::new("Pop").strong().color(palette.accent));
                    ui.label(population.to_string());
                }

                ui.separator();
                let history_label = if self.chrome.show_history {
                    "Hide History"
                } else {
                    "History"
                };
                if ui
                    .button(history_label)
                    .on_hover_text(help::HISTORY_TOGGLE_TOOLTIP)
                    .clicked()
                {
                    self.chrome.show_history = !self.chrome.show_history;
                }
            });
        }

        ui.add_space(6.0);
        if self.chrome.show_history {
            if narrow {
                let history_height = (ui.available_height() * 0.25).clamp(64.0, 140.0);
                self.history_panel(ui, Some(history_height));
                ui.add_space(6.0);
                self.main_panel(ui);
            } else {
                ui.columns(2, |columns| {
                    columns[0].vertical(|ui| {
                        self.main_panel(ui);
                    });

                    columns[1].vertical(|ui| {
                        self.history_panel(ui, None);
                    });
                });
            }
        } else {
            self.main_panel(ui);
        }
    }

    /// Stored solutions and the live-view entry.
    fn history_panel(&mut self, ui: &mut Ui, max_list_height: Option<f32>) {
        ui.group(|ui| {
            ui.set_width(ui.available_width());
            ui.label(section_title("History"));
            ui.add_space(4.0);

            if self.has_live_snapshot() {
                let live_selected = self.current_view_is_live();
                if ui
                    .selectable_label(live_selected, "Live snapshot")
                    .on_hover_text(help::LIVE_HISTORY_TOOLTIP)
                    .clicked()
                {
                    self.show_live_view();
                }
                ui.separator();
            }

            if self.solutions.is_empty() {
                ui.label(muted("No stored solutions."));
            } else {
                let rows: Vec<_> = self
                    .solutions
                    .iter()
                    .enumerate()
                    .map(|(index, solution)| {
                        let best = solution.smallest_population();
                        let generation = best.map_or(0, |generation| generation.generation);
                        let population = best.map_or(0, |generation| generation.population);
                        (index, generation, population)
                    })
                    .collect();
                let selected_solution = self.active_solution_index();

                let mut scroll = ScrollArea::vertical().id_salt("result_history_scroll");
                if let Some(height) = max_list_height {
                    scroll = scroll.max_height(height);
                }
                scroll.show(ui, |ui| {
                    for (index, generation, population) in rows.into_iter().rev() {
                        let selected =
                            !self.current_view_is_live() && selected_solution == Some(index);
                        let label = format!("S{}  g{}  pop {}", index + 1, generation, population);
                        if ui
                            .selectable_label(selected, label)
                            .on_hover_text(help::HISTORY_ENTRY_TOOLTIP)
                            .clicked()
                        {
                            self.select_solution(index);
                        }
                    }
                });
            }
        });
    }

    /// The configuration panel.
    pub fn config_panel(&mut self, ui: &mut Ui) {
        let palette = Palette::new();
        let was_trimmed = self.trim_config_known_cells_to_world();
        self.trim_editor_known_cells_to_world();
        normalize_translation(&mut self.config.config);
        let preview = preview_config(&self.config.config);

        ui.heading(section_title("Configuration"));

        ui.horizontal_wrapped(|ui| {
            let rule_badge = if preview.rule_error.is_none() {
                badge_text("RULE OK", palette.success)
            } else {
                badge_text("RULE ERR", palette.danger)
            };
            ui.label(rule_badge);

            let config_badge = if preview.config_error.is_none() {
                badge_text("READY", palette.accent)
            } else {
                badge_text("INVALID", palette.danger)
            };
            ui.label(config_badge);

            if let Some(search_order) = &preview.auto_search_order {
                ui.label(RichText::new(format!("auto: {search_order}")).color(palette.subtle_text));
            }

            if self.config.config.requires_square() {
                ui.label(RichText::new("square").color(palette.subtle_text));
            }

            if !self.config.config.known_cells.is_empty() {
                ui.label(
                    RichText::new(format!("{} known", self.config.config.known_cells.len()))
                        .color(palette.subtle_text),
                );
            }
        });

        if let Some(error) = &preview.config_error {
            ui.label(RichText::new(error).color(palette.danger));
        }

        ui.separator();

        if was_trimmed > 0 {
            ui.label(
                RichText::new(format!("trimmed {was_trimmed} out-of-bounds known cell(s)"))
                    .color(palette.subtle_text),
            );
            ui.separator();
        }

        let mut should_open_known_cells_editor = false;
        let mut should_confirm_reset = false;

        ui.add_enabled_ui(
            self.mode == Mode::Configuring && self.known_cells_editor.is_none(),
            |ui| {
                ui.push_id("config_form", |ui| {
                    let AppConfig {
                        config,
                        step,
                        increase_world_size,
                        no_stop,
                        export,
                    } = &mut self.config;

                    config_section(ui, "Rule", |ui| {
                        Grid::new("config_rule_section")
                            .striped(true)
                            .num_columns(2)
                            .show(ui, |ui| {
                                help_label(ui, "rule", ConfigHelpField::RuleString.short_help());
                                ui.horizontal(|ui| {
                                    if let Some(error) = &preview.rule_error {
                                        ui.label(RichText::new("ERR").color(Color32::RED))
                                            .on_hover_text(error);
                                    } else {
                                        ui.label(RichText::new("OK").color(palette.success));
                                    }
                                    ui.add(
                                        TextEdit::singleline(&mut config.rule_str)
                                            .id_salt("rule_str_input"),
                                    );
                                });
                                ui.end_row();
                            });
                    });

                    config_section(ui, "World", |ui| {
                        Grid::new("config_world_section")
                            .striped(true)
                            .num_columns(2)
                            .show(ui, |ui| {
                                if config.requires_square() {
                                    let mut size = config.width;

                                    help_label(ui, "width", ConfigHelpField::Width.short_help());
                                    ui.add(
                                        DragValue::new(&mut size).speed(0.1).range(1..=u16::MAX),
                                    );
                                    ui.end_row();

                                    help_label(ui, "height", ConfigHelpField::Height.short_help());
                                    ui.add(
                                        DragValue::new(&mut size).speed(0.1).range(1..=u16::MAX),
                                    );
                                    ui.end_row();

                                    config.width = size;
                                    config.height = size;
                                } else {
                                    help_label(ui, "width", ConfigHelpField::Width.short_help());
                                    ui.add(
                                        DragValue::new(&mut config.width)
                                            .speed(0.1)
                                            .range(1..=u16::MAX),
                                    );
                                    ui.end_row();

                                    help_label(ui, "height", ConfigHelpField::Height.short_help());
                                    ui.add(
                                        DragValue::new(&mut config.height)
                                            .speed(0.1)
                                            .range(1..=u16::MAX),
                                    );
                                    ui.end_row();
                                }

                                help_label(ui, "period", ConfigHelpField::Period.short_help());
                                ui.add(
                                    DragValue::new(&mut config.period)
                                        .speed(0.1)
                                        .range(1..=u16::MAX),
                                );
                                ui.end_row();
                            });

                        if config.requires_square() {
                            ui.label(muted(
                                "Square world required by the current symmetry or transformation.",
                            ));
                        }
                    });

                    config_section(ui, "Motion & Symmetry", |ui| {
                        let translation_condition = config.translation_condition();

                        Grid::new("config_motion_section")
                            .striped(true)
                            .num_columns(2)
                            .show(ui, |ui| {
                                help_label(ui, "symmetry", ConfigHelpField::Symmetry.short_help());
                                ComboBox::from_id_salt("symmetry")
                                    .selected_text(config.symmetry.to_string())
                                    .show_ui(ui, |ui| {
                                        for symmetry in Symmetry::iter() {
                                            ui.selectable_value(
                                                &mut config.symmetry,
                                                symmetry,
                                                symmetry.to_string(),
                                            )
                                            .on_hover_text(symmetry.short_help());
                                        }
                                    });
                                ui.end_row();

                                help_label(
                                    ui,
                                    "transformation",
                                    ConfigHelpField::Transformation.short_help(),
                                );
                                ComboBox::from_id_salt("transformation")
                                    .selected_text(config.transformation.to_string())
                                    .show_ui(ui, |ui| {
                                        for transformation in Transformation::iter() {
                                            ui.selectable_value(
                                                &mut config.transformation,
                                                transformation,
                                                transformation.to_string(),
                                            )
                                            .on_hover_text(transformation.short_help());
                                        }
                                    });
                                ui.end_row();

                                match translation_condition {
                                    TranslationCondition::Any
                                    | TranslationCondition::NoHorizontal
                                    | TranslationCondition::NoVertical
                                    | TranslationCondition::NoTranslation => {
                                        help_label(ui, "dx", ConfigHelpField::Dx.short_help());
                                        ui.add_enabled(
                                            matches!(
                                                translation_condition,
                                                TranslationCondition::Any
                                                    | TranslationCondition::NoVertical
                                            ),
                                            DragValue::new(&mut config.dx)
                                                .speed(0.1)
                                                .range(i16::MIN..=i16::MAX),
                                        );
                                        ui.end_row();

                                        help_label(ui, "dy", ConfigHelpField::Dy.short_help());
                                        ui.add_enabled(
                                            matches!(
                                                translation_condition,
                                                TranslationCondition::Any
                                                    | TranslationCondition::NoHorizontal
                                            ),
                                            DragValue::new(&mut config.dy)
                                                .speed(0.1)
                                                .range(i16::MIN..=i16::MAX),
                                        );
                                        ui.end_row();
                                    }
                                    TranslationCondition::Diagonal => {
                                        let mut translation = config.dx;

                                        help_label(ui, "dx", ConfigHelpField::Dx.short_help());
                                        ui.add(DragValue::new(&mut translation).speed(0.1));
                                        ui.end_row();

                                        help_label(ui, "dy", ConfigHelpField::Dy.short_help());
                                        ui.add(DragValue::new(&mut translation).speed(0.1));
                                        ui.end_row();

                                        config.dx = translation;
                                        config.dy = translation;
                                    }
                                    TranslationCondition::Antidiagonal => {
                                        let mut dx: i32 = config.dx;
                                        let mut dy: i32 = config.dy;

                                        help_label(ui, "dx", ConfigHelpField::Dx.short_help());
                                        ui.add(DragValue::new(&mut dx).speed(0.1));
                                        ui.end_row();

                                        help_label(ui, "dy", ConfigHelpField::Dy.short_help());
                                        ui.add(DragValue::new(&mut dy).speed(0.1));
                                        ui.end_row();

                                        if config.dx == dx {
                                            config.dx = -dy;
                                            config.dy = dy;
                                        } else {
                                            config.dx = dx;
                                            config.dy = -dx;
                                        }
                                    }
                                }
                            });

                        if let Some(note) = translation_condition_note(translation_condition) {
                            ui.label(muted(note));
                        }
                    });

                    config_section(ui, "Search Strategy", |ui| {
                        Grid::new("config_search_section")
                            .striped(true)
                            .num_columns(2)
                            .show(ui, |ui| {
                                help_label(
                                    ui,
                                    "search order",
                                    ConfigHelpField::SearchOrder.short_help(),
                                );
                                ComboBox::from_id_salt("search_order")
                                    .selected_text(config.search_order.map_or_else(
                                        || "auto".to_owned(),
                                        |search_order| search_order.to_string(),
                                    ))
                                    .show_ui(ui, |ui| {
                                        ui.selectable_value(&mut config.search_order, None, "auto")
                                            .on_hover_text(
                                                "The search order is automatically determined.",
                                            );
                                        for search_order in SearchOrder::iter() {
                                            ui.selectable_value(
                                                &mut config.search_order,
                                                Some(search_order),
                                                search_order.to_string(),
                                            )
                                            .on_hover_text(search_order.short_help());
                                        }
                                    });
                                ui.end_row();

                                help_label(
                                    ui,
                                    "reverse order",
                                    ConfigHelpField::ReverseSearchOrder.short_help(),
                                );
                                ui.checkbox(&mut config.reverse_search_order, "");
                                ui.end_row();

                                help_label(ui, "new state", ConfigHelpField::NewState.short_help());
                                ComboBox::from_id_salt("new_state")
                                    .selected_text(config.new_state.to_string())
                                    .show_ui(ui, |ui| {
                                        for new_state in NewState::iter() {
                                            ui.selectable_value(
                                                &mut config.new_state,
                                                new_state,
                                                new_state.to_string(),
                                            )
                                            .on_hover_text(new_state.short_help());
                                        }
                                    });
                                ui.end_row();

                                help_label(
                                    ui,
                                    "rand prob",
                                    ConfigHelpField::RandomProbability.short_help(),
                                );
                                ui.add_enabled_ui(config.new_state == NewState::Random, |ui| {
                                    ui.horizontal(|ui| {
                                        let mut checked = config.random_probability.is_some();
                                        ui.checkbox(&mut checked, "");
                                        let mut dummy = 50;
                                        let pct = if checked {
                                            config.random_probability.get_or_insert(50)
                                        } else {
                                            config.random_probability = None;
                                            &mut dummy
                                        };
                                        ui.add_enabled_ui(checked, |ui| {
                                            ui.add(
                                                DragValue::new(pct)
                                                    .range(0..=100)
                                                    .suffix("%")
                                                    .speed(1.0),
                                            );
                                        });
                                    });
                                });
                                ui.end_row();

                                help_label(ui, "seed", ConfigHelpField::Seed.short_help());
                                ui.add_enabled_ui(config.new_state == NewState::Random, |ui| {
                                    ui.horizontal(|ui| {
                                        let mut checked = config.seed.is_some();
                                        ui.checkbox(&mut checked, "");
                                        let mut dummy = 0;
                                        let seed = if checked {
                                            config.seed.get_or_insert(0)
                                        } else {
                                            config.seed = None;
                                            &mut dummy
                                        };
                                        ui.add_enabled_ui(checked, |ui| {
                                            ui.add(DragValue::new(seed).speed(1.0));
                                        });
                                    });
                                });
                                ui.end_row();
                            });
                    });

                    config_section(ui, "Experimental", |ui| {
                        Grid::new("config_experimental_section")
                            .striped(true)
                            .num_columns(2)
                            .show(ui, |ui| {
                                help_label(
                                    ui,
                                    "phase saving",
                                    ConfigHelpField::PhaseSaving.short_help(),
                                );
                                ui.checkbox(&mut config.phase_saving, "");
                                ui.end_row();

                                help_label(
                                    ui,
                                    "lookahead",
                                    ConfigHelpField::Lookahead.short_help(),
                                );
                                ui.checkbox(&mut config.lookahead, "");
                                ui.end_row();

                                help_label(ui, "backjump", ConfigHelpField::Backjump.short_help());
                                ui.checkbox(&mut config.backjump, "");
                                ui.end_row();

                                help_label(ui, "nogood", ConfigHelpField::Nogood.short_help());
                                ui.checkbox(&mut config.nogood, "");
                                ui.end_row();

                                help_label(
                                    ui,
                                    "nogood capacity",
                                    ConfigHelpField::NogoodCapacity.short_help(),
                                );
                                ui.horizontal(|ui| {
                                    let mut checked = config.nogood_capacity.is_some();
                                    ui.checkbox(&mut checked, "");
                                    let mut dummy = 0;
                                    let capacity = if checked {
                                        config.nogood_capacity.get_or_insert(2048)
                                    } else {
                                        config.nogood_capacity = None;
                                        &mut dummy
                                    };
                                    ui.add_enabled(
                                        checked,
                                        DragValue::new(capacity).speed(1).range(1..=usize::MAX),
                                    );
                                });
                                ui.end_row();

                                help_label(ui, "activity", ConfigHelpField::Activity.short_help());
                                ui.checkbox(&mut config.activity, "");
                                ui.end_row();
                            });
                    });

                    config_section(ui, "Constraints", |ui| {
                        Grid::new("config_constraints_section")
                            .striped(true)
                            .num_columns(2)
                            .show(ui, |ui| {
                                help_label(
                                    ui,
                                    "diagonal width",
                                    ConfigHelpField::DiagonalWidth.short_help(),
                                );
                                ui.add_enabled_ui(!config.requires_no_diagonal_width(), |ui| {
                                    ui.horizontal(|ui| {
                                        let mut checked = config.diagonal_width.is_some();
                                        ui.checkbox(&mut checked, "");
                                        let mut dummy = 0;
                                        let diagonal_width = if checked {
                                            config.diagonal_width.get_or_insert_with(|| {
                                                config.width.min(config.height)
                                            })
                                        } else {
                                            config.diagonal_width = None;
                                            &mut dummy
                                        };
                                        ui.add_enabled_ui(checked, |ui| {
                                            ui.add(
                                                DragValue::new(diagonal_width).speed(0.1).range(
                                                    if checked { 1..=u16::MAX } else { 0..=0 },
                                                ),
                                            );
                                        });
                                    })
                                });
                                ui.end_row();

                                help_label(
                                    ui,
                                    "max population",
                                    ConfigHelpField::MaxPopulation.short_help(),
                                );
                                ui.horizontal(|ui| {
                                    let mut checked = config.max_population.is_some();
                                    ui.checkbox(&mut checked, "");
                                    let mut dummy = 0;
                                    let max_population = if checked {
                                        config
                                            .max_population
                                            .get_or_insert((config.width * config.height) as usize)
                                    } else {
                                        config.max_population = None;
                                        &mut dummy
                                    };
                                    ui.add_enabled_ui(checked, |ui| {
                                        ui.add(DragValue::new(max_population).speed(0.1));
                                    });
                                });
                                ui.end_row();

                                help_label(
                                    ui,
                                    "reduce max",
                                    ConfigHelpField::ReduceMaxPopulation.short_help(),
                                );
                                ui.checkbox(&mut config.reduce_max_population, "");
                                ui.end_row();

                                help_label(
                                    ui,
                                    "skip subperiod",
                                    ConfigHelpField::SkipSubperiod.short_help(),
                                );
                                ui.checkbox(&mut config.skip_subperiod, "");
                                ui.end_row();

                                help_label(
                                    ui,
                                    "skip subsymmetry",
                                    ConfigHelpField::SkipSubsymmetry.short_help(),
                                );
                                ui.checkbox(&mut config.skip_subsymmetry, "");
                                ui.end_row();

                                help_label(
                                    ui,
                                    "disable front",
                                    ConfigHelpField::DisableFront.short_help(),
                                );
                                ui.checkbox(&mut config.disable_front, "");
                                ui.end_row();
                            });

                        if config.requires_no_diagonal_width() {
                            ui.label(muted(
                            "Diagonal width is disabled by the current symmetry or transformation.",
                        ));
                        }
                    });

                    config_section(ui, "Known Cells", |ui| {
                        Grid::new("config_known_cells_section")
                            .striped(true)
                            .num_columns(2)
                            .show(ui, |ui| {
                                help_label(
                                    ui,
                                    "known cells",
                                    ConfigHelpField::KnownCells.short_help(),
                                );
                                ui.label(config.known_cells.len().to_string());
                                ui.end_row();
                            });

                        if ui
                            .button("Edit known cells")
                            .on_hover_text(help::KNOWN_CELLS_EDIT_TOOLTIP)
                            .clicked()
                        {
                            should_open_known_cells_editor = true;
                        }
                    });

                    config_section(ui, "Runtime", |ui| {
                        Grid::new("config_runtime_section")
                            .striped(true)
                            .num_columns(2)
                            .show(ui, |ui| {
                                help_label(
                                    ui,
                                    "increase size",
                                    SearchControlHelpField::IncreaseWorldSize.short_help(),
                                );
                                ui.checkbox(increase_world_size, "");
                                ui.end_row();

                                help_label(
                                    ui,
                                    "no stop",
                                    SearchControlHelpField::NoStop.short_help(),
                                );
                                ui.checkbox(no_stop, "");
                                ui.end_row();

                                if !cfg!(target_arch = "wasm32") {
                                    help_label(
                                        ui,
                                        "export results",
                                        SearchControlHelpField::ExportResults.short_help(),
                                    );
                                    ui.horizontal(|ui| {
                                        let mut checked =
                                            export.as_ref().is_some_and(|s| !s.is_empty());
                                        ui.checkbox(&mut checked, "");
                                        if !checked && export.is_some() {
                                            *export = None;
                                        }
                                        if checked {
                                            if export.as_ref().is_none_or(String::is_empty) {
                                                *export = Some(DEFAULT_EXPORT_TEMPLATE.to_string());
                                            }
                                            ui.add(
                                                TextEdit::singleline(export.as_mut().unwrap())
                                                    .id_salt("export_template_input")
                                                    .desired_width(180.0),
                                            );
                                        }
                                    });
                                    ui.end_row();
                                }

                                help_label(ui, "step", SearchControlHelpField::Step.short_help());
                                ui.add(DragValue::new(step).speed(1.0));
                                ui.end_row();
                            });
                    });

                    ui.add_space(4.0);
                    if ui
                        .button("Reset")
                        .on_hover_text(help::RESET_CONFIG_TOOLTIP)
                        .clicked()
                    {
                        should_confirm_reset = true;
                    }
                });
            },
        );

        if should_open_known_cells_editor {
            self.open_known_cells_editor();
        }
        if should_confirm_reset {
            self.confirm_reset_config = true;
        }
    }

    /// The search control buttons.
    ///
    /// In compact mode, buttons that would be disabled are omitted to keep the
    /// narrow command bar short.
    pub fn control_panel(&mut self, ui: &mut Ui, compact: bool) {
        let paused = self.mode == Mode::Paused;
        let running = self.mode == Mode::Running;

        if self.mode == Mode::Configuring {
            if toolbar_button(ui, "New", compact, true)
                .on_hover_text(help::SEARCH_ACTIONS[0].1)
                .clicked()
            {
                self.new_search();
                if compact {
                    self.chrome.show_details = false;
                }
            }

            #[cfg(feature = "save")]
            if toolbar_button(ui, "Load", compact, true)
                .on_hover_text(help::SEARCH_ACTIONS[1].1)
                .clicked()
            {
                self.load_search_dialog();
                if compact {
                    self.chrome.show_details = false;
                }
            }
        } else {
            if !compact || paused {
                let text = match self.status {
                    Status::NotStarted => "Start",
                    Status::Running => "Resume",
                    _ => "Next",
                };

                let hover_text = match self.status {
                    Status::NotStarted => help::SEARCH_ACTIONS[2].1,
                    Status::Running => help::SEARCH_ACTIONS[2].1,
                    _ => help::SEARCH_ACTIONS[3].1,
                };

                if toolbar_button(ui, text, compact, paused)
                    .on_hover_text(hover_text)
                    .clicked()
                {
                    self.start();
                    if compact {
                        self.chrome.show_config = false;
                        self.chrome.show_details = false;
                    }
                }
            }

            if (!compact || running)
                && toolbar_button(ui, "Pause", compact, running)
                    .on_hover_text(help::SEARCH_ACTIONS[4].1)
                    .clicked()
            {
                self.pause();
            }

            if toolbar_button(ui, "Stop", compact, true)
                .on_hover_text(help::SEARCH_ACTIONS[6].1)
                .clicked()
            {
                self.stop();
            }

            #[cfg(feature = "save")]
            if (!compact || paused)
                && toolbar_button(ui, "Save", compact, paused)
                    .on_hover_text(help::SEARCH_ACTIONS[5].1)
                    .clicked()
            {
                self.save_dialog();
            }
        }
    }

    /// The status panel.
    pub fn status_panel(&self, ui: &mut Ui, narrow: bool) {
        let palette = Palette::new();

        ui.horizontal_wrapped(|ui| {
            if let Some(err) = &self.error {
                ui.label(RichText::new(err.to_string()).color(Color32::RED));
            } else {
                let status = if self.status == Status::Running && self.mode == Mode::Paused {
                    "Paused."
                } else {
                    self.status.short_help()
                };

                ui.label(RichText::new(status).strong().color(palette.text));
            }

            if narrow {
                return;
            }

            ui.separator();

            ui.label("View:");
            ui.label(self.current_result_source_label());

            ui.separator();

            ui.label("Solutions:");
            ui.label(self.solutions.len().to_string());

            if let Some(population) = self.current_population() {
                ui.separator();

                ui.label("Pop:").on_hover_text(help::POPULATION_TOOLTIP);
                ui.label(population.to_string());
            }

            if self.mode == Mode::Paused {
                ui.separator();

                ui.label("Time:");
                ui.label(format!("{:?}", self.elapsed));

                ui.separator();

                ui.label("Checked:").on_hover_text(help::CHECKED_TOOLTIP);
                ui.label(self.cells_checked.to_string());
            }
        });
    }

    /// The main panel.
    pub fn main_panel(&mut self, ui: &mut Ui) {
        let palette = Palette::new();
        let has_result = self.current_rle().is_some();

        ui.group(|ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(self.current_result_source_label())
                        .strong()
                        .color(palette.accent),
                );

                if let Some(index) = self.active_solution_index()
                    && let Some(solution) = self.solutions.get(index)
                    && let Some(best) = solution.smallest_population()
                {
                    ui.separator();
                    ui.label(
                        RichText::new(format!("best g{} pop {}", best.generation, best.population))
                            .color(palette.subtle_text),
                    );
                }

                if has_result {
                    ui.separator();
                    if ui
                        .selectable_label(self.result_view.mode() == ResultViewMode::Grid, "Grid")
                        .on_hover_text(help::RESULT_GRID_TOOLTIP)
                        .clicked()
                    {
                        self.result_view.set_mode(ResultViewMode::Grid);
                    }
                    if ui
                        .selectable_label(self.result_view.mode() == ResultViewMode::Rle, "RLE")
                        .on_hover_text(help::RESULT_RLE_TOOLTIP)
                        .clicked()
                    {
                        self.result_view.set_mode(ResultViewMode::Rle);
                    }

                    if self.result_view.mode() == ResultViewMode::Grid {
                        ui.separator();
                        if ui
                            .add_enabled(self.result_view.can_zoom_out(), Button::new("-"))
                            .on_hover_text("Zoom out")
                            .clicked()
                        {
                            self.result_view.zoom_out();
                        }
                        ui.label(format!("{:.0}%", self.result_view.zoom_percent()))
                            .on_hover_text(help::RESULT_ZOOM_TOOLTIP);
                        if ui
                            .add_enabled(self.result_view.can_zoom_in(), Button::new("+"))
                            .on_hover_text("Zoom in")
                            .clicked()
                        {
                            self.result_view.zoom_in();
                        }
                        if ui
                            .button("Fit")
                            .on_hover_text("Fit the whole result in the view")
                            .clicked()
                        {
                            self.result_view.fit();
                        }
                    }
                }
            });
            ui.separator();

            if !has_result {
                self.result_view.clear();
                ui.add_space(18.0);
                ui.label(muted("No snapshot yet."));
            } else {
                match self.result_view.mode() {
                    ResultViewMode::Grid => {
                        if let Some(key) = self.current_result_view_key() {
                            let now = ui.input(|input| input.time);
                            let live = self.mode == Mode::Running && self.current_view_is_live();
                            if self.result_view.needs_refresh(key)
                                && self.result_view.can_refresh(key, now, live)
                            {
                                let parsed = self.current_rle().map(RleGrid::parse);
                                if let Some(parsed) = parsed {
                                    self.result_view.set_result(key, parsed, ui.ctx(), now);
                                }
                            }
                            self.result_view.show_grid(ui);
                        }
                    }
                    ResultViewMode::Rle => {
                        if let Some(rle) = self.current_rle() {
                            ScrollArea::both().auto_shrink(false).show(ui, |ui| {
                                ui.add(Label::new(rle_layout_job(rle)).extend());
                            });
                        }
                    }
                }

                if self.mode == Mode::Running && self.current_view_is_live() {
                    ui.ctx().request_repaint();
                }
            }
        });
    }

    /// Ensure generation stays within bounds when workspace controls mutate it.
    pub fn clamp_workspace_generation(&mut self) {
        self.clamp_generation_to_active();
    }

    /// Confirmation for resetting the editable configuration.
    pub fn reset_config_modal(&mut self, ctx: &Context) {
        if !self.confirm_reset_config {
            return;
        }

        let mut reset = false;
        let mut cancel = false;
        let modal_width = (ctx.content_rect().width() - 32.0).clamp(220.0, 360.0);
        egui::Modal::new(egui::Id::unique("reset_config_modal")).show(ctx, |ui| {
            ui.set_max_width(modal_width);
            ui.heading("Reset configuration");
            ui.add_space(4.0);
            ui.label(
                "Reset all editable search settings to their defaults and clear known cells?",
            );
            ui.label(muted(
                "The current search and its results are kept. The new settings take effect when you start a new search.",
            ));
            ui.add_space(8.0);
            ui.separator();
            ui.horizontal(|ui| {
                if ui.button("Cancel").clicked() {
                    cancel = true;
                }
                if ui.button("Reset").clicked() {
                    reset = true;
                }
            });
        });

        if reset {
            self.reset_config();
        } else if cancel || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.confirm_reset_config = false;
        }
    }

    /// The on-demand help window.
    pub fn help_window(&mut self, ctx: &Context) {
        let mut open = self.chrome.show_help;
        let viewport_size = ctx.content_rect().size();
        let max_size = vec2(
            (viewport_size.x * 0.95).min(viewport_size.x),
            (viewport_size.y * 0.92).min(viewport_size.y),
        );

        Window::new("Help")
            .open(&mut open)
            .resizable(true)
            .default_size(vec2(560.0, 480.0))
            .min_size(vec2(220.0, 160.0))
            .max_size(max_size)
            .constrain(true)
            .show(ctx, |ui| {
                ScrollArea::vertical()
                    .id_salt("help_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let col_w = (ui.available_width() - 110.0).max(80.0);
                        ui.label(RichText::new("Search actions").strong());
                        Grid::new("help_actions")
                            .num_columns(2)
                            .max_col_width(col_w)
                            .show(ui, |ui| {
                                for (label, description) in help::SEARCH_ACTIONS {
                                    ui.label(RichText::new(label).strong());
                                    ui.label(description);
                                    ui.end_row();
                                }
                            });

                        ui.separator();
                        ui.label(RichText::new("Workspace").strong());
                        Grid::new("help_workspace")
                            .num_columns(2)
                            .max_col_width(col_w)
                            .show(ui, |ui| {
                                for (label, description) in help::WORKSPACE_ACTIONS {
                                    ui.label(RichText::new(label).strong());
                                    ui.label(description);
                                    ui.end_row();
                                }
                            });

                        ui.separator();
                        ui.label(RichText::new("Status bar").strong());
                        Grid::new("help_status")
                            .num_columns(2)
                            .max_col_width(col_w)
                            .show(ui, |ui| {
                                for (label, description) in help::STATUS_ITEMS {
                                    ui.label(RichText::new(label).strong());
                                    ui.label(description);
                                    ui.end_row();
                                }
                            });

                        ui.separator();
                        ui.label(RichText::new("Known cells").strong());
                        Grid::new("help_known_cells")
                            .num_columns(2)
                            .max_col_width(col_w)
                            .show(ui, |ui| {
                                for (label, description) in help::KNOWN_CELLS_ACTIONS {
                                    ui.label(RichText::new(label).strong());
                                    ui.label(description);
                                    ui.end_row();
                                }
                            });

                        ui.separator();
                        ui.label(RichText::new("Config field reference").strong());
                        for field in ConfigHelpField::iter() {
                            CollapsingHeader::new(field.label()).show(ui, |ui| {
                                ui.label(normalize_help_text(field.long_help()));
                            });
                        }

                        ui.separator();
                        ui.label(RichText::new("Option reference").strong());

                        CollapsingHeader::new("Symmetry")
                            .id_salt("help_option_symmetry")
                            .show(ui, |ui| {
                                Grid::new("help_option_symmetry_grid")
                                    .num_columns(2)
                                    .max_col_width(col_w)
                                    .show(ui, |ui| {
                                        for symmetry in Symmetry::iter() {
                                            ui.label(
                                                RichText::new(symmetry.to_string())
                                                    .strong()
                                                    .monospace(),
                                            );
                                            ui.label(normalize_help_text(symmetry.long_help()));
                                            ui.end_row();
                                        }
                                    });
                            });

                        CollapsingHeader::new("Transformation")
                            .id_salt("help_option_transformation")
                            .show(ui, |ui| {
                                Grid::new("help_option_transformation_grid")
                                    .num_columns(2)
                                    .max_col_width(col_w)
                                    .show(ui, |ui| {
                                        for transformation in Transformation::iter() {
                                            ui.label(
                                                RichText::new(transformation.to_string())
                                                    .strong()
                                                    .monospace(),
                                            );
                                            ui.label(normalize_help_text(
                                                transformation.long_help(),
                                            ));
                                            ui.end_row();
                                        }
                                    });
                            });

                        CollapsingHeader::new("Search order")
                            .id_salt("help_option_search_order")
                            .show(ui, |ui| {
                                Grid::new("help_option_search_order_grid")
                                    .num_columns(2)
                                    .max_col_width(col_w)
                                    .show(ui, |ui| {
                                        ui.label(RichText::new("auto").strong().monospace());
                                        ui.label("Choose the order automatically from the world geometry.");
                                        ui.end_row();
                                        for search_order in SearchOrder::iter() {
                                            ui.label(
                                                RichText::new(search_order.to_string())
                                                    .strong()
                                                    .monospace(),
                                            );
                                            ui.label(search_order.short_help());
                                            ui.end_row();
                                        }
                                    });
                            });

                        CollapsingHeader::new("New state")
                            .id_salt("help_option_new_state")
                            .show(ui, |ui| {
                                Grid::new("help_option_new_state_grid")
                                    .num_columns(2)
                                    .max_col_width(col_w)
                                    .show(ui, |ui| {
                                        for new_state in NewState::iter() {
                                            ui.label(
                                                RichText::new(new_state.to_string())
                                                    .strong()
                                                    .monospace(),
                                            );
                                            ui.label(normalize_help_text(new_state.long_help()));
                                            ui.end_row();
                                        }
                                    });
                            });

                        ui.separator();
                        ui.label(RichText::new("Runtime options").strong());
                        Grid::new("help_runtime_options")
                            .num_columns(2)
                            .max_col_width(col_w)
                            .show(ui, |ui| {
                                for field in [
                                    SearchControlHelpField::IncreaseWorldSize,
                                    SearchControlHelpField::NoStop,
                                    SearchControlHelpField::ExportResults,
                                    SearchControlHelpField::Step,
                                ] {
                                    if cfg!(target_arch = "wasm32")
                                        && field == SearchControlHelpField::ExportResults
                                    {
                                        continue;
                                    }
                                    ui.label(RichText::new(field.label()).strong());
                                    ui.label(field.short_help());
                                    ui.end_row();
                                }
                            });
                    });
            });

        self.chrome.show_help = open;
    }

    /// The on-demand known-cells editor.
    pub fn known_cells_window(&mut self, ctx: &Context) {
        let Some(editor) = &mut self.known_cells_editor else {
            return;
        };

        let palette = Palette::new();
        let width = self.config.config.width;
        let height = self.config.config.height;
        let period = self.config.config.period.max(1);
        let viewport_size = ctx.content_rect().size();
        let window_max_size = vec2(
            (viewport_size.x * 0.95).min(viewport_size.x),
            (viewport_size.y * 0.92).min(viewport_size.y),
        );

        editor.generation = editor.generation.min(period - 1);

        let mut open = true;
        let mut should_apply = false;
        let mut should_cancel = false;
        let mut should_load_rle = false;
        let mut should_import_rle: Option<RleMergeMode> = None;

        Window::new("Known Cells")
            .open(&mut open)
            .resizable(true)
            .default_size(vec2(860.0, 620.0))
            .min_size(vec2(260.0, 180.0))
            .max_size(window_max_size)
            .constrain(true)
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("Gen").strong().color(palette.accent));
                    ui.add(Slider::new(&mut editor.generation, 0..=period - 1).step_by(1.0));
                    ui.separator();
                    ui.label(format!("{} x {}", width, height));
                    ui.separator();
                    ui.label(format!("total {}", editor.known_cells.len()));
                    ui.separator();
                    ui.label(format!(
                        "current {}",
                        editor
                            .known_cells
                            .iter()
                            .filter(|cell| cell.t == editor.generation)
                            .count()
                    ));
                    if editor.last_trimmed > 0 {
                        ui.separator();
                        ui.label(
                            RichText::new(format!("trimmed {}", editor.last_trimmed))
                                .color(palette.subtle_text),
                        );
                    }
                });

                ui.horizontal_wrapped(|ui| {
                    ui.label(muted("Click: ? -> o -> . -> ?  |  Drag to paint"));
                    if ui
                        .button("Clear Gen")
                        .on_hover_text(help::KNOWN_CELLS_CLEAR_GEN_TOOLTIP)
                        .clicked()
                    {
                        editor
                            .known_cells
                            .retain(|cell| cell.t != editor.generation);
                    }
                    if ui
                        .button("Clear All")
                        .on_hover_text(help::KNOWN_CELLS_CLEAR_ALL_TOOLTIP)
                        .clicked()
                    {
                        editor.known_cells.clear();
                    }
                });

                CollapsingHeader::new("Import / export RLE")
                    .id_salt("known_cells_rle_import")
                    .show(ui, |ui| {
                        ui.add(
                            TextEdit::multiline(&mut editor.rle_buffer)
                                .id_salt("known_cells_rle_text")
                                .desired_rows(4)
                                .desired_width(f32::INFINITY)
                                .font(egui::TextStyle::Monospace),
                        )
                        .on_hover_text(help::KNOWN_CELLS_RLE_TOOLTIP);

                        ui.horizontal_wrapped(|ui| {
                            ui.label("start gen");
                            ui.add(Slider::new(&mut editor.rle_start_t, 0..=period - 1));
                            ui.label("x");
                            ui.add(DragValue::new(&mut editor.rle_offset_x));
                            ui.label("y");
                            ui.add(DragValue::new(&mut editor.rle_offset_y));
                        });

                        ui.horizontal_wrapped(|ui| {
                            if ui
                                .button("Merge")
                                .on_hover_text(help::KNOWN_CELLS_RLE_MERGE_TOOLTIP)
                                .clicked()
                            {
                                should_import_rle = Some(RleMergeMode::Merge);
                            }
                            if ui
                                .button("Replace gens")
                                .on_hover_text(help::KNOWN_CELLS_RLE_REPLACE_TOOLTIP)
                                .clicked()
                            {
                                should_import_rle = Some(RleMergeMode::Replace);
                            }
                            if ui
                                .button("Load current gen into text")
                                .on_hover_text(help::KNOWN_CELLS_RLE_LOAD_TOOLTIP)
                                .clicked()
                            {
                                should_load_rle = true;
                            }
                        });

                        if let Some(error) = &editor.rle_error {
                            ui.label(RichText::new(error.as_str()).color(palette.danger));
                        } else if let Some(summary) = &editor.rle_summary {
                            ui.label(RichText::new(summary.as_str()).color(palette.subtle_text));
                        }
                    });

                ui.separator();

                // Give the middle grid and summary an exact height budget that
                // leaves room for the footer below. Neither nested outer
                // ScrollAreas nor `ui.columns` (which shares child auto ids)
                // are used here so window sizing and scroll state stay stable.
                let item_gap = ui.spacing().item_spacing.y;
                let footer_budget = ui.spacing().interact_size.y + item_gap * 3.0 + 8.0;
                let middle_h = (ui.available_height() - footer_budget).max(32.0);

                let spacing_x = ui.spacing().item_spacing.x;
                let avail_w = (ui.available_width() - spacing_x).max(60.0);
                let summary_w = (avail_w * 0.32).clamp(96.0, 240.0).min(avail_w * 0.45);
                let grid_w = (avail_w - summary_w).max(24.0);

                ui.horizontal(|ui| {
                    ui.allocate_ui_with_layout(
                        vec2(grid_w, middle_h),
                        Layout::top_down(Align::Min),
                        |ui| {
                            ScrollArea::both()
                                .id_salt("known_cells_grid_scroll")
                                .max_width(grid_w)
                                .max_height(middle_h)
                                .min_scrolled_width(16.0)
                                .min_scrolled_height(16.0)
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    let cell_size = 22.0;
                                    let desired_size =
                                        vec2(width as f32 * cell_size, height as f32 * cell_size);
                                    let (response, painter) =
                                        ui.allocate_painter(desired_size, Sense::click_and_drag());
                                    let rect = response.rect;

                                    let hovered_cell = response.hover_pos().and_then(|position| {
                                        if !rect.contains(position) {
                                            return None;
                                        }
                                        let local = position - rect.min;
                                        let x = (local.x / cell_size).floor() as u32;
                                        let y = (local.y / cell_size).floor() as u32;
                                        (x < width && y < height).then_some((
                                            x,
                                            y,
                                            editor.generation,
                                        ))
                                    });

                                    if let Some((x, y, t)) = hovered_cell {
                                        if response.drag_started() || response.clicked() {
                                            let next =
                                                cycle_known_cell(&mut editor.known_cells, x, y, t);
                                            editor.drag_target = Some(next);
                                            editor.last_drag_cell = Some((x, y, t));
                                        } else if response.dragged()
                                            && editor.last_drag_cell != Some((x, y, t))
                                            && let Some(target) = editor.drag_target
                                        {
                                            set_known_cell(
                                                &mut editor.known_cells,
                                                x,
                                                y,
                                                t,
                                                target,
                                            );
                                            editor.last_drag_cell = Some((x, y, t));
                                        }
                                    }

                                    if !ui.input(|input| input.pointer.primary_down()) {
                                        editor.drag_target = None;
                                        editor.last_drag_cell = None;
                                    }

                                    for y in 0..height {
                                        for x in 0..width {
                                            let cell_rect = egui::Rect::from_min_size(
                                                rect.min
                                                    + vec2(
                                                        x as f32 * cell_size,
                                                        y as f32 * cell_size,
                                                    ),
                                                vec2(cell_size, cell_size),
                                            );
                                            let state = known_cell_state(
                                                &editor.known_cells,
                                                x,
                                                y,
                                                editor.generation,
                                            );
                                            let text = match state {
                                                Some(CellState::Alive) => "o".to_string(),
                                                Some(CellState::Dead) => ".".to_string(),
                                                Some(CellState::Dying(i)) => {
                                                    char::from_u32(b'A' as u32 + i as u32 - 1)
                                                        .unwrap()
                                                        .to_string()
                                                }
                                                None => "?".to_string(),
                                            };
                                            let (fill, text_color) = match state {
                                                Some(CellState::Alive) => {
                                                    (palette.accent_soft, palette.success)
                                                }
                                                Some(CellState::Dead | CellState::Dying(_)) => {
                                                    (palette.surface_alt, palette.dead)
                                                }
                                                None => (palette.surface, palette.subtle_text),
                                            };

                                            painter.rect_filled(cell_rect, 2.0, fill);
                                            painter.rect_stroke(
                                                cell_rect,
                                                2.0,
                                                Stroke::new(1.0, palette.surface_alt),
                                                StrokeKind::Inside,
                                            );
                                            painter.text(
                                                cell_rect.center(),
                                                egui::Align2::CENTER_CENTER,
                                                text,
                                                egui::FontId::monospace(13.0),
                                                text_color,
                                            );
                                        }
                                    }
                                });
                        },
                    );

                    ui.allocate_ui_with_layout(
                        vec2(summary_w, middle_h),
                        Layout::top_down(Align::Min),
                        |ui| {
                            ui.label(section_title("Summary"));
                            ScrollArea::vertical()
                                .id_salt("known_cells_summary_scroll")
                                .max_width(summary_w)
                                .max_height(ui.available_height())
                                .min_scrolled_width(16.0)
                                .min_scrolled_height(16.0)
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    let current_generation = editor.generation;
                                    let mut generation_cells: Vec<_> = editor
                                        .known_cells
                                        .iter()
                                        .copied()
                                        .filter(|cell| cell.t == current_generation)
                                        .collect();
                                    generation_cells
                                        .sort_by_key(|cell| (cell.y, cell.x, cell.state));

                                    if generation_cells.is_empty() {
                                        ui.label(muted("None"));
                                    } else {
                                        for cell in generation_cells {
                                            let label = match cell.state {
                                                CellState::Alive => "alive".to_string(),
                                                CellState::Dead => "dead".to_string(),
                                                CellState::Dying(i) => format!("dying {i}"),
                                            };
                                            ui.horizontal(|ui| {
                                                ui.label(format!("({}, {})", cell.x, cell.y));
                                                ui.label(RichText::new(label).color(
                                                    match cell.state {
                                                        CellState::Alive => palette.success,
                                                        CellState::Dead => palette.dead,
                                                        CellState::Dying(_) => palette.subtle_text,
                                                    },
                                                ));
                                                if ui.add(Button::new("x")).clicked() {
                                                    set_known_cell(
                                                        &mut editor.known_cells,
                                                        cell.x,
                                                        cell.y,
                                                        cell.t,
                                                        None,
                                                    );
                                                }
                                            });
                                        }
                                    }
                                });
                        },
                    );
                });

                ui.separator();
                ui.horizontal(|ui| {
                    if ui
                        .button("Apply")
                        .on_hover_text(help::KNOWN_CELLS_APPLY_TOOLTIP)
                        .clicked()
                    {
                        should_apply = true;
                    }
                    if ui
                        .button("Cancel")
                        .on_hover_text(help::KNOWN_CELLS_CANCEL_TOOLTIP)
                        .clicked()
                    {
                        should_cancel = true;
                    }
                });
            });

        if should_load_rle {
            self.load_editor_rle_from_current_generation();
            ctx.request_repaint();
        }
        if let Some(mode) = should_import_rle {
            self.import_editor_rle(mode);
            ctx.request_repaint();
        }

        if should_apply {
            self.apply_known_cells_editor();
            return;
        }

        if should_cancel || !open {
            self.known_cells_editor = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::epaint::ClippedShape;
    use egui::{
        Event, Modifiers, MouseWheelSource, MouseWheelUnit, PointerButton, Pos2, RawInput, Rect,
        TouchPhase, Vec2, pos2, vec2,
    };

    struct TestFrame {
        window_rect: Option<Rect>,
        shapes: Vec<ClippedShape>,
    }

    fn top_window_rect(ctx: &Context) -> Option<Rect> {
        ctx.top_layer_id().and_then(|l| {
            let base = egui::Id::unique(l).with("edge_drag");
            let top = ctx.read_response(base.with("top"))?.rect.center().y;
            let bottom = ctx.read_response(base.with("bottom"))?.rect.center().y;
            let left = ctx.read_response(base.with("left"))?.rect.center().x;
            let right = ctx.read_response(base.with("right"))?.rect.center().x;
            Some(Rect::from_min_max(pos2(left, top), pos2(right, bottom)))
        })
    }

    fn kc_frame(
        ctx: &Context,
        app: &mut App,
        screen: Vec2,
        time: f64,
        events: Vec<Event>,
    ) -> TestFrame {
        let input = RawInput {
            time: Some(time),
            predicted_dt: 0.05,
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, screen)),
            events,
            ..Default::default()
        };
        ctx.begin_pass(input);
        app.known_cells_window(ctx);
        let window_rect = top_window_rect(ctx);
        let mut out = ctx.end_pass();
        let shapes = std::mem::take(&mut out.shapes);
        out.drop_without_applying_deltas();
        TestFrame {
            window_rect,
            shapes,
        }
    }

    fn click_pos(ctx: &Context, app: &mut App, screen: Vec2, pos: Pos2, time: &mut f64) {
        let btn = |pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        for events in [
            vec![Event::PointerMoved(pos)],
            vec![btn(true)],
            vec![btn(false)],
        ] {
            *time += 0.05;
            kc_frame(ctx, app, screen, *time, events);
        }
    }

    fn shape_text(shapes: &[ClippedShape], needle: &str) -> Vec<(Pos2, String)> {
        shapes
            .iter()
            .filter_map(|cs| match &cs.shape {
                egui::Shape::Text(t) => {
                    let s = t.galley.text();
                    if s.contains(needle) {
                        Some((t.pos, s.to_owned()))
                    } else {
                        None
                    }
                }
                _ => None,
            })
            .collect()
    }

    #[test]
    fn known_cells_window_height_stays_stable_after_resize_and_rle_toggle() {
        for (screen, delta) in [
            (vec2(1000.0, 800.0), vec2(0.0, -120.0)),
            (vec2(700.0, 500.0), vec2(-80.0, -180.0)),
            (vec2(480.0, 360.0), vec2(-80.0, -180.0)),
            (vec2(390.0, 700.0), vec2(0.0, -120.0)),
        ] {
            let ctx = Context::default();
            let mut app = App::default();
            app.config.config.width = 20;
            app.config.config.height = 50;
            app.open_known_cells_editor();

            let mut time = 0.0;
            for _ in 0..8 {
                time += 0.05;
                kc_frame(&ctx, &mut app, screen, time, vec![]);
            }
            let r0 = kc_frame(&ctx, &mut app, screen, time, vec![])
                .window_rect
                .expect("known cells window should be visible");

            let from = r0.right_bottom() - vec2(1.0, 1.0);
            let to = from + delta;
            for step in 0..=6 {
                time += 0.05;
                let ev = if step == 0 {
                    vec![
                        Event::PointerMoved(from),
                        Event::PointerButton {
                            pos: from,
                            button: PointerButton::Primary,
                            pressed: true,
                            modifiers: Modifiers::NONE,
                        },
                    ]
                } else if step == 6 {
                    vec![
                        Event::PointerMoved(to),
                        Event::PointerButton {
                            pos: to,
                            button: PointerButton::Primary,
                            pressed: false,
                            modifiers: Modifiers::NONE,
                        },
                    ]
                } else {
                    vec![Event::PointerMoved(from.lerp(to, step as f32 / 6.0))]
                };
                kc_frame(&ctx, &mut app, screen, time, ev);
            }

            let heights: Vec<f32> = (0..20)
                .map(|_| {
                    time += 0.05;
                    kc_frame(&ctx, &mut app, screen, time, vec![])
                        .window_rect
                        .map(|r| r.height())
                        .unwrap_or(-1.0)
                })
                .collect();
            let first = heights[0];
            assert!(
                heights.iter().all(|h| (*h - first).abs() < 0.5),
                "window height kept changing after drag on {screen}: {heights:?}"
            );
            assert!(
                first > 50.0,
                "window collapsed to height {first} on {screen}"
            );

            // Expand the RLE panel by clicking its header and verify height settles.
            let f = kc_frame(&ctx, &mut app, screen, time, vec![]);
            if let Some((pos, _)) = shape_text(&f.shapes, "Import / export RLE")
                .into_iter()
                .next()
            {
                click_pos(&ctx, &mut app, screen, pos + vec2(5.0, 5.0), &mut time);
            }
            let after_open: Vec<f32> = (0..20)
                .map(|_| {
                    time += 0.05;
                    kc_frame(&ctx, &mut app, screen, time, vec![])
                        .window_rect
                        .map(|r| r.height())
                        .unwrap_or(-1.0)
                })
                .collect();
            // CollapsingHeader animates its body height briefly; once settled the
            // window height must be rock stable rather than creeping every frame.
            assert!(
                after_open[10..]
                    .windows(2)
                    .all(|w| (w[0] - w[1]).abs() < 0.01),
                "window height did not settle after expanding RLE panel on {screen}: {after_open:?}"
            );
            assert!(after_open.last().copied().unwrap_or(0.0) <= screen.y + 2.0);
        }
    }

    /// Collect the dominant group of 22x22 cell squares and their common clip rect.
    fn grid_geometry(shapes: &[ClippedShape]) -> (Rect, f32, f32) {
        let mut best_clip = Rect::ZERO;
        let mut best_count = 0usize;
        let mut clips: Vec<(Rect, usize)> = Vec::new();
        for cs in shapes {
            if let egui::Shape::Rect(r) = &cs.shape
                && (r.rect.width() - 22.0).abs() < 0.05
                && (r.rect.height() - 22.0).abs() < 0.05
            {
                if let Some(entry) = clips.iter_mut().find(|(c, _)| *c == cs.clip_rect) {
                    entry.1 += 1;
                } else {
                    clips.push((cs.clip_rect, 1));
                }
            }
        }
        for (clip, count) in clips {
            if count > best_count {
                best_count = count;
                best_clip = clip;
            }
        }
        assert!(
            best_count >= 10,
            "expected grid cell squares, found {best_count}"
        );

        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        for cs in shapes {
            if let egui::Shape::Rect(r) = &cs.shape
                && cs.clip_rect == best_clip
                && (r.rect.width() - 22.0).abs() < 0.05
                && (r.rect.height() - 22.0).abs() < 0.05
            {
                min_x = min_x.min(r.rect.min.x);
                min_y = min_y.min(r.rect.min.y);
            }
        }
        (best_clip, min_x, min_y)
    }

    #[test]
    fn known_cells_grid_scrolls_and_shows_scrollbars_independently_of_summary() {
        // Case 1: tall & wide grid with a tiny Summary list (short Summary previously
        // suppressed the grid's scrollbar and reset its offset via shared ids).
        let screen = vec2(1000.0, 800.0);
        let ctx = Context::default();
        let mut app = App::default();
        app.config.config.width = 60;
        app.config.config.height = 40;
        app.config.config.known_cells = vec![KnownCell::new(0, 0, 0, CellState::Alive)];
        app.open_known_cells_editor();

        let mut time = 0.0;
        for _ in 0..15 {
            time += 0.05;
            kc_frame(&ctx, &mut app, screen, time, vec![]);
        }

        let f0 = kc_frame(&ctx, &mut app, screen, time, vec![]);
        let win = f0.window_rect.unwrap();
        let (clip, x0, y0) = grid_geometry(&f0.shapes);
        assert!(
            win.contains_rect(clip),
            "grid viewport {clip} escapes window {win}"
        );

        // Vertical scrollbar track must be painted at the grid viewport's right edge.
        let has_vbar = f0.shapes.iter().any(|cs| {
            if let egui::Shape::Rect(r) = &cs.shape {
                r.rect.width() > 0.5
                    && r.rect.width() < 16.0
                    && r.rect.height() > 50.0
                    && (r.rect.center().x - clip.right()).abs() < 18.0
            } else {
                false
            }
        });
        assert!(
            has_vbar,
            "grid vertical scrollbar not found when summary is short"
        );

        // Scroll horizontally and vertically with mouse wheel over the grid.
        let center = clip.center();
        time += 0.05;
        kc_frame(
            &ctx,
            &mut app,
            screen,
            time,
            vec![
                Event::PointerMoved(center),
                Event::MouseWheel {
                    unit: MouseWheelUnit::Point,
                    delta: vec2(-240.0, -240.0),
                    phase: TouchPhase::Move,
                    source: MouseWheelSource::Unknown,
                    modifiers: Modifiers::NONE,
                },
            ],
        );

        let mut positions = Vec::new();
        for _ in 0..20 {
            time += 0.05;
            let f = kc_frame(&ctx, &mut app, screen, time, vec![]);
            let (_, mx, my) = grid_geometry(&f.shapes);
            positions.push((mx, my));
        }
        assert!(
            (positions[0].0 - x0).abs() > 20.0 && (positions[0].1 - y0).abs() > 20.0,
            "grid did not scroll: before ({x0},{y0}) after {positions:?}"
        );
        let settled = &positions[12..];
        let last = *settled.last().unwrap();
        assert!(
            settled
                .iter()
                .all(|p| (p.0 - last.0).abs() < 0.05 && (p.1 - last.1).abs() < 0.05),
            "grid scroll offset did not stay put after wheel (reset by summary?): {positions:?}"
        );

        // Case 2: small grid that fits inside viewport, with a long Summary list:
        // Summary must scroll independently and show its own scrollbar.
        app.known_cells_editor = None;
        app.config.config.width = 10;
        app.config.config.height = 10;
        app.config.config.known_cells = (0..80)
            .map(|i| KnownCell::new(i % 10, i / 10, 0, CellState::Alive))
            .collect();
        app.open_known_cells_editor();
        for _ in 0..15 {
            time += 0.05;
            kc_frame(&ctx, &mut app, screen, time, vec![]);
        }
        let f_small = kc_frame(&ctx, &mut app, screen, time, vec![]);
        let (gclip, _, _) = grid_geometry(&f_small.shapes);
        // Summary viewport is to the right of the grid viewport.
        let summary_scroll_shapes: Vec<egui::Rect> = f_small
            .shapes
            .iter()
            .filter_map(|cs| match &cs.shape {
                egui::Shape::Rect(r)
                    if r.rect.width() > 0.5
                        && r.rect.width() < 16.0
                        && r.rect.height() > 50.0
                        && r.rect.min.x > gclip.max.x + 10.0 =>
                {
                    Some(r.rect)
                }
                _ => None,
            })
            .collect();
        assert!(
            !summary_scroll_shapes.is_empty(),
            "summary vertical scrollbar missing when summary is long and grid is short"
        );
    }

    #[test]
    fn help_window_fits_narrow_screens_and_resizes_freely() {
        for screen in [vec2(390.0, 700.0), vec2(480.0, 360.0), vec2(1000.0, 800.0)] {
            let ctx = Context::default();
            let mut app = App::default();
            app.chrome.show_help = true;
            let mut time = 0.0;
            let mut last = None;
            for _ in 0..12 {
                time += 0.05;
                let input = RawInput {
                    time: Some(time),
                    predicted_dt: 0.05,
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, screen)),
                    ..Default::default()
                };
                ctx.begin_pass(input);
                app.help_window(&ctx);
                last = top_window_rect(&ctx);
                ctx.end_pass().drop_without_applying_deltas();
            }
            let r0 = last.expect("help window should be visible");
            assert!(
                r0.width() <= screen.x + 1.0,
                "help too wide on {screen}: {r0:?}"
            );
            assert!(
                r0.height() <= screen.y + 1.0,
                "help too tall on {screen}: {r0:?}"
            );
            assert!(
                r0.min.x >= -1.0 && r0.min.y >= -1.0,
                "help off screen on {screen}: {r0:?}"
            );

            if screen.x > 600.0 {
                let from = r0.right_bottom() - vec2(1.0, 1.0);
                let to = from - vec2(150.0, 150.0);
                let btn = |pos, pressed| Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                };
                let seq = [
                    vec![Event::PointerMoved(from)],
                    vec![btn(from, true)],
                    vec![Event::PointerMoved(to)],
                    vec![btn(to, false)],
                ];
                for ev in seq {
                    time += 0.05;
                    let input = RawInput {
                        time: Some(time),
                        predicted_dt: 0.05,
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, screen)),
                        events: ev,
                        ..Default::default()
                    };
                    ctx.begin_pass(input);
                    app.help_window(&ctx);
                    ctx.end_pass().drop_without_applying_deltas();
                }
                // Let a newly needed scrollbar settle before measuring stability.
                time += 0.05;
                let input = RawInput {
                    time: Some(time),
                    predicted_dt: 0.05,
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, screen)),
                    ..Default::default()
                };
                ctx.begin_pass(input);
                app.help_window(&ctx);
                ctx.end_pass().drop_without_applying_deltas();

                let mut sizes = Vec::new();
                for _ in 0..12 {
                    time += 0.05;
                    let input = RawInput {
                        time: Some(time),
                        predicted_dt: 0.05,
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, screen)),
                        ..Default::default()
                    };
                    ctx.begin_pass(input);
                    app.help_window(&ctx);
                    let r = top_window_rect(&ctx).unwrap();
                    sizes.push((r.width(), r.height()));
                    ctx.end_pass().drop_without_applying_deltas();
                }
                assert!(
                    sizes
                        .iter()
                        .all(|s| (s.0 - sizes[0].0).abs() < 0.5 && (s.1 - sizes[0].1).abs() < 0.5),
                    "help size not stable after resize: {sizes:?}"
                );
                assert!(
                    sizes[0].0 < r0.width() - 50.0,
                    "help window could not be narrowed: before {} after {}",
                    r0.width(),
                    sizes[0].0
                );
            }
        }
    }

    fn app_frame(ctx: &Context, app: &mut App, screen: Vec2, time: f64) -> Vec<ClippedShape> {
        let input = RawInput {
            time: Some(time),
            predicted_dt: 0.05,
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, screen)),
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| app.app_ui(ui));
        output.textures_delta.clear();
        output.shapes
    }

    fn app_with_result() -> App {
        let mut app = App::default();
        app.handle(crate::search::Message::Snapshot(
            crate::snapshot::SearchSnapshot {
                status: Status::Running,
                running: false,
                elapsed: std::time::Duration::ZERO,
                generations: vec![crate::snapshot::GenerationSnapshot {
                    generation: 0,
                    population: 3,
                    rle: "x = 3, y = 3, rule = B3/S23\nbo$2bo$3o!".to_string(),
                }],
                cells_checked: 0,
                error: None,
            },
        ));
        app
    }

    #[test]
    fn narrow_setup_uses_the_workspace_and_hides_disabled_commands() {
        let ctx = Context::default();
        let mut app = App::default();
        let shapes = app_frame(&ctx, &mut app, vec2(390.0, 640.0), 1.0);

        assert!(!shape_text(&shapes, "Configuration").is_empty());
        assert!(shape_text(&shapes, "Results").is_empty());
        assert!(!shape_text(&shapes, "New").is_empty());
        #[cfg(feature = "save")]
        assert!(!shape_text(&shapes, "Load").is_empty());
        assert!(!shape_text(&shapes, "Help").is_empty());
        assert!(shape_text(&shapes, "Copy RLE").is_empty());
        assert!(shape_text(&shapes, "Details").is_empty());
    }

    #[test]
    fn narrow_panes_replace_the_workspace_and_wide_layout_keeps_sidebars() {
        let ctx = Context::default();
        let mut app = app_with_result();

        app_frame(&ctx, &mut app, vec2(390.0, 640.0), 0.9);
        let workspace = app_frame(&ctx, &mut app, vec2(390.0, 640.0), 1.0);
        assert!(!shape_text(&workspace, "Results").is_empty());
        assert!(shape_text(&workspace, "Configuration").is_empty());
        assert!(shape_text(&workspace, "factoriosrc").is_empty());
        let mut buttons = vec![
            "Resume",
            "Stop",
            "Copy RLE",
            "Copy apgcode",
            "Config",
            "Details",
            "Help",
        ];
        #[cfg(feature = "save")]
        buttons.push("Save");
        for button in buttons {
            assert!(
                !shape_text(&workspace, button).is_empty(),
                "missing compact command: {button}"
            );
        }
        app.chrome.show_history = true;
        let history = app_frame(&ctx, &mut app, vec2(390.0, 640.0), 1.05);
        assert!(!shape_text(&history, "History").is_empty());
        assert!(!shape_text(&history, "Results").is_empty());
        app.chrome.show_history = false;

        app.chrome.show_config = true;
        let config = app_frame(&ctx, &mut app, vec2(390.0, 640.0), 1.1);
        assert!(!shape_text(&config, "Configuration").is_empty());
        assert!(shape_text(&config, "Results").is_empty());

        app.chrome.show_config = false;
        app.chrome.show_details = true;
        let details = app_frame(&ctx, &mut app, vec2(390.0, 640.0), 1.2);
        assert!(!shape_text(&details, "Details").is_empty());
        assert!(shape_text(&details, "Results").is_empty());

        app.chrome.show_details = false;
        app_frame(&ctx, &mut app, vec2(360.0, 600.0), 1.25);
        let phone = app_frame(&ctx, &mut app, vec2(360.0, 600.0), 1.3);
        assert!(!shape_text(&phone, "Results").is_empty());
        assert!(!shape_text(&phone, "Help").is_empty());
        assert!(!shape_text(&phone, "History").is_empty());
        let overflowing: Vec<_> = phone
            .iter()
            .filter_map(|cs| match &cs.shape {
                egui::Shape::Rect(rect)
                    if rect.rect.width() > 200.0
                        && (rect.rect.left() < -0.5 || rect.rect.right() > 360.5) =>
                {
                    Some(rect.rect)
                }
                _ => None,
            })
            .collect();
        assert!(
            overflowing.is_empty(),
            "narrow workspace overflowed horizontally: {overflowing:?}"
        );

        let mut wide = App::default();
        let wide_shapes = app_frame(&ctx, &mut wide, vec2(900.0, 640.0), 1.3);
        assert!(!shape_text(&wide_shapes, "Configuration").is_empty());
        assert!(!shape_text(&wide_shapes, "Results").is_empty());
    }

    #[test]
    fn help_button_opens_help_without_hover() {
        let ctx = Context::default();
        let frame = |time: f64, events: Vec<Event>| {
            let input = RawInput {
                time: Some(time),
                predicted_dt: 0.05,
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(500.0, 300.0))),
                events,
                ..Default::default()
            };
            let mut button_rect = Rect::NOTHING;
            let mut output = ctx.run_ui(input, |ui| {
                button_rect = help_button(ui, "Width help body.").rect;
            });
            output.textures_delta.clear();
            (output.shapes, button_rect)
        };

        let (initial, rect) = frame(1.0, vec![]);
        assert!(!shape_text(&initial, "?").is_empty());

        let pos = rect.center();
        frame(1.05, vec![Event::PointerMoved(pos)]);
        frame(
            1.1,
            vec![Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            }],
        );
        frame(
            1.15,
            vec![Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            }],
        );
        let (opened, _) = frame(1.2, vec![]);
        assert!(!shape_text(&opened, "Width help body.").is_empty());
    }

    #[test]
    fn result_workspace_switches_between_grid_and_rle_views() {
        let ctx = Context::default();
        crate::theme::apply_theme(&ctx);
        let mut app = App::default();
        app.handle(crate::search::Message::Snapshot(
            crate::snapshot::SearchSnapshot {
                status: Status::Solved,
                running: false,
                elapsed: std::time::Duration::ZERO,
                generations: vec![crate::snapshot::GenerationSnapshot {
                    generation: 0,
                    population: 3,
                    rle: "x = 3, y = 3, rule = B3/S23\nbo$2bo$3o!".to_string(),
                }],
                cells_checked: 0,
                error: None,
            },
        ));

        let frame = |time: f64, app: &mut App| {
            let input = RawInput {
                time: Some(time),
                predicted_dt: 0.05,
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0))),
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| app.main_panel(ui));
            output.textures_delta.clear();
            output.shapes
        };

        let grid = frame(1.0, &mut app);
        assert!(!shape_text(&grid, "Grid").is_empty());
        assert!(!shape_text(&grid, "RLE").is_empty());
        assert!(!shape_text(&grid, "100%").is_empty());
        assert!(!shape_text(&grid, "Fit").is_empty());

        app.result_view.set_mode(ResultViewMode::Rle);
        let rle = frame(1.1, &mut app);
        assert!(!shape_text(&rle, "x = 3, y = 3").is_empty());
    }

    #[test]
    fn details_panel_long_rule_wraps_inside_panel() {
        let map_rule = "MAPARYXfhZofugWaH7oaIDogBZofuhogOiAaIDogIAAgAAWaH7oaIDogGiA6ICAAIAAaIDogIAAgACAAIAAAAAAAA";
        let screen = vec2(1000.0, 800.0);
        let ctx = Context::default();
        let mut app = App::default();
        app.config.config.rule_str = map_rule.to_string();

        for i in 0..4 {
            let input = RawInput {
                time: Some(i as f64 * 0.05),
                predicted_dt: 0.05,
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, screen)),
                ..Default::default()
            };
            let mut pcr = 0.0;
            let out = ctx.run_pass(input, |ctx| {
                ctx.root_ui(|ui| {
                    egui::Panel::right("inspector_panel").show(ui, |ui| {
                        pcr = ui.clip_rect().max.x;
                        app.inspector_panel(ui);
                    });
                });
            });
            let shapes = out.shapes.clone();
            out.drop_without_applying_deltas();
            let panel_clip_right = pcr;
            let mut found_rule = false;
            for cs in &shapes {
                if let egui::Shape::Text(t) = &cs.shape
                    && t.galley.text().contains("MAPAR")
                {
                    found_rule = true;
                    assert!(
                        cs.clip_rect.max.x <= panel_clip_right + 1.0,
                        "rule text clip escapes panel: clip={} panel_right={panel_clip_right}",
                        cs.clip_rect.max.x
                    );
                    assert!(
                        t.pos.x + t.galley.size().x <= panel_clip_right + 1.0,
                        "unwrapped rule text width {} exceeds panel right {panel_clip_right}",
                        t.pos.x + t.galley.size().x
                    );
                }
            }
            assert!(found_rule, "rule text not rendered in details panel");
        }
    }
}
