# PROBE #1775: gpui_platform_windows 0.3.0 with mdoc's clipboard patch

Throwaway branch only (never a PR). Source: crates.io `gpui_platform_windows`
0.3.0 (zed-industries/gpui v0.3.0; Apache-2.0). Changes:

- `clipboard.rs`: concealed clipboard text (from `vendor/gpui-pre-windows`,
  applied with an offset).
- `gpui_platform_windows.rs`: exports `CONCEALED_CLIPBOARD_METADATA`, and
  re-exports `gpui_renderer_d3d11::D3D11HeadlessRenderer` under
  `test-support` as upstream #282 does.

Dropped: the save dialog title (no caller since #1145). The old WARP
headless patch is replaced by upstream #282 in `vendor/gpui-renderer-d3d11`.
