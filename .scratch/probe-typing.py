import sys
import os
import subprocess
import re

ORACLE = "/opt/homebrew/bin/python3.14"
APX = "/Users/caimlas/git/antipythony/target-r20/release/antipythony"
FENCE = os.path.expanduser("~/.hermes/skills/software-development/antipythany/scripts/fence-run.sh")
HERE = os.path.dirname(os.path.abspath(__file__))

CASES = {
    "t01_list_bare": "from typing import List\nprint(List, List[int])",
    "t02_dict_optional_bare": "from typing import Dict, Optional\nprint(Dict, Optional[int])",
    "t03_union_basic": "from typing import Union\nu = Union[int, str]\nprint(u, int in u.__args__ or str in u.__args__)",
    "t04_union_or_syntax": "from typing import Union\nu = int | str | None\nprint(u, repr(u))",
    "t05_any_callable": "from typing import Any, Callable\nprint(Any, Callable, Callable[[int], str])",
    "t06_typevar_bound": "from typing import TypeVar\nT = TypeVar('T', bound=int)\nprint(T, T.__bound__, T.__constraints__)",
    "t07_typevar_constraints": "from typing import TypeVar\nT = TypeVar('T', int, str)\nprint(T, T.__bound__, T.__constraints__, str(T))",
    "t08_generic_class": "from typing import Generic, TypeVar\nT = TypeVar('T')\nclass Box(Generic[T]):\n    def __init__(self, v):\n        self.v = v\nb = Box[int](3)\nprint(b.v, Box[int], b.__orig_class__)",
    "t09_generic_subclass": "from typing import Generic, TypeVar\nT = TypeVar('T')\nclass Base(Generic[T]):\n    pass\nclass Child(Base[str]):\n    pass\nprint(Child.__orig_bases__, Base[str], issubclass(Child, Base))",
    "t10_protocol_runtime_checkable": "from typing import Protocol, runtime_checkable\n@runtime_checkable\nclass HasName(Protocol):\n    name: str\nclass P:\n    name = 'x'\nprint(isinstance(P(), HasName), not isinstance(42, HasName))",
    "t11_protocol_nonruntime": "from typing import Protocol\nclass P1(Protocol):\n    def m(self): ...\nclass R:\n    def m(self): ...\ntry:\n    isinstance(R(), P1)\nexcept TypeError as e:\n    print('TypeError:', e)",
    "t12_namedtuple_fields": "from typing import NamedTuple\nclass P(NamedTuple):\n    x: int\n    y: str = 'd'\nprint(P.__annotations__, P.__defaults__, P._fields)",
    "t13_namedtuple_instance": "from typing import NamedTuple\nclass P(NamedTuple):\n    x: int\n    y: str\np = P(1, 'a')\nprint(p, p.x, p.y, p._asdict(), P(1, 'a') == P(1, 'a'))",
    "t14_newtype": "from typing import NewType\nUserId = NewType('UserId', int)\nprint(UserId, UserId(5), UserId(5) + 1, UserId.__supertype__)",
    "t15_classvar_final": "from typing import ClassVar, Final\nprint(ClassVar, Final, ClassVar[int], Final[str])",
    "t16_annotated_basic": "from typing import Annotated\nA = Annotated[int, 'meta']\nprint(A, A.__metadata__, A.__origin__)",
    "t17_get_type_hints": "from typing import get_type_hints\ndef f(x: int, y: str = 'a') -> bool: ...\nprint(get_type_hints(f))",
    "t18_get_type_hints_annotated": "from typing import get_type_hints, Annotated\nclass C:\n    a: Annotated[int, 'm']\n    b: str = 'x'\nprint(get_type_hints(C), get_type_hints(C, include_extras=True))",
    "t19_get_origin_args": "from typing import get_origin, get_args, List, Dict, Union\nprint(get_origin(List[int]), get_args(List[int]), get_origin(Dict[str, int]), get_args(Dict[str, int]))\nprint(get_origin(Union[int, str]), get_args(Union[int, str]), get_origin(int), get_args(List))",
    "t20_type_class_getitem": "from typing import Type\nprint(Type[int], type[Type[int]])",
    "t21_list_param_repr": "from typing import List, Optional\nprint(repr(List[int]), repr(Optional[int]), str(Optional[int]))",
    "t22_tuple_literal": "from typing import Tuple\nprint(Tuple, Tuple[int, str], Tuple[int, ...])",
    "t23_sequence_mapping": "from typing import Sequence, Mapping, Iterable\nprint(Sequence[int], Mapping[str, int], Iterable[float])",
    "t24_typevar_generic_method": "from typing import Generic, TypeVar\nT = TypeVar('T')\nclass G(Generic[T]):\n    def first(self, items): ...\nprint(G[int].__origin__ is G, G[int], G.__parameters__)",
    "t25_optional_none_sugar": "from typing import Optional, Union\nprint(Optional[int] == Union[int, None], Union[int, None], Optional[int] is Union[int, None])",
    "t26_callable_param_spec": "from typing import Callable, ParamSpec\nP = ParamSpec('P')\nprint(P, Callable[..., int], Callable[P, int])",
    "t27_type_alias": "from typing import TypeAlias\nVector: TypeAlias = list[float]\nprint(Vector, Vector[0]) if False else print(Vector)",
    "t28_hash_eq_aliases": "from typing import List, Dict\nprint(List[int] == List[int], List[int] is List[int], hash(List[int]) == hash(List[int]), Dict[str, int] == Dict[str, int], hash(Dict[str, int]) == hash(Dict[str, int]))",
}

TYPING_CASES = {k: v for k, v in CASES.items()}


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
