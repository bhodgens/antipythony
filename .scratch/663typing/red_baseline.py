"""gh #663 RED-set baseline probe: t06/t07/t08/t12/t20/t26, byte-compare vs oracle."""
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
    "t06_typevar_bound": (
        "from typing import TypeVar\n"
        "T = TypeVar('T', bound=int)\n"
        "print(T, T.__bound__, T.__constraints__)"
    ),
    "t07_typevar_constraints": (
        "from typing import TypeVar\n"
        "T = TypeVar('T', int, str)\n"
        "print(T, T.__bound__, T.__constraints__, str(T))"
    ),
    "t08_generic_class": (
        "from typing import Generic, TypeVar\n"
        "T = TypeVar('T')\n"
        "class Box(Generic[T]):\n"
        "    def __init__(self, v):\n"
        "        self.v = v\n"
        "b = Box[int](3)\n"
        "print(b.v, Box[int], b.__orig_class__)"
    ),
    "t12_namedtuple_fields": (
        "from typing import NamedTuple\n"
        "class P(NamedTuple):\n"
        "    x: int\n"
        "    y: str = 'd'\n"
        "print(P.__annotations__, P.__defaults__, P._fields)"
    ),
    "t20_type_class_getitem": (
        "from typing import Type\n"
        "print(Type[int], type[Type[int]])"
    ),
    "t26_callable_param_spec": (
        "from typing import Callable, ParamSpec\n"
        "P = ParamSpec('P')\n"
        "print(P, Callable[..., int], Callable[P, int])"
    ),
}


def parse_fenced(raw):
    m = re.match(r"RC=(-?\d+) PEAK_RSS_KB=(\d+)\n--- stdout\n", raw)
    if not m:
        raise ValueError(f"unparseable fenced output: {raw[:120]!r}")
    rc = int(m.group(1))
    rest = raw[m.end():]
    idx = rest.rfind("--- stderr\n")
    if idx < 0:
        raise ValueError(f"no stderr marker: {raw[-120:]!r}")
    return rc, rest[:idx], rest[idx + len("--- stderr\n"):]


def main():
    greens, reds = [], []
    for name, src in CASES.items():
        path = os.path.join(HERE, f"red_{name}.py")
        with open(path, "w") as f:
            f.write(src + "\n")
        o = subprocess.run([ORACLE, path], capture_output=True, text=True, timeout=30)
        cmd = (
            "for v in $(env | grep -o '^APX_CE[A-Z_0-9]*'); do unset $v; done; "
            f"bash {FENCE} {APX} run {path}"
        )
        a = subprocess.run(cmd, shell=True, capture_output=True, text=True, timeout=120)
        rc, out, err = parse_fenced(a.stdout)
        os.remove(path)
        oracle = (o.stdout, o.stderr, o.returncode)
        apx = (out, err, rc)
        verdict = "GREEN" if oracle == apx else "RED"
        (greens if verdict == "GREEN" else reds).append(name)
        print(f"[{verdict}] {name}")
        if verdict == "RED":
            print(f"    oracle: rc={oracle[2]} out={oracle[0]!r} err={oracle[1][-200:]!r}")
            print(f"    apx:    rc={apx[2]} out={apx[0]!r} err={apx[1][-200:]!r}")
    print(f"\nTOTAL {len(CASES)} | GREEN {len(greens)} | RED {len(reds)}: {reds}")


if __name__ == "__main__":
    main()
