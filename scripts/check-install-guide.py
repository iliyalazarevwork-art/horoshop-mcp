"""Runs the commands of README.md and docs/install.md in the real programs, as a person pastes
them, and looks for the server in the list of each program.

    python3 scripts/check-install-guide.py

It installs the latest release and changes the settings of these programs, so run it on a
computer that nobody uses: the workflow «Install guide» does this on Linux, macOS and Windows.
"""

import base64
import os
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
WINDOWS = os.name == "nt"
# The guide has one path in its lines and tells people on Windows to write the other one.
PATH = "~/.local/bin/horoshop-mcp"
WINDOWS_PATH = r'"$env:LOCALAPPDATA\Programs\horoshop-mcp\horoshop-mcp.exe"'


def quick_start():
    """The commands of the README for this system, without those that wait for a person."""
    text = (ROOT / "README.md").read_text("utf-8").split("\n## Швидкий старт\n")[1].split("\n## ")[0]
    blocks = re.findall(rf"```{'powershell' if WINDOWS else 'bash'}\n(.*?)```", text, re.S)
    lines = [line.strip() for block in blocks for line in block.strip().splitlines()]
    return [line for line in lines if not line.endswith((" login", " connect"))]


def guide():
    """The «mcp add» lines of the guide."""
    lines = re.findall(r"^[a-z]+ mcp add .*horoshop.*$", (ROOT / "docs/install.md").read_text("utf-8"), re.M)
    return [line.replace(PATH, WINDOWS_PATH) for line in lines] if WINDOWS else lines


def terminal(text):
    """What the terminal of this system answers, and whether it was content."""
    if WINDOWS:
        shell = ["powershell", "-NoProfile", "-EncodedCommand", base64.b64encode(text.encode("utf-16-le")).decode()]
    else:
        shell = ["sh", "-c", text]
    done = subprocess.run(shell, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=180)
    return done.returncode == 0, done.stdout.decode("utf-8", "replace")


def works(line):
    good, said = terminal(line)
    print(f"::group::{line}\n{said}")
    if " mcp add " in line:
        program, name = line.split()[0], re.search(r"horoshop[\w-]*", line)[0]
        good, said = terminal(f"{program} {'config mcp' if program == 'cline' else 'mcp list'}")
        print(said)
        good = re.search(rf"{name}(?![\w-])", said) is not None
    print("::endgroup::")
    print("✅" if good else "❌", line)
    return good


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8", line_buffering=True)
    os.environ["CLINE_TRUST_WORKSPACE"] = "1"  # Cline shows the list only in a folder that a person trusts
    lines = list(dict.fromkeys(quick_start() + guide()))
    assert len(lines) > 7, "README.md or docs/install.md has another form now"
    sys.exit(0 if all([works(line) for line in lines]) else 1)
