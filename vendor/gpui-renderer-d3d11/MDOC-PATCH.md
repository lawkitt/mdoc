# PROBE #1775: gpui_renderer_d3d11 0.3.0 with upstream #282 backported

Throwaway branch only (never a PR). Source: crates.io `gpui_renderer_d3d11`
0.3.0 (zed-industries/gpui v0.3.0; Apache-2.0), plus the `src/` part of
zed-industries/gpui#282 (1595841379ee08c06aa439d4351b5d327e0c0c1e), which
merged after the 0.3.0 tag: `D3D11HeadlessRenderer`, an offscreen D3D11
renderer on the first adapter with GPUI's feature level (WARP only when no
GPU is found), behind `test-support`. Drop this directory when a released
GPUI includes #282.
