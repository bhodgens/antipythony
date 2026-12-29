"""Stdlib differential probe: itertools — oracle (3.14) vs antipythony.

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
    "it01_chain": (
        "from itertools import chain\n"
        "print(list(chain([1,2],[3],[4,5])))\n"
        "print(list(chain('ab','cd')))\n"
        "print(list(chain()))\n"
    ),
    "it02_chain_from_iterable": (
        "from itertools import chain\n"
        "print(list(chain.from_iterable([[1,2],[3],(4,5)])))\n"
        "print(list(chain.from_iterable([])))\n"
        "print(list(chain.from_iterable('abc')))\n"
    ),
    "it03_islice_basic": (
        "from itertools import islice, count\n"
        "print(list(islice(range(10), 3)))\n"
        "print(list(islice(range(10), 2, 6)))\n"
        "print(list(islice(range(10), 1, 8, 2)))\n"
    ),
    "it04_islice_infinite": (
        "from itertools import islice, count, cycle\n"
        "print(list(islice(count(10), 5)))\n"
        "print(list(islice(cycle('ab'), 6)))\n"
        "print(list(islice(count(), 0, 10, 3)))\n"
    ),
    "it05_islice_edge": (
        "from itertools import islice\n"
        "print(list(islice(range(3), 0, 100)))\n"
        "print(list(islice(range(3), 5, 2)))\n"
        "try:\n"
        "    list(islice(range(3), -1))\n"
        "except ValueError as e:\n"
        "    print('ValueError:', e)\n"
    ),
    "it06_count": (
        "from itertools import count\n"
        "print(list(zip(count(), 'abcdef')))\n"
        "c = count(5, 3)\n"
        "print(next(c), next(c), next(c))\n"
        "print(next(count(2.5, 0.5)))\n"
    ),
    "it07_cycle": (
        "from itertools import cycle, islice\n"
        "print(list(islice(cycle('ABCD'), 7)))\n"
        "c = cycle([1])\n"
        "print([next(c) for _ in range(3)])\n"
        "print(list(islice(cycle([]), 2)))\n"
    ),
    "it08_repeat": (
        "from itertools import repeat\n"
        "print(list(repeat('x', 3)))\n"
        "print(list(repeat(9, 0)))\n"
        "r = repeat([1], 2)\n"
        "a = next(r); a.append(2)\n"
        "print(a, next(r))\n"
    ),
    "it09_combinations": (
        "from itertools import combinations\n"
        "print(list(combinations('ABC', 2)))\n"
        "print(list(combinations([1,2,3,4], 3)))\n"
        "print(list(combinations([], 1)))\n"
        "print(list(combinations([1,2], 0)))\n"
    ),
    "it10_permutations": (
        "from itertools import permutations\n"
        "print(list(permutations('AB')))\n"
        "print(list(permutations([1,2,3], 2)))\n"
        "print(list(permutations([], 0)))\n"
        "print(len(list(permutations(range(5)))))\n"
    ),
    "it11_product": (
        "from itertools import product\n"
        "print(list(product('AB', [1,2])))\n"
        "print(list(product()))\n"
        "print(list(product([1], repeat=2)))\n"
        "print(list(product('ab', repeat=2)))\n"
    ),
    "it12_groupby_basic": (
        "from itertools import groupby\n"
        "data = 'AAABBC'\n"
        "print([(k, list(g)) for k, g in groupby(data)])\n"
        "print([(k, len(list(g))) for k, g in groupby('aabbbcc')])\n"
    ),
    "it13_groupby_key": (
        "from itertools import groupby\n"
        "pts = [(1,10),(1,20),(2,5),(3,7)]\n"
        "print([(k, len(list(g))) for k, g in groupby(pts, key=lambda p: p[0])])\n"
        "print([k for k, _ in groupby([1,1,2,2,3], key=lambda x: x % 2)])\n"
    ),
    "it14_tee": (
        "from itertools import tee\n"
        "a, b = tee([1,2,3])\n"
        "print(list(a), list(b))\n"
        "a, b = tee('xy')\n"
        "print(next(a), next(b), list(a), list(b))\n"
        "print(list(tee([], 2)[0]))\n"
    ),
    "it15_accumulate": (
        "from itertools import accumulate\n"
        "print(list(accumulate([1,2,3,4])))\n"
        "import operator\n"
        "print(list(accumulate([1,2,3,4], operator.mul)))\n"
        "print(list(accumulate([1,2,3], initial=10)))\n"
        "print(list(accumulate([])))\n"
    ),
    "it16_zip_longest": (
        "from itertools import zip_longest\n"
        "print(list(zip_longest('AB', [1,2,3])))\n"
        "print(list(zip_longest('AB', [1], fillvalue=0)))\n"
        "print(list(zip_longest()))\n"
    ),
    "it17_starmap": (
        "from itertools import starmap\n"
        "print(list(starmap(pow, [(2,3),(3,2),(10,2)])))\n"
        "print(list(starmap(lambda a,b: a+b, [(1,2)])))\n"
        "print(list(starmap(max, [[1,5],[2,3]])))\n"
    ),
    "it18_filterfalse": (
        "from itertools import filterfalse\n"
        "print(list(filterfalse(lambda x: x % 2, range(6))))\n"
        "print(list(filterfalse(None, [0,1,0,2])))\n"
        "print(list(filterfalse(bool, [])))\n"
    ),
    "it19_compress": (
        "from itertools import compress\n"
        "print(list(compress('ABCDEF', [1,0,1,0,1,1])))\n"
        "print(list(compress('ABC', [True, False, True])))\n"
        "print(list(compress('ABC', [])))\n"
    ),
    "it20_pairwise": (
        "from itertools import pairwise\n"
        "print(list(pairwise('ABCDE')))\n"
        "print(list(pairwise([1])))\n"
        "print(list(pairwise([])))\n"
    ),
    "it21_batched": (
        "from itertools import batched\n"
        "print(list(batched('ABCDEFG', 3)))\n"
        "print(list(batched([1,2,3,4], 2)))\n"
        "try:\n"
        "    list(batched('AB', 0))\n"
        "except ValueError as e:\n"
        "    print('ValueError:', e)\n"
    ),
    "it22_batched_strict": (
        "from itertools import batched\n"
        "print(list(batched('ABCDEF', 4)))\n"
        "print(list(batched([1,2,3], 2, strict=True)))\n"
        "try:\n"
        "    list(batched([1,2,3], 2, strict=True))\n"
        "except ValueError as e:\n"
        "    print('ValueError:', e)\n"
    ),
    "it23_iterator_protocol": (
        "from itertools import count\n"
        "c = count()\n"
        "print(iter(c) is c)\n"
        "from itertools import repeat\n"
        "try:\n"
        "    next(repeat('x'))  # ok, infinite\n"
        "except StopIteration:\n"
        "    pass\n"
        "r = repeat('x', 1)\n"
        "next(r)\n"
        "try:\n"
        "    next(r)\n"
        "except StopIteration as e:\n"
        "    print('StopIteration', repr(e.value) if hasattr(e, 'value') else 'no value')\n"
    ),
    "it24_module_surface": (
        "import itertools\n"
        "print(itertools.__name__)\n"
        "names = {'chain','islice','count','cycle','repeat','combinations',"
        "'permutations','product','groupby','tee','accumulate','zip_longest',"
        "'starmap','filterfalse','compress','pairwise','batched'}\n"
        "print(sorted(names - set(dir(itertools))))\n"
        "print(itertools.repeat.__name__ if hasattr(itertools.repeat, '__name__') else type(itertools.repeat))\n"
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
