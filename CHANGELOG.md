# Changelog

All notable changes to yoink are documented here.

## [0.2.8] - 2026-09-06

### Added

- Cursor-aware text editing in the profile manager, including left/right movement, Home/End, insertion, Backspace, and Delete.
- `YOINK_CONFIG_DIR` support for selecting an alternate configuration directory.

### Improved

- Refreshed the Ratatui interface with responsive `Fill` layouts, collapsed pane borders, clearer focus styling, and dedicated rendering helpers.
- Improved empty-list states and popup sizing in the profile manager.
- Restored the terminal safely when the TUI exits through a panic.
- Updated profile editing controls and inline settings hints.

## [0.2.7] - 2026-09-06

- Include-hidden patterns can override matching exclude patterns.
