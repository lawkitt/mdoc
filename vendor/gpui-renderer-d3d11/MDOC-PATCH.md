# Vendored: gpui_renderer_d3d11 0.3.0, with upstream #282

Source: crates.io `gpui_renderer_d3d11` 0.3.0 (zed-industries/gpui v0.3.0,
531fd5df; Apache-2.0, see LICENSE-APACHE). Registry checksum:
`45d177a9bb51b2ce8ec40209b89bee463d9571e4cb6844546ee8455512e07447`.
Test-only: nothing here runs in the product app, whose windows draw
through the published code.

Local changes:

- The `src/` part of [zed-industries/gpui#282](https://github.com/zed-industries/gpui/pull/282)
  (1595841379ee08c06aa439d4351b5d327e0c0c1e), which merged after the 0.3.0
  tag: `D3D11HeadlessRenderer` (`headless.rs`), an offscreen Direct3D 11
  renderer, and the renderer's offscreen paths it needs, behind
  `test-support`. `D3D11HeadlessRenderer::new` takes the first adapter with
  GPUI's feature level, and WARP only when no GPU is found.
- `mdoc patch`: `D3D11HeadlessRenderer::warp` and `DirectXDevices::warp`
  always take the WARP software adapter, which every Windows machine has.
  mdoc's headless renders use it, so Windows baselines match on every
  machine: a GPU and WARP differ in anti-aliasing (#1775).

Drop the `warp` constructor only for a released way to pick the adapter, and this
directory and the patch entry go once a released GPUI includes #282 and that
way. When updating GPUI, compare against the published source first
(`just gpui-upstream` marks `headless.rs` "retire" when upstream has it).
