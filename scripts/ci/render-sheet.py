#!/usr/bin/env python3
"""Usage: scripts/ci/render-sheet.py <renders-dir> <new-out-dir>

The change sheet of the desktop CI job (ci-desktop.yml, macOS): compares the
render set in <renders-dir>, drawn from the checked-out commit, with main's
and writes into <new-out-dir>

  sheet.md          which set it compares with, then the changed screens, or
                    one line saying that none changed or that there was
                    nothing to compare with; also in the log and the job
                    summary
  sheet.html        when some changed: every changed screen before and after,
                    in both themes
  before/, after/   the PNGs it shows, as <theme>/<screen>.png

A screen is a PNG directly under a theme's folder; Tab-step pictures are not
compared. It counts as changed when its pixels did, in either theme. The
compare is exact, because two hosted runners draw the same bytes (#1480), and
uses the standard library only: two pictures are the same when their bytes
are, or their PNG headers and inflated pixel data, which an encoder update
that only packs them differently leaves alone.

Main's set is the nearest one drawn from an ancestor of HEAD: by the merge
queue, or by the nightly, which draws main once a day. So a branch behind
main is not shown main's later changes, and a week without a queue set
(artifacts last 7 days) does not lose the compare. When no ancestor's set is
left, main's newest stands in, and sheet.md says that main's own changes show
too. When main has none at all, sheet.md says so, which is no failure.

It reads artifacts, which are untrusted, so run it with `python3 -I` and a
read-only token, in a clone with its history and origin/main. Needs git and
gh, signed in. An error exits 1, which the job ignores: the sheet decides no
merge.
"""

import html
import os
import subprocess
import sys
import tempfile
import zlib
from pathlib import Path

REPO = os.environ.get("GITHUB_REPOSITORY", "lawkitt/mdoc")
SERVER = os.environ.get("GITHUB_SERVER_URL", "https://github.com")
ARTIFACT = "renders-macos"
THEMES = ("light", "dark")
QUEUE = "gh-readonly-queue/main/"
NIGHTLY = ".github/workflows/nightly.yml"


def out_of(*command):
    return subprocess.run(command, check=True, stdout=subprocess.PIPE, text=True).stdout


def main_sets():
    """Main's sets still kept, as (commit, run, branch), newest first.

    A fork's run is never one, whatever its branch is called."""
    rows = out_of(
        *("gh", "api", "--paginate", f"repos/{REPO}/actions/artifacts?name={ARTIFACT}&per_page=100"),
        "--jq",
        ".artifacts[] | select(.expired | not)"
        " | select(.workflow_run.head_repository_id == .workflow_run.repository_id)"
        " | [.created_at, .workflow_run.head_sha, (.workflow_run.id | tostring), .workflow_run.head_branch]"
        " | @tsv",
    )
    sets = [tuple(row.split("\t")[1:]) for row in sorted(rows.splitlines(), reverse=True)]
    return [s for s in sets if s[2] == "main" or s[2].startswith(QUEUE)]


def ages(ref):
    """Each commit of a ref's history with its place in it, newest 0."""
    return {commit: i for i, commit in enumerate(out_of("git", "rev-list", ref).split())}


def candidates():
    """Main's sets in the order to try them, each with whether HEAD has its commit."""
    head, main = ages("HEAD"), ages("origin/main")
    sets = main_sets()
    # HEAD itself (0) is what is compared.
    own = sorted((s for s in sets if head.get(s[0], 0) > 0), key=lambda s: head[s[0]])
    rest = sorted((s for s in sets if s[0] in main and s[0] not in head), key=lambda s: main[s[0]])
    return [(s, True) for s in own] + [(s, False) for s in rest]


def fetch_base(scratch):
    """Main's set as (folder, commit, run, whether HEAD has the commit), or None."""
    for i, ((commit, run, branch), own) in enumerate(candidates()):
        # Another run on main may have drawn any ref (ci-desktop.yml's input).
        if branch == "main" and out_of("gh", "api", f"repos/{REPO}/actions/runs/{run}", "--jq", ".path").strip() != NIGHTLY:
            continue
        folder = scratch / str(i)
        out_of("gh", "run", "download", run, "--repo", REPO, "--name", ARTIFACT, "--dir", str(folder))
        # The runner writes it last: a set without it is a failed run's.
        if (folder / "summary.json").is_file():
            return folder, commit, run, own
    return None


def pixels(png):
    """What a PNG draws: its header and its inflated rows, still filtered."""
    if png[:8] != b"\x89PNG\r\n\x1a\n":
        raise ValueError("not a PNG")
    header, packed, at = b"", [], 8
    while at < len(png):
        size = int.from_bytes(png[at : at + 4], "big")
        kind, body = png[at + 4 : at + 8], png[at + 8 : at + 8 + size]
        if kind == b"IHDR":
            header = body
        elif kind == b"IDAT":
            packed.append(body)
        at += size + 12
    return header, zlib.decompress(b"".join(packed))


def same(a, b):
    a, b = a.read_bytes(), b.read_bytes()
    return a == b or pixels(a) == pixels(b)


def screens(folder):
    return {png.stem for theme in THEMES for png in (folder / theme).glob("*.png")}


def compare(before, after):
    """The changed screens, each as {theme: changed, same, new, removed or none}."""
    changed = {}
    for screen in sorted(screens(before) | screens(after)):
        states = {}
        for theme in THEMES:
            old, new = (folder / theme / f"{screen}.png" for folder in (before, after))
            if old.is_file() and new.is_file():
                states[theme] = "same" if same(old, new) else "changed"
            else:
                states[theme] = "new" if new.is_file() else "removed" if old.is_file() else "none"
        if any(state in ("changed", "new", "removed") for state in states.values()):
            changed[screen] = states
    return changed


STYLE = (
    "body{font:14px system-ui;margin:24px;background:#888}div{display:flex;gap:16px}"
    "figure{margin:0;flex:1}img{width:100%}"
)


def write_pictures(out, before, after, changed):
    page = [f'<!doctype html><meta charset="utf-8"><title>Changed screens</title><style>{STYLE}</style>']
    for screen, states in changed.items():
        page.append(f"<h2>{html.escape(screen)}</h2>")
        for theme, state in states.items():
            page.append(f"<h3>{theme}: {state}</h3><div>")
            for side, folder in (("before", before), ("after", after)):
                name = f"{theme}/{screen}.png"
                if not (folder / name).is_file():
                    page.append(f"<figure><figcaption>{side}: none</figcaption></figure>")
                    continue
                copy = out / side / name
                copy.parent.mkdir(parents=True, exist_ok=True)
                copy.write_bytes((folder / name).read_bytes())
                src = html.escape(f"{side}/{name}")
                page.append(f'<figure><figcaption>{side}</figcaption><a href="{src}"><img src="{src}"></a></figure>')
            page.append("</div>")
    (out / "sheet.html").write_text("\n".join(page) + "\n", encoding="utf-8")


def sheet(after, out, scratch):
    """Writes the pictures; returns sheet.md's text."""
    if not (after / "summary.json").is_file():
        return "Nothing compared: this run's render set is incomplete."
    base = fetch_base(scratch)
    if base is None:
        return "Nothing compared: main has no macOS render set left (artifacts last 7 days)."
    before, commit, run, own = base
    against = f"main's set of {commit[:8]} ({SERVER}/{REPO}/actions/runs/{run})"
    if not own:
        against += (
            ", main's newest, which this branch does not have: the sets of the commits it has are gone,"
            " so main's own changes since then show too"
        )
    changed = compare(before, after)
    if not changed:
        return f"No screen changed: all {len(screens(after))} match {against}."
    write_pictures(out, before, after, changed)
    lines = [
        f"{len(changed)} of {len(screens(before) | screens(after))} screens changed against {against}.",
        "",
        "`before/<theme>/<screen>.png` and `after/<theme>/<screen>.png`; `sheet.html` shows them side by side.",
        "",
        "| Screen | " + " | ".join(THEMES) + " |",
        "|---" * (1 + len(THEMES)) + "|",
    ]
    lines += [f"| {screen} | " + " | ".join(states.values()) + " |" for screen, states in changed.items()]
    return "\n".join(lines)


def main():
    if len(sys.argv) != 3:
        sys.exit("usage: scripts/ci/render-sheet.py <renders-dir> <new-out-dir>")
    out = Path(sys.argv[2])
    out.mkdir(parents=True)
    with tempfile.TemporaryDirectory() as scratch:
        text = sheet(Path(sys.argv[1]), out, Path(scratch))
    (out / "sheet.md").write_text(text + "\n", encoding="utf-8")
    print(text)
    if summary := os.environ.get("GITHUB_STEP_SUMMARY"):
        with open(summary, "a", encoding="utf-8") as file:
            file.write(f"### Render sheet\n\n{text}\n")


if __name__ == "__main__":
    main()
