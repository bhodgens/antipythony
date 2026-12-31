import sys
import os
import subprocess
import re

ORACLE = "/opt/homebrew/bin/python3.14"
APX = "/Users/caimlas/git/antipythony/target-r20/release/antipythony"
FENCE = os.path.expanduser("~/.hermes/skills/software-development/antipythany/scripts/fence-run.sh")
HERE = os.path.dirname(os.path.abspath(__file__))

CASES = {
    "c01_auto_range": "from enum import Enum, auto\nclass C(Enum):\n    A = auto()\n    B = auto()\n    C = auto()\nprint([m.value for m in C])",
    "c02_auto_callable": "from enum import Enum, auto\nclass C(Enum):\n    @staticmethod\n    def _generate_next_value_(name, start, count, last):\n        return name.upper()\n    A = auto()\n    B = auto()\nprint(C.A.value, C.B.value)",
    "c03_str_enum": "from enum import StrEnum\nclass E(StrEnum):\n    A = 'apple'\n    B = 'banana'\nprint(E.A, E.B.value, f\"{E.A}/{E.B}\")",
    "c04_int_enum_ops": "from enum import IntEnum\nclass E(IntEnum):\n    A = 1\n    B = 2\nprint(E.A + E.B, E.A == 1, E.A < E.B, int(E.B))",
    "c05_flag_basic": "from enum import Flag, auto\nclass P(Flag):\n    R = auto()\n    W = auto()\n    X = auto()\ncombo = P.R | P.W\nprint(combo, combo.name, P.X in combo, (~P.R).name)",
    "c06_intflag": "from enum import IntFlag\nclass P(IntFlag):\n    R = 4\n    W = 2\n    X = 1\ncombo = P.R | P.W\nprint(combo, combo.name, int(combo), combo & P.W)",
    "c07_flag_boundary": "from enum import FlagBoundary, IntFlag\nclass P(IntFlag, boundary=FlagBoundary.CONFORM):\n    A = 4\n    B = 1\nprint(P(5), P(3), P(8))",
    "c08_flag_strict_invert": "from enum import FlagBoundary, IntFlag\nclass P(IntFlag, boundary=FlagBoundary.KEEP):\n    A = 8\n    B = 1\nprint(P(9), (P.A | P.B).name, repr(P(3)))",
    "c09_lookup_by_value": "from enum import Enum\nclass E(Enum):\n    A = 1\n    B = 'two'\nprint(E(1), E('two').name, E['B'].value, E(99) if False else 'skip')",
    "c10_dunder_members": "from enum import Enum\nclass E(Enum):\n    A = 1\n    B = 2\nprint(list(E.__members__), E.__members__['A'] is E.A, len(E), list(iter(E)))",
    "c11_member_lookup": "from enum import Enum\nclass E(Enum):\n    A = 1\nprint(E.A.name, E.A.value, E.A is E['A'], E(1) is E.A, repr(E.A))",
    "c12_duplicates_alias": "from enum import Enum\nclass E(Enum):\n    A = 1\n    B = 1\nprint(E.A is E.B, E.B.name, E(1).name, len(E), len(E.__members__))",
    "c13_unique_rejects_dupes": "from enum import Enum, unique\ntry:\n    @unique\n    class E(Enum):\n        A = 1\n        B = 1\nexcept ValueError as e:\n    print('ValueError:', e)\nelse:\n    print('no error')",
    "c14_str_enum_intlike": "from enum import StrEnum\nclass E(StrEnum):\n    ONE = '1'\nprint(E.ONE == '1', str(E.ONE), E.ONE + '!')",
    "c15_repr_str": "from enum import Enum\nclass Color(Enum):\n    RED = 1\nprint(repr(Color.RED), str(Color.RED), format(Color.RED))",
    "c16_missing_override": "from enum import Enum\nclass E(Enum):\n    A = 1\n    @classmethod\n    def _missing_(cls, value):\n        return cls.A\nprint(E(999))",
    "c17_base_class_meta": "from enum import Enum, EnumMeta, EnumType\nclass E(Enum):\n    A = 1\nprint(type(E).__name__, issubclass(E, Enum), isinstance(E.A, E), E.__name__)",
    "c18_reuse_value_no_alias": "from enum import Enum\nclass E(Enum):\n    A = 1\n    B = 2\n    A2 = 1\nprint(E.A2.name, E(1).name, list(E.__members__))",
    "c19_flag_zero_member": "from enum import Flag, auto\nclass P(Flag):\n    NONE = 0\n    R = auto()\nprint(P.NONE, repr(P.NONE), bool(P.NONE), (P.R | 0).name)",
    "c20_flag_iter": "from enum import Flag, auto\nclass P(Flag):\n    A = auto()\n    B = auto()\n    C = auto()\nprint(list(P), list(P.A | P.C))",
    "c21_property_descriptors": "from enum import Enum\nclass E(Enum):\n    A = 1\n    @property\n    def desc(self):\n        return f\"member:{self.name}\"\nprint(E.A.desc, E['A'].desc)",
    "c22_mixin_hierarchy": "from enum import Enum\nclass Base(Enum):\n    pass\nclass E(Base):\n    A = 1\nprint(E.A, issubclass(E, Base), isinstance(E.A, Base), Base.__members__)",
    "c23_value_errors": "from enum import Enum\nclass E(Enum):\n    A = 1\nfor expr in (\"E(99)\", \"E['Z']\", \"E.Z\"):\n    try:\n        eval(expr)\n    except (KeyError, ValueError, AttributeError) as e:\n        print(type(e).__name__, str(e)[:60])",
    "c24_intflag_repr_str": "from enum import IntFlag, IntEnum\nclass P(IntFlag):\n    A = 1\n    B = 2\nclass I(IntEnum):\n    X = 7\nprint(repr(P.A), str(P.B), repr(I.X), str(I.X))",
    "c25_verify_decorators": "from enum import Enum, verify, UNIQUE, CONTINUOUS, NAMED_FLAGS\ntry:\n    @verify(UNIQUE)\n    class E(Enum):\n        A = 1\n        B = 2\n    print('UNIQUE ok', E.A.value)\n    @verify(CONTINUOUS)\n    class F(Enum):\n        A = 1\n        B = 2\n    print('CONTINUOUS ok')\n    @verify(NAMED_FLAGS)\n    class G(Enum):\n        A = 1\n        B = 2\n    print('NAMED_FLAGS ok')\nexcept ValueError as e:\n    print('ValueError:', e)",
    "c26_member_vs_nonmember": "from enum import Enum, member, nonmember\nclass E(Enum):\n    A = 1\n    B = member(2)\n    NOT_A = nonmember(3)\nprint(list(E.__members__), E.B.value, E.NOT_A)",
    "c27_enum_dict_order": "from enum import Enum\nclass E(Enum):\n    Z = 26\n    A = 1\n    M = 13\nprint([m.name for m in E], list(E.__members__))",
    "c28_global_enum_repr": "from enum import Enum, global_enum, global_flag_repr\nclass Color(Enum):\n    RED = 1\nprint(Color.RED)",
}


def parse_fenced(raw):
    """Split fence-run.sh output into (rc, stdout, stderr).

    Fenced format:
      RC=<rc> PEAK_RSS_KB=<kb>
      --- stdout
      <stdout bytes>
      --- stderr
      <stderr bytes>
    """
    m = re.match(r"RC=(-?\d+) PEAK_RSS_KB=(\d+)\n--- stdout\n", raw)
    if not m:
        raise ValueError(f"unparseable fenced output: {raw[:120]!r}")
    rc = int(m.group(1))
    # fence emits: header + cat(stdout) + echo("--- stderr") + cat(stderr)
    # i.e. rest = OUT + "--- stderr\n" + ERR  (no separator newline; the
    # only \n before the marker belongs to OUT when OUT ends with one).
    rest = raw[m.end():]
    idx = rest.rfind("--- stderr\n")
    if idx < 0:
        raise ValueError(f"no stderr marker in fenced output: {raw[-120:]!r}")
    out = rest[:idx]
    err = rest[idx + len("--- stderr\n"):]
    return rc, out, err


def scrub_env(cmd):
    # scrub APX_CE_* face-gate env vars before every run (per skill discipline)
    return (
        "for v in $(env | grep -o '^APX_CE[A-Z_0-9]*'); do unset $v; done; "
        + cmd
    )


def run_case(case_name, src):
    path = os.path.join(HERE, f"{case_name}.py")
    with open(path, "w") as f:
        f.write(src + "\n")

    # Oracle
    o = subprocess.run([ORACLE, path], capture_output=True, text=True, timeout=30)
    oracle = (o.stdout, o.stderr, o.returncode)

    # antipythony via fence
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
    # byte-wise diff of the relevant stream pair
    for label, (x, y) in (("stdout", (a[0], b[0])), ("stderr", (a[1], b[1]))):
        if x != y:
            # find first differing byte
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
