# Focus workspace captures (#1881)

Native window captures for the #1881 walkthrough. Public fixture only
(`docs/product-media/Settlement agreement.md` / `.docx`), each run in a fresh
`MDOC_DEV_PROFILE` scratch folder, debug build. Names: `<os>-<theme>-<width>-r<row>-<what>.png`.

## mac/ — macOS 27.2 (Apple M4), debug build

Hand-mark path: Find names → Cancel the model download, select "Maya Bennett", ⌘⌥P.
Window sizes: 1100×760 and 720×480.

| Commit | Files |
|---|---|
| 43f91230 | light-1100 r2-panel-doubt, r4-reply-page |
| dd9f2e92 | dark-1100 r2-card-and-panel, r3-forai-pending, r3-forai-done; light-1100 r3-forai-pending, r3-forai-done; light-720 r2-same-person-forai, r5-panel, r5-forai-pending |
| 7f381788 | dark-1100 r2-doubt-card, r4-reply; light-1100 r2-doubt-card, r4-reply; light-720 r2-doubt-card |
| 05f4848c | dark-1100 r2-card-replaced; dark-720 r1-outline, r5-sidebar-folded; light-1100 r1-text-outline; light-720 r5-sidebar-folded |
| 94faab6b | dark-1100 r1-text |

The same clause in each: "…she may disclose them to her husband, Daniel Bennett, …"
→ For AI "her husband, PERSON_1," (Same person) or "PERSON_2," (Different person).

## windows/ — pushed by the Windows hub (see #1882)

Windows 11 Pro 26300 (Ryzen 9 3900X, 1600×900 at 100%), debug build, PrintWindow
captures of the mdoc window only. Window sizes: 1100×780 and 720×480.
Rows 2–4 use the hand-mark path above; `model-*` is the Standard model scan
(Download & scan, then Replace all) in its own fresh profile.

| Commit | Files |
|---|---|
| 43f91230 | dark-1100 r2-card-and-panel, r2-panel-collapsed, r3-for-ai-end-pending, r3-for-ai-end-done, r4-reply-page; dark-720 r2-panel-collapsed, r3-for-ai-end-pending, r3-for-ai-end-done, r4-reply-page; light-1100 r3-for-ai-end-done, r4-reply-page, r4-share-reply; light-720 r3-for-ai-done, r4-reply-page, r4-share-reply |
| 7f381788 | dark-1100 r2-doubt-card, r2-after-replace, r2-for-ai-pending, r4-share-reply, model-for-ai-top, model-for-ai-end; dark-720 r2-card-and-panel, r2-doubt-card, r2-for-ai-pending, r4-share-reply; light-1100 r2-card-and-panel, r2-doubt-card, r2-after-replace, r2-for-ai-pending; light-720 r2-card-and-panel, r2-doubt-card, r2-for-ai-pending |
| 94faab6b | dark-1100 r1-text, r1-docx-text-on-open, r1-original-chosen, r3-for-ai-pending, r3-review-done; dark-720 r1-text, r1-docx-text-on-open, r3-for-ai-pending, r3-review-done, r5-header; light-1100 r1-docx-text-on-open, r3-for-ai-pending, r3-review-done; light-720 r1-docx-text-on-open, r3-for-ai-pending, r3-review-done, r5-header |

r4: the synthetic reply "PERSON_1 should sign first. PERSON_9 is not in the
document." `r4-share-reply` shows "1 value restored · 1 unrecognized" in the
caution colour. At 7f381788 the saved reply page showed it muted; at 43f91230
`r4-reply-page` shows it in the caution colour too.

At 43f91230 (Mac's recheck list): `r2-panel-collapsed` keeps the Daniel Bennett
"Possible match · Review →" row under a collapsed Maya Bennett;
`r3-for-ai-end-pending` / `-done` are For AI scrolled to the end, before and
after deciding the possible match (Different person, then Keep);
`r2-card-and-panel` shows the name card below the selection, clear of Parties
line 1.
