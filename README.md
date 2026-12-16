# Desktop skin: twelve screens proposed for #1429

**Headless renders, not native.** The frosted sidebar, real font
smoothing and the 150 ms fades do not show here. #1429's acceptance is by
eye in a native build on macOS and on Windows.

Rendered from a local merge of #1901 (settings), #1902 (shelf), #1903
(document) and #1904 (dialogs) on #1900, #1899 and #1898, with
`just headless-renders <dir> '<names>'`. Fixtures are the public ones.

| # | Screen | Shows |
|---|---|---|
| 1 | `home` | Home, the sidebar's rows, the kit buttons |
| 2 | `focus-text` | a document: 16 px, 1.55 line, the reading measure |
| 3 | `review` | the review panel beside the text |
| 4 | `document-menu` | a popover menu |
| 5 | `project-move-toast` | a toast with Undo, bottom centre |
| 6 | `settings-general` | segmented control, switches, Serif text, Opaque window |
| 7 | `settings-detection` | the radio, the neutral badge, category chips |
| 8 | `command-palette` | the palette over the dialogs' scrim |
| 9 | `keychain-explainer` | the Keychain explainer sheet |
| 10 | `confirm-delete-project` | a Critical destructive dialog |
| 11 | `shelf` | the menu bar shelf |
| 12 | `companion-review` | the AI companion window |

Each is in `light/` and `dark/`.
