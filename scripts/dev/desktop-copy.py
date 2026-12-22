"""Usage: python3 scripts/dev/desktop-copy.py [base] (Python 3 and Git).

From the repo root, flag desktop copy added since the branch point and
inconsistent catalog fields. With no base, check local edits only.
Advisory only: dynamic keys need human review, and English fallbacks
and diagnostic text may be intentional.
"""
import json
import re
import subprocess
import sys
from pathlib import Path

root = Path("apps/desktop/src")
literal = r'"(?:[^"\\]|\\.)*"'
catalog = (root / "i18n/messages.rs").read_text(encoding="utf-8")
keys = set()


def fields(text):
    return sorted(re.findall(r"{\w+}", text))


# Some singular and plural keys share one row. Singular keys with a
# literal 1 can still supply {n} at the call site.
row = rf'({literal}(?:\s*\|\s*{literal})*)\s*=>\s*{{?\s*&\[((?:\s*{literal}\s*,?)+)\s*\]'
for names, translations in re.findall(row, catalog):
    aliases = re.findall(literal, names)
    keys.update(aliases)
    expected = [fields(key) for key in aliases]
    if any(not fields(key) and re.search(r"\b1\b", key) for key in aliases):
        expected.append(["{n}"])
    for value in re.findall(literal, translations):
        if not value[1:-1].strip() or fields(value) not in expected:
            print(f"Check translation: {aliases[0]} → {value}")

base = sys.argv[1] if len(sys.argv) > 1 else "HEAD"
diff = subprocess.check_output(
    ["git", "diff", "--no-ext-diff", "--no-color", "--dst-prefix=b/", "--diff-filter=d", "-U0",
     "--merge-base", "--end-of-options", base, "--", str(root)],
    encoding="utf-8",
)
changed = {}
path = None
for line in diff.splitlines():
    if line.startswith("+++ "):
        path = Path(line[6:]) if line.startswith("+++ b/") else None
    elif path is not None and line.startswith("@@ "):
        start, length = re.search(r"\+(\d+)(?:,(\d+))?", line).groups()
        lines = range(int(start), int(start) + int(length or 1))
        changed.setdefault(path, set()).update(lines)

for name in subprocess.check_output(
    ["git", "ls-files", "-z", "--others", "--exclude-standard", "--", str(root)],
    encoding="utf-8",
).split("\0"):
    if name.endswith(".rs"):
        changed[Path(name)] = None

# Skip comments and Rust literals that could throw off the next quote.
tokens = re.compile(
    r"""//[^\n]*|/\*.*?\*/|'(?:\\.|[^'\\])'|\b[bc]?r(?P<hash>#*)"(?P<raw>.*?)"(?P=hash)|"""
    + rf"(?P<wording>{literal})",
    re.DOTALL,
)
for path, lines in changed.items():
    if path.suffix != ".rs" or not path.is_file():
        continue
    if re.search(r"/(tests|headless_renders|i18n)[/.]|_tests\.rs$", path.as_posix()):
        continue
    source = path.read_text(encoding="utf-8")
    for match in tokens.finditer(source):
        if match["wording"] is None and match["raw"] is None:
            continue
        number = source.count("\n", 0, match.start()) + 1
        span = range(number, number + match[0].count("\n") + 1)
        if lines is not None and lines.isdisjoint(span):
            continue
        text = re.sub(r"\\\n\s*", "", match[0])
        if match["raw"] is not None:
            text = json.dumps(match["raw"], ensure_ascii=False)
        prefix = source[max(0, match.start() - 100):match.start()].rstrip()
        if not re.search("[a-zA-Z]", text):
            continue
        direct = re.search(
            r"\b(t|translate|phrase|localized|child|tooltip|placeholder|label|title)\($", prefix
        )
        if not direct and (path.name != "text.rs" or not re.search("[A-Z ]", text)):
            continue
        if text not in keys or prefix.endswith(("format!(", ".child(")):
            print(f"{path}:{number}: {text}")
