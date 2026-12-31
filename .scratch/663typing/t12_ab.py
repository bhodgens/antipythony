"""t12 attribution A/B: plain-class vs NamedTuple class attr-miss rendering."""
import os
import re
import subprocess

ORACLE = "/opt/homebrew/bin/python3.14"
APX = "/Volumes/tmp/aptarget/663typing/release/antipythony"
FENCE = os.path.expanduser(
    "~/.hermes/skills/software-development/antipythany/scripts/fence-run.sh"
)
HERE = os.path.dirname(os.path.abspath(__file__))

CASES = {
    "plain_class_miss": (
        "class P:\n    pass\nprint(P.__defaults__)"
    ),
    "annotated_class_miss": (
        "class P:\n    x: int = 1\nprint(P.x, P.__weakref__)"
    ),
    "namedtuple_miss": (
        "from typing import NamedTuple\n"
        "class P(NamedTuple):\n"
        "    x: int\n"
        "    y: str = 'd'\n"
        "print(P.__annotations__, P.__defaults__, P._fields)"
    ),
    "namedtuple_direct_miss": (
        "from typing import NamedTuple\n"
        "class P(NamedTuple):\n"
        "    x: int\n"
        "print(P.__defaults__)"
    ),
    "namedtuple_annot_only": (
        "from typing import NamedTuple\n"
        "class P(NamedTuple):\n"
        "    x: int\n"
        "print(P.__annotations__)"
    ),
}


def parse_fenced(raw):
    m = re.match(r"RC=(-?\d+) PEAK_RSS_KB=(\d+)\n--- stdout\n", raw)
    if not m:
        raise ValueError(f"unparseable fenced output: {raw[:120]!r}")
    rc = int(m.group(1))
    rest = raw[m.end():]
    idx = rest.rfind("--- stderr\n")
    return rc, rest[:idx], rest[idx + len("--- stderr\n"):]


for name, src in CASES.items():
    path = os.path.join(HERE, f"t12ab_{name}.py")
    with open(path, "w") as f:
        f.write(src + "\n")
    o = subprocess.run([ORACLE, path], capture_output=True, text=True, timeout=30)
    cmd = (
        "for v in $(env | grep -o '^APX_CE[A-Z_0-9]*'); do unset $v; done; "
        f"bash {FENCE} {APX} run {path}"
    )
    a = subprocess.run(cmd, shell=True, capture_output=True, text=True, timeout=120)
    rc, out, err = parse_fenced(a.stdout)
    same = (o.stdout, o.stderr, o.returncode) == (out, err, rc)
    print(f"[{'GREEN' if same else 'RED'}] {name}")
    if not same:
        print(f"  oracle err:\n{o.stderr}")
        print(f"  apx err:\n{err}")
    os.remove(path)
