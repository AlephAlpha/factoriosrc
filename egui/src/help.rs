pub const COPY_RLE_TOOLTIP: &str = "Copy the visible RLE text.";
pub const COPY_APGCODE_TOOLTIP: &str = "Copy the visible generation as apgcode (two-state only).";
pub const CONFIG_TOGGLE_TOOLTIP: &str =
    "Show or hide the configuration sidebar while viewing results.";
pub const DETAILS_TOGGLE_TOOLTIP: &str = "Show or hide the details sidebar.";
pub const LIVE_VIEW_TOOLTIP: &str = "Switch the workspace back to the live search snapshot.";
pub const GENERATION_TOOLTIP: &str =
    "Select which generation is shown for the current result source.";
pub const RESULT_GRID_TOOLTIP: &str = "Show the result as a cell grid.";
pub const RESULT_RLE_TOOLTIP: &str = "Show the raw RLE text.";
pub const RESULT_ZOOM_TOOLTIP: &str =
    "Zoom the result grid relative to Fit. Scrollbars pan when zoomed in.";
pub const RESET_CONFIG_TOOLTIP: &str =
    "Restore the default search settings. You will be asked to confirm.";
pub const HISTORY_TOGGLE_TOOLTIP: &str = "Show or hide the stored-solution history sidebar.";
pub const LIVE_HISTORY_TOOLTIP: &str = "Return to the live search snapshot.";
pub const HISTORY_ENTRY_TOOLTIP: &str = "View this stored solution in the workspace.";
pub const KNOWN_CELLS_EDIT_TOOLTIP: &str =
    "Open the known-cells editor for per-generation cell constraints.";
pub const KNOWN_CELLS_CLEAR_GEN_TOOLTIP: &str = "Remove known cells from the current generation.";
pub const KNOWN_CELLS_CLEAR_ALL_TOOLTIP: &str = "Remove all known cells from the editor.";
pub const KNOWN_CELLS_APPLY_TOOLTIP: &str =
    "Save the working known cells back to the configuration.";
pub const KNOWN_CELLS_CANCEL_TOOLTIP: &str = "Discard known-cells edits and close the editor.";
pub const KNOWN_CELLS_RLE_TOOLTIP: &str =
    "Paste or edit RLE text: ? is unknown, ! separates generations.";
pub const KNOWN_CELLS_RLE_MERGE_TOOLTIP: &str =
    "Overlay imported cells onto the editor draft, keeping other cells.";
pub const KNOWN_CELLS_RLE_REPLACE_TOOLTIP: &str =
    "Replace the covered generations in the editor draft with the imported cells.";
pub const KNOWN_CELLS_RLE_LOAD_TOOLTIP: &str =
    "Put the current generation's known cells into the text box as RLE.";
pub const POPULATION_TOOLTIP: &str = "Population on the currently displayed generation.";
pub const CHECKED_TOOLTIP: &str = "The number of state assignments made by the search so far.";

pub const SEARCH_ACTIONS: [(&str, &str); 8] = [
    (
        "New",
        "Validate the current config and create a search session.",
    ),
    ("Load", "Resume a saved session from a file."),
    ("Start/Resume", "Run the current session."),
    ("Next", "Continue after a pause or a solution."),
    ("Pause", "Stop after the current step batch."),
    ("Save", "Write the current search state to a file."),
    ("Stop", "Discard the session and return to setup mode."),
    ("Reset", RESET_CONFIG_TOOLTIP),
];

pub const WORKSPACE_ACTIONS: [(&str, &str); 9] = [
    ("Copy RLE", COPY_RLE_TOOLTIP),
    ("Copy apgcode", COPY_APGCODE_TOOLTIP),
    (
        "Grid / RLE",
        "Switch the result between a cell grid and raw RLE text.",
    ),
    ("Zoom / Fit", RESULT_ZOOM_TOOLTIP),
    ("Config", CONFIG_TOGGLE_TOOLTIP),
    ("Details", DETAILS_TOGGLE_TOOLTIP),
    ("History", HISTORY_TOGGLE_TOOLTIP),
    ("Live", LIVE_VIEW_TOOLTIP),
    ("Generation", GENERATION_TOOLTIP),
];

pub const KNOWN_CELLS_ACTIONS: [(&str, &str); 10] = [
    ("Edit known cells", KNOWN_CELLS_EDIT_TOOLTIP),
    (
        "Cell grid",
        "Tap or click a cell to cycle unknown -> alive -> dead -> unknown; drag to paint.",
    ),
    ("Clear Gen", KNOWN_CELLS_CLEAR_GEN_TOOLTIP),
    ("Clear All", KNOWN_CELLS_CLEAR_ALL_TOOLTIP),
    ("Apply", KNOWN_CELLS_APPLY_TOOLTIP),
    ("Cancel", KNOWN_CELLS_CANCEL_TOOLTIP),
    ("RLE text", KNOWN_CELLS_RLE_TOOLTIP),
    ("Merge", KNOWN_CELLS_RLE_MERGE_TOOLTIP),
    ("Replace gens", KNOWN_CELLS_RLE_REPLACE_TOOLTIP),
    ("Load current gen into text", KNOWN_CELLS_RLE_LOAD_TOOLTIP),
];

pub const STATUS_ITEMS: [(&str, &str); 2] =
    [("Pop", POPULATION_TOOLTIP), ("Checked", CHECKED_TOOLTIP)];
