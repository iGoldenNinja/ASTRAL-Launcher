"""Maintainer tool. Re-run only on a separately reviewed component set."""
from pathlib import Path
import hashlib
import json

root = Path(__file__).resolve().parents[1]
target = root / "astral/pins.py"
files = {}
for base in ("assets", "payload"):
    for path in sorted((root/base).rglob("*")):
        if path.is_file():
            with path.open("rb") as fh:
                files[path.relative_to(root).as_posix()] = hashlib.file_digest(fh, "sha256").hexdigest()
target.write_text('"""Frozen component digests for this release."""\nPINS = '+json.dumps(files, sort_keys=True, indent=4)+'\n',
                  encoding="utf8", newline="\n")
