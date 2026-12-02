# Desktop sessions

The brief of a minor's two computer-use sessions, on the Mac and the PC
([release.md](../../docs/specs/release.md), Desktop acceptance). The fleet
skill's `gui.md` applies too.

## The prompt

In the mdoc checkout, in Claude Desktop:

> Run the desktop session of `<tag or commit>` from scripts/desktop-session/README.md;
> results to #`<issue>`.

Before leaving the machine, the maintainer quits the installed mdoc, hides
other apps, turns Do Not Disturb on, adds a Russian keyboard layout if there
is none and, on Windows, clears the clipboard history (Win+V shows it). Then
they wait for step 1's card and approve it: nobody answers it later.

## Start

1. Ask for full-screen control at once. Drags, held keys and the menu bar
   need it, and the app-only grant makes Explorer click-only.
2. Check it out in a new worktree (`git worktree add --detach`); 0.4.0 and
   older lack this folder.
3. `scripts/desktop-session/session.sh build` (its header: what it makes),
   in Git Bash on Windows. Nothing here downloads a model.
4. `session.sh open`. The title must end in "dev profile"; otherwise quit
   mdoc, run nothing and report it.
5. Capture mdoc's window. If that takes over 30 seconds, end with "capture
   hangs": on a Mac, restarting `replayd` or the Mac clears it.
6. Show `fixtures` in a Finder or Explorer window. Only these files and
   typed text go on screen.

Start mdoc only with `session.sh open`, or on macOS also from the Dock and
Open With: the executable started by itself opens the real profile.

## Stop

- Check `gui.md`'s idle gate before the first row. Any input you didn't
  make, a locked screen, a system, Keychain or permission dialog, a password
  field, or anything private on screen ends the session.
- Never open a browser or an AI app, download a model, change a system
  setting, or open Settings › AI connector: its setup writes Claude
  Desktop's real configuration.
- Leave a row after 15 minutes and end after 60; the rest is Not run.

## Rows

Use real mouse and keyboard input; read results from the accessibility tree
or a capture of mdoc's window. A row whose input the tool lacks is Not run.

| ID | Drive | Pass |
|---|---|---|
| S1 | From the fixtures window drag `Settlement agreement.docx` onto Home and `reference.pdf` onto the sidebar; open the Project "Lease dispute" and drag `gps-rotated.jpg` onto its page. Decline any offered download | The first two open; the image is a document of the Project |
| S2 *macOS* | With mdoc running, then quit: right-click `Settlement agreement.md` › Open With › **mdoc session**, never "mdoc" | Both open it, titled "dev profile" |
| S3 *macOS* | Click mdoc's menu bar item. On the "Lease" row press Copy for AI and paste into a new plain-text TextEdit document; then drag the row's preview into it. Close TextEdit without saving | Both texts hold PERSON_1 and PERSON_2, and neither "Petrova" nor "Ivanov" |
| S4 | With three documents open, hold ⌃ (Ctrl), press Tab twice, look, release; again with ⇧ | The list stays up while held, the chosen document opens on release, and ⇧ goes backwards |
| S5 | Open the Russian agreement. Switch to the Russian layout and press keys one at a time (typing text whole skips the layout): `ljujdjh`, space, `lfufdjh`, space. Press the same keys in find, then switch the layout back | The text reads "договор дагавор"; only "дагавор" is underlined; find takes Cyrillic and finds both words |
| S6 *Windows* | Copy for AI in "Lease", then Win+V: Not run unless the panel holds it. In the unreviewed `Settlement agreement.md` select a line, Ctrl+C, paste it into a new mdoc document, then Win+V; Esc | It pastes, but isn't in the panel |
| S7 | Put `PERSON_1 pays PERSON_2 900 EUR.` on the clipboard from the terminal. Open "Lease" and Paste AI reply (⌥⇧⌘V, Ctrl+Alt+Shift+V). Then Move to New Project, the toast's Undo, and Move to Project… into one made for it | After each step the reply reads "Anna Petrova pays Boris Ivanov 900 EUR.", and Copy for AI's text has no name |
| S8 *macOS* | Add a word to "Lease" and press ⌘Q at once; `session.sh open`. Add another and choose Quit from the Dock icon's menu; open again | No question; both words are there |

Then walk the app freely until the hour ends, starting with what
`CHANGELOG.md` and `changes/` say is new. Each problem becomes an
issue with steps, expected and actual result.

## Evidence

One comment on the issue, and nothing committed:

```text
Desktop session, <macOS|Windows> <OS version>, <commit>, <start>–<end>
S1 Pass — <what was seen, in one line>
S3 Fail — <what was seen> → #<bug>
S6 Not run — <why>
Walk: <areas> — <issues, or none>
Ended: <done | stopped by …>
```

Every row has a line. Pass quotes what was read; captures
stay in the scratch folder. A must-fix Fail says so (release.md).

## Cleanup

Quit mdoc, close the windows this session opened, clear the clipboard, run
`session.sh remove` in the worktree, then remove the worktree. Delete no
other profile.
