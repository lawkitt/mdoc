# PROBE #1775: gpui_platform_macos 0.3.0 with mdoc's macOS patches

Throwaway branch only (never a PR). Source: crates.io `gpui_platform_macos`
0.3.0 (zed-industries/gpui v0.3.0, 531fd5df; Apache-2.0). The patch from
`vendor/gpui-pre-macos` (0.3.12) applied with offsets and no conflicts:

- `platform.rs`: `applicationShouldTerminate:` handler. The save panel
  message is dropped (no caller since #1145).
- `pasteboard.rs`: concealed clipboard text.
- `presence.rs`, `status_item.rs`, `text_drag.rs` (included in `window.rs`):
  the menu bar shelf (ADR 0084).
