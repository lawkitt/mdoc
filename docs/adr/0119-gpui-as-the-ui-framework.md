# GPUI as the UI framework

Status: Accepted, 2026-11-15. Amended 2026-12-14: the official `gpui`
releases replace the `gpui-pre` snapshots (#1774, #1560).

## Why

mdoc's editor, PDF viewer and offscreen render harness came from Zorite,
which is built on GPUI, Zed's GPU-rendered Rust UI framework. Leaving it is
a frontend migration that needs equivalents for editor layout and input,
the preview, accessibility, window lifecycle and the harness. mdoc uses the
official `gpui` releases from zed-industries/gpui, owns forks of Zorite's
editor, PDF viewer and BiDi crates, and vendors the macOS and Windows
platform crates and, for the Windows headless renders only, the Direct3D 11
renderer in `vendor/`. Each patch is listed with its reason and removal
condition in that crate's `MDOC-PATCH.md` and re-ported on every upgrade;
`just gpui-upstream` reports what to re-port or retire. An exact Git
revision is used only for a named upstream fix, with its reason and removal
condition beside it. One GPUI type family runs across every desktop crate.
The macOS minimum, 12.0, is the target of GPUI's Metal shader build.

## Rejected

- **Iced, Slint or Tauri**: the migration above.
- **GPUI Fast, GPUI Kit, GPUI CE or a Zed Git pin**: a second GPUI type
  family beside the published packages.
- **The `gpui-pre` snapshots**: weekly snapshots of Zed's tree; the official
  releases carry fewer patches and fix right-to-left order on Windows
  (#1803).

## Revisit when

An upgrade can't keep behaviour on macOS and Windows, the headless renders
and the harness working, or GPUI stops publishing packages.
