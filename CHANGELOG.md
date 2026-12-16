# Changelog

All notable changes to this project are documented here. The format is concise and grouped by release; versions follow [Semantic Versioning](https://semver.org/).

## 0.2.0 - 2026-12-16

### Added

- User documentation in `docs/`: rule and symmetry reference, CLI reference, and save format notes.
- Explicit save format version (`format_version = 1`) in TUI, GUI, and web save files. Unversioned pre-release saves are loaded as version 1; unknown versions are rejected.
- Web UI version label and GitHub link.
- `factoriosrc-tui --version`.
- `CHANGELOG.md` and `ROADMAP.md`.

### Changed

- Moved internal developer/agent notes to `docs/dev/`.
- Trimmed redundant UI hints and help-window text; removed meta-help about how to read tooltips and field reference.
- Shortened the export-result tooltip; full template placeholders are documented in `docs/cli.md`.
- Clarified in CLI help that `--save` only applies in TUI mode.
- Bumped all workspace crates to 0.2.0.

### Fixed

- Added the missing `--version` flag to `factoriosrc-tui`.
- Fixed the `"Motion && Symmetry"` configuration heading displaying a doubled ampersand.
- Hid the non-functional `export results` control in the web UI.

## 0.1.0

- Initial git tag. No release artifacts were published.
