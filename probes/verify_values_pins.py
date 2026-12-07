"""Verify the values corpus stderr pins byte-exactly against the live
reference interpreter (the pin provenance check for gh #216/#218)."""
import subprocess
from pathlib import Path

CORPUS = Path("tests/corpus/values")
REF = "/opt/homebrew/bin/python3.14"
mism = []
for src in sorted(CORPUS.glob("*.py")):
    pin = (CORPUS / "expected" / f"{src.stem}.stderr").read_bytes()
    r = subprocess.run([REF, str(src)], capture_output=True, timeout=120)
    if r.stderr != pin:
        mism.append((src.name, len(pin), len(r.stderr)))
print("stderr pin mismatches vs live oracle:", len(mism))
for m in mism[:8]:
    print(" ", m)
