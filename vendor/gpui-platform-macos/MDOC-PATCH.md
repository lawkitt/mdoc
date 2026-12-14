# Vendored: gpui_platform_macos 0.3.0

Source: crates.io `gpui_platform_macos` 0.3.0 (zed-industries/gpui v0.3.0,
531fd5df; Apache-2.0, see LICENSE-APACHE). Registry checksum:
`c824aeadb7d718d6407c7cb61912844a89e948085419446b641af737657d3afd`.
Re-ported from `gpui-pre-macos` 0.3.12 for [#1560](https://github.com/lawkitt/mdoc/issues/1560)
(ADR 0119): the patches applied with offsets and no conflicts. The drag is in
`src/text_drag.rs`, included into `window.rs` to share its window state.

Local changes, marked `mdoc patch`:

- `platform.rs`: the app delegate answers `applicationShouldTerminate:`
  with the `TerminateReply` of the handler from
  `set_should_terminate_handler` (Now, Cancel, or Later, answered by
  `reply_to_should_terminate`); all three are exported from
  `gpui_platform_macos.rs`. Without a handler it terminates now, as
  upstream. mdoc sets it in `src/app/system_quit.rs`, so a quit from the
  Dock, an Apple Event or logout asks about unsaved work like ⌘Q (ADR 0071).
- `status_item.rs` (new): `set_status_item` shows one `NSStatusItem` whose
  button draws a `StatusImage` (the app's PNGs at 1x and 2x, loaded as one
  template `NSImage`) and calls back on click, or removes it;
  `status_item_bounds` gives the button's display and bounds (top-left
  origin) so a `WindowKind::PopUp` window can open under it. `window.rs`'s
  `display_id_for_screen` is `pub(crate)` for it. mdoc uses them in
  `src/shelf/menu_bar.rs` for the menu bar shelf (ADR 0084).
- `text_drag.rs` (included into `window.rs`): `start_text_and_file_drag`
  starts an outbound drag from a window's last left mouse down carrying one
  `NSPasteboardItem` with both plain text and a file URL (upstream's
  `start_external_drag` carries files only). It shows an optional `DragCard`
  (title and first line, light or dark, drawn as a rounded `NSImage`) in
  place of the `.md` icon, and calls `on_end(dropped)` exactly once: from
  `draggingSession:endedAtPoint:operation:`, with `false` when a later drag
  starts first, or at once when the drag cannot start. The source window and
  the image are retained until the drag ends.
- `presence.rs` (new): `hide_window` (`orderOut:`, which GPUI lacks) and
  `set_dock_visible` (the activation policy, Regular or Accessory), so with
  the menu bar item on, closing mdoc's window hides it and mdoc leaves the
  Dock until it shows again (ADR 0084). `set_window_height_keeping_top`
  gives a window a new content height with its top edge kept and no
  animation, clamped to its screen's visible frame, so the shelf popup fits
  its content under the menu bar item; the layer's contents are pinned to
  the top and the window refreshes 20 ms later, once AppKit's own redraw is
  past. Debug builds assert they run on the main thread and that AppKit
  accepts the policy. The native effect is a GUI check.
- `pasteboard.rs`: a string written with the metadata
  `CONCEALED_CLIPBOARD_METADATA` is written for this Mac only
  (`prepareForNewContentsWithOptions:` with
  `NSPasteboardContentsCurrentHostOnly`), so Universal Clipboard does not
  carry it, and carries the empty marker types
  `org.nspasteboard.ConcealedType` and `org.nspasteboard.TransientType`, so
  clipboard managers skip it. Every other copy is unchanged. mdoc tags
  restored text with it (`src/review/restored_clipboard.rs`).

Dropped in the move to 0.3.0: the save panel message
(`set_next_save_prompt_message`), which had no caller since #1145.

`set_dock_visible` calls AppKit directly. 0.3.0 adds
`App::set_activation_policy` and windowing requests, but its platform
skips the policy for a headless app; whether they can replace it is
checked with the next upgrade, not assumed here.

Drop this directory, the patch entry and the `gpui_macos` dependency once
the adopted GPUI family can answer `applicationShouldTerminate:` and offers
a status item, a text and file drag, window hiding, the activation policy
for a windowed app and concealed clipboard text. When updating GPUI,
re-vendor the adopted version and reapply only these changes
(`just gpui-upstream` lists each file to re-port or retire).
