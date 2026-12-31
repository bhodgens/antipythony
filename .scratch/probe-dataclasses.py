import sys
import os
import subprocess
import re

ORACLE = "/opt/homebrew/bin/python3.14"
APX = "/Users/caimlas/git/antipythony/target-r20/release/antipythony"
FENCE = os.path.expanduser("~/.hermes/skills/software-development/antipythany/scripts/fence-run.sh")
HERE = os.path.dirname(os.path.abspath(__file__))

CASES = {
    "c01_basic_repr": "from dataclasses import dataclass\n@dataclass\nclass P:\n    x: int\n    y: str\np = P(1, 'a')\nprint(p, repr(p), p.x, p.y)",
    "c02_default_values": "from dataclasses import dataclass\n@dataclass\nclass P:\n    x: int = 5\n    y: str = 'hi'\nprint(P(), P(2), P(y='b'))",
    "c03_frozen_basic": "from dataclasses import dataclass\n@dataclass(frozen=True)\nclass P:\n    x: int\np = P(3)\nprint(p.x, p)",
    "c04_frozen_mutation_error": "from dataclasses import dataclass\n@dataclass(frozen=True)\nclass P:\n    x: int\np = P(1)\ntry:\n    p.x = 2\nexcept Exception as e:\n    print(type(e).__name__, e)",
    "c05_default_factory_list": "from dataclasses import dataclass, field\n@dataclass\nclass P:\n    items: list = field(default_factory=list)\na = P()\na.items.append(1)\nb = P()\nprint(a.items, b.items)",
    "c06_default_factory_dict": "from dataclasses import dataclass, field\n@dataclass\nclass P:\n    d: dict = field(default_factory=dict)\np = P()\np.d['k'] = 'v'\nprint(p.d, P().d)",
    "c07_post_init": "from dataclasses import dataclass\n@dataclass\nclass P:\n    x: int\n    y: int\n    total: int = 0\n    def __post_init__(self):\n        self.total = self.x + self.y\nprint(P(2, 3))",
    "c08_initvar": "from dataclasses import dataclass, InitVar, field\n@dataclass\nclass P:\n    x: int\n    y: InitVar[int]\n    z: int = field(init=False)\n    def __post_init__(self, y):\n        self.z = x_ if False else self.x + y\nprint(P(1, 2))",
    "c09_initvar_frozen": "from dataclasses import dataclass, InitVar, field\n@dataclass(frozen=True)\nclass P:\n    x: int\n    y: InitVar[int]\n    z: int = field(init=False)\n    def __post_init__(self, y):\n        object.__setattr__(self, 'z', self.x * y)\nprint(P(3, 4))",
    "c10_eq_flag": "from dataclasses import dataclass\n@dataclass\nclass A:\n    x: int\n@dataclass(eq=False)\nclass B:\n    x: int\na1, a2 = A(1), A(1)\nb1, b2 = B(1), B(1)\nprint(a1 == a2, b1 == b2, b1 is b2, a1 == A(2))",
    "c11_order_flag": "from dataclasses import dataclass\n@dataclass(order=True)\nclass P:\n    x: int\n    y: str\na, b = P(1, 'a'), P(2, 'b')\nprint(a < b, b < a, a <= a, b >= b)",
    "c12_order_sort_key": "from dataclasses import dataclass, field\n@dataclass(order=True)\nclass P:\n    sort_index: int = field(init=False, repr=False)\n    name: str = 'x'\n    def __post_init__(self):\n        self.sort_index = len(self.name)\nprint(sorted([P('bb'), P('a'), P('ccc')], key=lambda p: p.sort_index))",
    "c13_slots_basic": "from dataclasses import dataclass\n@dataclass(slots=True)\nclass P:\n    x: int\np = P(1)\nprint(p, p.x, hasattr(p, '__dict__'), P.__slots__)",
    "c14_slots_attrerror": "from dataclasses import dataclass\n@dataclass(slots=True)\nclass P:\n    x: int\np = P(1)\ntry:\n    p.nope = 2\nexcept AttributeError as e:\n    print('AttributeError:', e)\nelse:\n    print('no error')",
    "c15_kw_only": "from dataclasses import dataclass\n@dataclass(kw_only=True)\nclass P:\n    a: int\n    b: str = 'z'\nprint(P(a=1, b='q'), P(a=2))\ntry:\n    P(1)\nexcept TypeError as e:\n    print('TypeError:', e)",
    "c16_replace": "from dataclasses import dataclass, replace\n@dataclass(frozen=True)\nclass P:\n    x: int\n    y: str = 'def'\nprint(replace(P(1), x=5), replace(P(1, 'q'), y='z'), P(1))",
    "c17_asdict_astuple": "from dataclasses import dataclass, asdict, astuple\n@dataclass\nclass Inner:\n    v: int\n@dataclass\nclass P:\n    i: Inner\n    tags: list\np = P(Inner(7), ['a', 'b'])\nprint(asdict(p), astuple(p))",
    "c18_asdict_deepcopy": "from dataclasses import dataclass, asdict\n@dataclass\nclass P:\n    tags: list\np = P([1, 2])\nd = asdict(p)\nd['tags'].append(3)\nprint(p.tags, d['tags'])",
    "c19_inheritance": "from dataclasses import dataclass\n@dataclass\nclass Base:\n    x: int = 1\n    y: str = 'b'\n@dataclass\nclass Child(Base):\n    z: float = 2.0\nprint(Child(), Child(9), Child(9, 's', 1.5))",
    "c20_inheritance_mro_repr": "from dataclasses import dataclass\n@dataclass\nclass Base:\n    x: int\n@dataclass\nclass Child(Base):\n    y: int\nc = Child(1, 2)\nprint(c, isinstance(c, Base), Child.__mro__[:3])",
    "c21_field_metadata": "from dataclasses import dataclass, field, fields\n@dataclass\nclass P:\n    x: int = field(metadata={'unit': 'm', 'min': 0})\n    y: str = field(default='n/a', metadata={'k': 'v'})\nf = fields(P)[0]\nprint(f.metadata['unit'], f.metadata, P(3).x, P(3).y)",
    "c22_repr_false": "from dataclasses import dataclass, field\n@dataclass\nclass P:\n    visible: int\n    hidden: str = field(default='secret', repr=False)\nprint(P(1), P(1).hidden)",
    "c23_fields_fn": "from dataclasses import dataclass, fields\n@dataclass\nclass P:\n    x: int\n    y: str = 's'\nfs = fields(P)\nprint(len(fs), [(f.name, f.type, f.default) for f in fs], fs[1].default)",
    "c24_make_dataclass": "from dataclasses import make_dataclass, field\nP = make_dataclass('P', [('x', int), ('y', str, field(default='z'))])\nprint(P(1), P(1).y, P.__name__)",
    "c25_classvar": "from dataclasses import dataclass, field\nfrom typing import ClassVar\n@dataclass\nclass P:\n    x: int\n    count: ClassVar[int] = 0\n    reg: int = field(default=0)\nprint(P(1), P.count, 'count' in [f.name for f in __import__('dataclasses').fields(P)])",
    "c26_default_vs_factory": "from dataclasses import dataclass, field\n@dataclass\nclass P:\n    mutable_ok: list = field(default_factory=list)\n    plain: tuple = ()\nprint(P(), P([1]), P(plain=(2,)), P().mutable_ok is not P().mutable_ok)",
    "c27_nested_repr": "from dataclasses import dataclass\n@dataclass\nclass Inner:\n    v: int\n@dataclass\nclass Outer:\n    inner: Inner\n    label: str\nprint(Outer(Inner(42), 'L'), repr(Outer(Inner(0), 'x')))",
    "c28_eq_hash": "from dataclasses import dataclass\n@dataclass(frozen=True, eq=True)\nclass F:\n    x: int\ns = {F(1), F(1), F(2)}\nprint(len(s), F(1) == F(1), hash(F(1)) == hash(F(1)))",
}


def parse_fenced(raw):
    """Split fence-run.sh output into (rc, stdout, stderr)."""
    m = re.match(r"RC=(-?\d+) PEAK_RSS_KB=(\d+)\n--- stdout\n", raw)
    if not m:
        raise ValueError(f"unparseable fenced output: {raw[:120]!r}")
    rc = int(m.group(1))
    rest = raw[m.end():]
    idx = rest.rfind("--- stderr\n")
    if idx < 0:
        raise ValueError(f"no stderr marker in fenced output: {raw[-120:]!r}")
    out = rest[:idx]
    err = rest[idx + len("--- stderr\n"):]
    return rc, out, err


def scrub_env(cmd):
    return (
        "for v in $(env | grep -o '^APX_CE[A-Z_0-9]*'); do unset $v; done; "
        + cmd
    )


def run_case(case_name, src):
    path = os.path.join(HERE, f"{case_name}.py")
    with open(path, "w") as f:
        f.write(src + "\n")

    o = subprocess.run([ORACLE, path], capture_output=True, text=True, timeout=30)
    oracle = (o.stdout, o.stderr, o.returncode)

    cmd = scrub_env(f"bash {FENCE} {APX} run {path}")
    a = subprocess.run(cmd, shell=True, capture_output=True, text=True, timeout=120)
    rc, out, err = parse_fenced(a.stdout)
    apx = (out, err, rc)

    os.remove(path)
    return oracle, apx


def byte_diff(a, b):
    """Return a short byte-level description of the first divergence."""
    if a == b:
        return None
    for label, (x, y) in (("stdout", (a[0], b[0])), ("stderr", (a[1], b[1]))):
        if x != y:
            i = 0
            minlen = min(len(x), len(y))
            while i < minlen and x[i] == y[i]:
                i += 1
            ctx = 40
            return (
                f"{label} diverges at byte {i}: "
                f"oracle={x[max(0,i-ctx):i+ctx]!r} "
                f"apx={y[max(0,i-ctx):i+ctx]!r}"
            )
    if a[2] != b[2]:
        return f"rc differs: oracle={a[2]} apx={b[2]}"
    return "unknown diff"


def main():
    print(f"ORACLE: {subprocess.run([ORACLE, '--version'], capture_output=True, text=True).stdout.strip()}")
    print(f"APX: {APX}")
    print()

    results = []
    greens, reds = 0, 0
    for name, src in CASES.items():
        oracle, apx = run_case(name, src)
        verdict = "GREEN" if oracle == apx else "RED"
        if verdict == "GREEN":
            greens += 1
        else:
            reds += 1
        d = byte_diff(oracle, apx)
        print(f"[{verdict}] {name}")
        if d:
            print(f"    {d}")
        results.append((name, verdict, oracle, apx, d))

    print()
    print(f"TOTAL: {len(CASES)} cases | GREEN {greens} | RED {reds}")
    print()
    print("=== RED CASE DETAIL ===")
    for name, verdict, oracle, apx, d in results:
        if verdict == "RED":
            print(f"--- {name}")
            print(f"  ORACLE stdout: {oracle[0]!r} rc={oracle[2]}")
            print(f"  APX    stdout: {apx[0]!r} rc={apx[2]}")
            print(f"  ORACLE stderr: {oracle[1][-400:]!r}")
            print(f"  APX    stderr: {apx[1][-400:]!r}")
            print(f"  DIFF: {d}")


if __name__ == "__main__":
    main()
