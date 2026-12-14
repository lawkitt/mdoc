# Vendored: gpui_renderer_d3d11 0.3.0, with upstream #282

Source: crates.io `gpui_renderer_d3d11` 0.3.0 (zed-industries/gpui v0.3.0,
531fd5df; Apache-2.0, see LICENSE-APACHE). Registry checksum:
`45d177a9bb51b2ce8ec40209b89bee463d9571e4cb6844546ee8455512e07447`.
The patch replaces the published crate everywhere, so the product's
Windows windows draw through it too. The offscreen entry points are
test-only; the window path is upstream #282's restructuring, below.

Local changes:

- The `src/` part of [zed-industries/gpui#282](https://github.com/zed-industries/gpui/pull/282)
  (1595841379ee08c06aa439d4351b5d327e0c0c1e), which merged after the 0.3.0
  tag: `D3D11HeadlessRenderer` (`headless.rs`), an offscreen Direct3D 11
  renderer, behind `test-support`. To share the pipelines it restructures
  `directx_renderer.rs` for every build: `D3D11Renderer::new` goes through
  `with_target` with a window or offscreen target, the swap chain and
  DirectComposition are optional (always present for a window), and resize,
  presentation and device recovery follow the target. A window's first
  frame, resize, minimize and restore, display changes and device loss
  after sleep are native Windows checks for this PR.
  `D3D11HeadlessRenderer::new` takes the first adapter with GPUI's feature
  level, and WARP only when no GPU is found.
- `mdoc patch`: `D3D11HeadlessRenderer::warp` and `DirectXDevices::warp`
  always take the WARP software adapter, which every Windows machine has.
  mdoc's headless renders use it, so Windows baselines match on every
  machine: a GPU and WARP differ in anti-aliasing (#1775).

Drop the `warp` constructor only for a released way to pick the adapter,
and this directory and the patch entry go once a released GPUI includes
#282 and that way. When updating GPUI, compare against the published source first
(`just gpui-upstream` marks `headless.rs` "retire" when upstream has it).
