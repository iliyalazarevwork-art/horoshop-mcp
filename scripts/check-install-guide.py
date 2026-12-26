"""Runs the commands of README.md and docs/install.md in the real programs, as a person pastes
them, and looks at what each program saved.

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


def commands(text):
    """The lines that a person on this system copies from a page."""
    blocks = re.findall(rf"^ *```{'powershell' if WINDOWS else 'bash'}\n(.*?)```", text, re.S | re.M)
    return [line.strip() for block in blocks for line in block.strip().splitlines()]


def guide():
    """The quick start without the line that waits for a person, and every «mcp add» of the guide."""
    readme = (ROOT / "README.md").read_text("utf-8").split("\n## Швидкий старт\n")[1].split("\n## ")[0]
    start = [line for line in commands(readme) if not line.endswith(" login")]
    install = [line for line in commands((ROOT / "docs/install.md").read_text("utf-8")) if " mcp add " in line]
    return list(dict.fromkeys(start + install))


def terminal(text):
    """What the terminal of this system answers, and whether it was content."""
    env = {**os.environ, "CLINE_TRUST_WORKSPACE": "1"}  # Cline shows its list only in a trusted folder
    if WINDOWS:
        # GitHub starts this script from PowerShell 7. A window from the Start menu has no modules of it.
        env.pop("PSMODULEPATH", None)
        code = base64.b64encode(text.encode("utf-16-le")).decode()
        shell = ["powershell", "-NoProfile", "-OutputFormat", "Text", "-EncodedCommand", code]
    else:
        shell = ["sh", "-c", text]
    done = subprocess.run(shell, env=env, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=180)
    return done.returncode == 0, done.stdout.decode("utf-8", "replace")


def saved(line, said):
    """The program has the server under its name, with our path and every option after it."""
    name = re.search(r"horoshop[\w-]*", line)[0]
    options = [word for word in re.split(r"horoshop-mcp(?:\.exe\")?(?= |$)", line)[-1].split() if word.strip('"') != "--"]
    started = r"horoshop-mcp(?:\.exe)?\s+" + r"\s+".join(map(re.escape, options))
    return bool(re.search(rf"{name}(?![\w-])", said) and re.search(started, said))


def works(line):
    good, said = terminal(line)
    if " mcp add " in line:
        program = line.split()[0]
        said += terminal(f"{program} {'config mcp' if program == 'cline' else 'mcp list'}")[1]
        if program == "cline":  # Its list has the names only, its file has the commands
            file = (Path.home() / ".cline/data/settings/cline_mcp_settings.json").read_text("utf-8")
            said += re.sub(r'["\[\]{},:\s]+', " ", file.replace('"args"', ""))
        good = good and saved(line, said)
    print(f"::group::{line}\n{said}\n::endgroup::")
    print("✅" if good else "❌", line)
    return good


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8", line_buffering=True)
    lines = guide()
    assert len(lines) > 9, "README.md or docs/install.md has another form now"
    sys.exit(0 if all([works(line) for line in lines]) else 1)
