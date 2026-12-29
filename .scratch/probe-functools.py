"""Stdlib differential probe: functools — oracle (3.14) vs antipythony.

Byte-exact stdout+stderr+rc comparison per case, via fence-run.sh.
Pattern: .scratch/probe-enum.py (gh #650/#655 class).
"""
import os
import re
import subprocess

ORACLE = "/opt/homebrew/bin/python3.14"
APX = "/Users/caimlas/git/antipythony/target-r20/release/antipythony"
FENCE = os.path.expanduser("~/.hermes/skills/software-development/antipythany/scripts/fence-run.sh")
HERE = os.path.dirname(os.path.abspath(__file__))

CASES = {
    "fu01_lru_cache_basic": (
        "from functools import lru_cache\n"
        "calls = 0\n"
        "@lru_cache(maxsize=128)\n"
        "def f(x):\n"
        "    global calls; calls += 1\n"
        "    return x * 2\n"
        "print(f(2), f(2), f(3), calls)\n"
        "print(f.cache_info())\n"
    ),
    "fu02_lru_cache_hits_misses": (
        "from functools import lru_cache\n"
        "@lru_cache(maxsize=2)\n"
        "def f(x):\n"
        "    return x\n"
        "f(1); f(2); f(1)  # hit\n"
        "print(f.cache_info().hits, f.cache_info().misses)\n"
        "f(3)  # evicts 2 (LRU)\n"
        "f(2)\n"
        "print(f.cache_info().hits, f.cache_info().misses, f.cache_info().currsize)\n"
    ),
    "fu03_lru_cache_typed": (
        "from functools import lru_cache\n"
        "@lru_cache(maxsize=None, typed=True)\n"
        "def f(x):\n"
        "    return x\n"
        "f(1); f(1.0)\n"
        "print(f.cache_info().misses)  # typed: 1 and 1.0 are distinct\n"
        "@lru_cache(maxsize=None, typed=False)\n"
        "def g(x):\n"
        "    return x\n"
        "g(1); g(1.0)\n"
        "print(g.cache_info().misses)  # untyped: same\n"
    ),
    "fu04_lru_cache_maxsize_none": (
        "from functools import lru_cache\n"
        "@lru_cache(maxsize=None)\n"
        "def f(x):\n"
        "    return x\n"
        "print(f.cache_info().maxsize)\n"
        "f(1); f(2)\n"
        "print(f.cache_info().currsize, f(1), f.cache_info().hits)\n"
    ),
    "fu05_lru_cache_unhashable": (
        "from functools import lru_cache\n"
        "@lru_cache(maxsize=None)\n"
        "def f(x):\n"
        "    return x\n"
        "try:\n"
        "    f([])\n"
        "except TypeError as e:\n"
        "    print('TypeError:', str(e)[:60])\n"
        "print(f.cache_info().misses)\n"
    ),
    "fu06_cache": (
        "from functools import cache\n"
        "calls = 0\n"
        "@cache\n"
        "def fib(n):\n"
        "    global calls; calls += 1\n"
        "    return n if n < 2 else fib(n-1) + fib(n-2)\n"
        "print(fib(10), calls)\n"
        "print(cache.__name__ if hasattr(cache, '__name__') else 'obj')\n"
    ),
    "fu07_partial": (
        "from functools import partial\n"
        "def f(a, b, c=10):\n"
        "    return a + b + c\n"
        "p = partial(f, 1)\n"
        "print(p(2), p(2, 3))\n"
        "print(p.args, p.keywords, p.func is f)\n"
        "q = partial(f, b=5)\n"
        "print(q(1), q(1, c=100))\n"
    ),
    "fu08_partial_attrs": (
        "from functools import partial\n"
        "p = partial(int, base=2)\n"
        "print(p('101'), p.keywords)\n"
        "p2 = partial(p, '11')\n"
        "print(p2(), p2.args, p2.keywords)\n"
        "print(type(p).__name__)\n"
    ),
    "fu09_partialmethod": (
        "from functools import partialmethod\n"
        "class Cell:\n"
        "    def __init__(self):\n"
        "        self._alive = False\n"
        "    @property\n"
        "    def alive(self):\n"
        "        return self._alive\n"
        "    alive_setter = partialmethod(_set_alive_proxy, True) if False else None\n"
        "    def set_state(self, value):\n"
        "        self._alive = value\n"
        "    set_alive = partialmethod(set_state, True)\n"
        "    set_dead = partialmethod(set_state, False)\n"
        "c = Cell()\n"
        "c.set_alive()\n"
        "print(c.alive)\n"
        "c.set_dead()\n"
        "print(c.alive)\n"
    ),
    "fu10_reduce": (
        "from functools import reduce\n"
        "import operator\n"
        "print(reduce(operator.add, [1,2,3,4]))\n"
        "print(reduce(operator.add, [1,2,3,4], 10))\n"
        "print(reduce(lambda a,b: a*b, range(1,6)))\n"
        "try:\n"
        "    reduce(operator.add, [])\n"
        "except TypeError as e:\n"
        "    print('TypeError:', str(e)[:60])\n"
        "print(reduce(operator.add, [], 0))\n"
    ),
    "fu11_wraps_metadata": (
        "from functools import wraps\n"
        "def deco(f):\n"
        "    @wraps(f)\n"
        "    def w(*a, **k):\n"
        "        return f(*a, **k)\n"
        "    return w\n"
        "@deco\n"
        "def greet(name='world'):\n"
        "    '''doc here'''\n"
        "    return name\n"
        "print(greet.__name__, greet.__module__, greet.__qualname__)\n"
        "print(greet.__doc__)\n"
        "print(greet.__wrapped__ is not None)\n"
        "print(greet())\n"
    ),
    "fu12_wraps_assigned": (
        "from functools import WRAPPER_ASSIGNMENTS, wraps\n"
        "print(WRAPPER_ASSIGNMENTS)\n"
        "def deco(f):\n"
        "    def w():\n"
        "        return 1\n"
        "    w.__name__ = 'plain'  # no wraps\n"
        "    return w\n"
        "@deco\n"
        "def f():\n"
        "    pass\n"
        "print(f.__name__)\n"
    ),
    "fu13_singledispatch": (
        "from functools import singledispatch\n"
        "@singledispatch\n"
        "def area(obj):\n"
        "    return 'generic'\n"
        "@area.register(int)\n"
        "def _(obj):\n"
        "    return 'int'\n"
        "@area.register(list)\n"
        "def _(obj):\n"
        "    return 'list'\n"
        "print(area('str'), area(3), area([1]))\n"
        "print(area.registry.keys().__len__() >= 3)\n"
    ),
    "fu14_singledispatch_mro": (
        "from functools import singledispatch\n"
        "@singledispatch\n"
        "def f(obj):\n"
        "    return 'base'\n"
        "class A:\n"
        "    pass\n"
        "class B(A):\n"
        "    pass\n"
        "@f.register(A)\n"
        "def _(obj):\n"
        "    return 'A'\n"
        "print(f(A()), f(B()), f(object()))\n"
        "print(bool(f.dispatch(B) is f.dispatch(A)))\n"
    ),
    "fu15_total_ordering": (
        "from functools import total_ordering\n"
        "@total_ordering\n"
        "class Num:\n"
        "    def __init__(self, v):\n"
        "        self.v = v\n"
        "    def __eq__(self, other):\n"
        "        return self.v == other.v\n"
        "    def __lt__(self, other):\n"
        "        return self.v < other.v\n"
        "print(Num(1) < Num(2), Num(2) > Num(1), Num(1) <= Num(1), Num(1) >= Num(2), Num(1) == Num(1))\n"
    ),
    "fu16_cmp_to_key": (
        "from functools import cmp_to_key\n"
        "def cmp(a, b):\n"
        "    return (a > b) - (a < b)\n"
        "print(sorted([3,1,2], key=cmp_to_key(cmp)))\n"
        "words = ['bb', 'a', 'ccc']\n"
        "print(sorted(words, key=cmp_to_key(lambda x, y: len(x) - len(y))))\n"
        "k = cmp_to_key(cmp)(5)\n"
        "print(k == cmp_to_key(cmp)(5), k < cmp_to_key(cmp)(6))\n"
    ),
    "fu17_cached_property": (
        "from functools import cached_property\n"
        "class Circle:\n"
        "    def __init__(self, r):\n"
        "        self.r = r\n"
        "        self.computations = 0\n"
        "    @cached_property\n"
        "    def area(self):\n"
        "        self.computations += 1\n"
        "        return 3.14159 * self.r ** 2\n"
        "c = Circle(2)\n"
        "print(round(c.area, 4), c.computations)\n"
        "print(round(c.area, 4), c.computations)\n"
        "print('area' in c.__dict__)\n"
    ),
    "fu18_cached_property_delete": (
        "from functools import cached_property\n"
        "class C:\n"
        "    @cached_property\n"
        "    def v(self):\n"
        "        return 42\n"
        "c = C()\n"
        "print(c.v)\n"
        "del c.v\n"
        "print(c.v)\n"
    ),
    "fu19_cache_parameters": (
        "from functools import lru_cache\n"
        "@lru_cache(maxsize=16, typed=True)\n"
        "def f():\n"
        "    return 1\n"
        "print(f.cache_parameters())\n"
    ),
    "fu20_nested_closures_recursion": (
        "from functools import lru_cache\n"
        "@lru_cache(maxsize=None)\n"
        "def fact(n):\n"
        "    return 1 if n <= 1 else n * fact(n-1)\n"
        "print(fact(10))\n"
        "print(fact.cache_info().hits, fact.cache_info().currsize)\n"
        "print(fact.__name__)\n"
    ),
    "fu21_module_surface": (
        "import functools\n"
        "names = {'lru_cache','cache','partial','partialmethod','reduce','wraps',"
        "'singledispatch','total_ordering','cmp_to_key','cached_property'}\n"
        "print(sorted(names - set(dir(functools))))\n"
        "print(functools.reduce is not None)\n"
    ),
    "fu22_partial_error": (
        "from functools import partial\n"
        "def f(a, b):\n"
        "    return a + b\n"
        "p = partial(f, 1)\n"
        "try:\n"
        "    p()\n"
        "except TypeError as e:\n"
        "    print('TypeError:', str(e)[:80])\n"
    ),
    "fu23_singledispatch_register_type": (
        "from functools import singledispatch\n"
        "@singledispatch\n"
        "def f(x):\n"
        "    return 'default'\n"
        "@f.register(str)\n"
        "def _(x):\n"
        "    return 'str:' + x\n"
        "print(f('abc'), f(1), f(1.5))\n"
        "print(sorted(str(k) for k in f.registry))\n"
    ),
    "fu24_lru_cache_method": (
        "from functools import lru_cache\n"
        "class Spam:\n"
        "    @lru_cache(maxsize=None)  # type: ignore\n"
        "    def method(self, x):\n"
        "        return x * 2\n"
        "s = Spam()\n"
        "print(s.method(3), s.method(3))\n"
        "print(Spam.method.cache_info().hits)\n"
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
        raise ValueError(f"no stderr marker in fenced output: {raw[-120:]!r}")
    return rc, rest[:idx], rest[idx + len("--- stderr\n"):]


def scrub_env(cmd):
    return (
        "for v in $(env | grep -o '^APX_CE[A-Z_0-9]*'); do unset $v; done; "
        + cmd
    )


def run_case(case_name, src):
    path = os.path.join(HERE, f"{case_name}.py")
    with open(path, "w") as f:
        f.write(src)

    o = subprocess.run([ORACLE, path], capture_output=True, text=True, timeout=30)
    oracle = (o.stdout, o.stderr, o.returncode)

    cmd = scrub_env(f"bash {FENCE} {APX} run {path}")
    a = subprocess.run(cmd, shell=True, capture_output=True, text=True, timeout=600)
    rc, out, err = parse_fenced(a.stdout)
    apx = (out, err, rc)
    return oracle, apx


def byte_diff(a, b):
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
    ver = subprocess.run([ORACLE, "--version"], capture_output=True, text=True)
    print(f"ORACLE: {(ver.stdout + ver.stderr).strip()}")
    print(f"APX: {APX}")
    print()

    results = []
    greens = reds = 0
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
            print(f"  ORACLE stderr: {oracle[1][-500:]!r}")
            print(f"  APX    stderr: {apx[1][-500:]!r}")
            print(f"  DIFF: {d}")


if __name__ == "__main__":
    main()
