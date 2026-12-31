"""Checks that the text of a pull request says whether AI was used.

    python scripts/check_pr.py body.md      a file with the text
    python scripts/check_pr.py -            the text from standard input
    python scripts/check_pr.py --event F    the event file of a CI run

It wants an "AI disclosure" heading, or a line that begins with those words, and something written there. What is written there is for people to read,
so no wording, model name or list is asked for. It reads one text, sends nothing, and needs only Python 3.
"""

import argparse
import json
import re
import sys

MISSING = """This pull request has no AI disclosure. Add one at the end of its text, in your own words. For example:

## AI disclosure

No AI used.

CONTRIBUTING.md has more examples."""
NAME = r"[*_`]*AI[\s-]+disclosure[*_`]*"


def disclosure(text):
    """What the text says about AI. None: it has no such part. Empty: the part is there and nobody filled it in."""
    lines = re.sub(r"<!--.*?(?:-->|\Z)", "", text or "", flags=re.S).splitlines()
    found = None
    for at, line in enumerate(lines):
        heading = re.match(rf"\s{{0,3}}(#{{1,6}})\s*{NAME}\s*:?(.*)$", line, re.I)
        plain = heading or re.match(rf"\s*(?:[-*+>]\s+)?()(?:{NAME})\s*(?::[*_]*(.*)|$)", line, re.I)
        if not plain:
            continue
        said, level = [(plain[2] or "").strip(" #")], len(plain[1]) or 6
        for below in lines[at + 1:]:
            next_heading = re.match(r"\s{0,3}(#{1,6})\s", below)
            if next_heading and len(next_heading[1]) <= level:
                break
            said.append(below)
        found = "\n".join(said).strip()
        if re.search(r"\w", found):
            return found
        found = ""
    return found


def main(words=None):
    ask = argparse.ArgumentParser(description="Checks the AI disclosure of a pull request.")
    ask.add_argument("file", nargs="?", help="a file with the text of the pull request, or - for standard input")
    ask.add_argument("--event", help="the event file of a CI run")
    said = ask.parse_args(words)
    if bool(said.file) == bool(said.event):
        ask.error("name one file, or --event with one")
    if said.event:
        with open(said.event, encoding="utf-8") as file:
            text = (json.load(file).get("pull_request") or {}).get("body")
    elif said.file == "-":
        text = sys.stdin.buffer.read().decode("utf-8-sig", errors="replace")
    else:
        with open(said.file, encoding="utf-8-sig", errors="replace") as file:
            text = file.read()
    if not disclosure(text):
        print(MISSING, file=sys.stderr)
        return 1
    print("The AI disclosure is there.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
