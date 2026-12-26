#!/usr/bin/env python3
"""Compile scripts/<name>.sx with Stage-3 silexc into a temp dir and execute it."""
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

ALLOWED = {"check-capabilities", "check-rust-size", "check-version"}


def main() -> int:
    if len(sys.argv) < 2 or sys.argv[1] not in ALLOWED:
        print(f"usage: {sys.argv[0]} <{'|'.join(sorted(ALLOWED))}> [args...]", file=sys.stderr)
        return 64
    name, args = sys.argv[1], sys.argv[2:]
    silexc = os.environ.get("SILEXC", "").strip() or shutil.which("silexc")
    if not silexc:
        print(f"silexc is required to run scripts/{name}.sx (set SILEXC or install via setup-silex)", file=sys.stderr)
        return 127
    sx = Path(__file__).resolve().parent / f"{name}.sx"
    with tempfile.TemporaryDirectory(prefix=f"repomap-{name}-") as td:
        elf = Path(td) / name
        subprocess.run([silexc, "--emit=elf", str(sx), "-o", str(elf)], check=True)
        os.chmod(elf, 0o755)
        proc = subprocess.run([str(elf), *args])
        return proc.returncode


if __name__ == "__main__":
    raise SystemExit(main())
