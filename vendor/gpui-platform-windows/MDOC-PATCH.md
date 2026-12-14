# Vendored: gpui_platform_windows 0.3.0

Source: crates.io `gpui_platform_windows` 0.3.0 (zed-industries/gpui
v0.3.0, 531fd5df; Apache-2.0, see LICENSE-APACHE). Registry checksum:
`95287a8a84146797f782a341fabb59650cb433cb24c5b02711406c3a5b30b700`.
Re-ported from `gpui-pre-windows` 0.3.12 for [#1560](https://github.com/lawkitt/mdoc/issues/1560)
(ADR 0119).

Local changes, marked `mdoc patch`:

- `clipboard.rs`, with `CONCEALED_CLIPBOARD_METADATA` exported from
  `gpui_platform_windows.rs`: a string written with that metadata also
  carries the registered formats
  `ExcludeClipboardContentFromMonitorProcessing`,
  `CanIncludeInClipboardHistory` (DWORD 0) and `CanUploadToCloudClipboard`
  (DWORD 0), so Win+V history, cloud clipboard sync and clipboard monitors
  skip it. Every other copy is unchanged. mdoc tags restored text with it
  (`src/review/restored_clipboard.rs`).
- `gpui_platform_windows.rs`, feature `test-support`:
  `headless_text_system` builds the DirectWrite text system on its own. It
  needs no Direct3D device, window or event loop; 0.3.0's headless platform
  on Windows has a text system that draws nothing (`NoopTextSystem`), so
  every headless picture would have no text. mdoc's headless renders use
  it, and check first that one word leaves dark pixels.
- `direct_write.rs`: the change of
  [zed-industries/gpui#429](https://github.com/zed-industries/gpui/pull/429)
  (merge commit aadb652f130a1f57fccdf64c61917d6888d6bc1f, merged after the
  0.3.0 tag), with the `unicode-bidi` dependency it needs (already in the
  lockfile through gpui-bidi). A paragraph whose first strong character is
  right to left is laid out right to left, unwrapped, starting from no width
  and then sized to its text, so its origin is never at infinity. 0.3.0 laid
  every paragraph out left to right on Windows: in a Persian paragraph with
  Latin or digits the runs were in the wrong order, and caret and hit-testing
  (gpui-bidi takes the first strong character's level) disagreed with the
  glyphs. The headless `rtl-text` screen shows it. #429's own test lives in
  `gpui_platform`, outside this crate, and isn't ported.
- `gpui_platform_windows.rs`, features `d3d11` and `test-support`:
  re-exports `D3D11HeadlessRenderer` from `vendor/gpui-renderer-d3d11`, as
  upstream #282 does.

Line endings: 0.3.0 writes CF_UNICODETEXT with CRLF and reads it back with
LF (upstream, unchanged here), so a copy and paste within mdoc turns CRLF
into LF; main's 0.3.12 kept text as it was both ways. mdoc's own text uses
LF, so app code is not affected; Notepad receives CRLF as before.

Dropped in the move to 0.3.0: the save dialog title
(`set_next_save_prompt_message`), which had no caller since #1145, and the
WARP headless renderer, which upstream #282 replaces
(`vendor/gpui-renderer-d3d11`).

Drop the `direct_write.rs` change and the `unicode-bidi` dependency when a
published gpui_platform_windows includes #429.

Drop the `headless_text_system` export once a released GPUI's Windows headless
platform draws text, and the directory, the patch entry and the
`gpui_windows` dependency once its clipboard can also mark text concealed.
When updating GPUI, re-vendor the adopted version and reapply only these
changes (`just gpui-upstream` lists each file to re-port or retire).
