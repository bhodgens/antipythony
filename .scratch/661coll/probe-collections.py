"""Stdlib differential probe: collections — oracle (3.14) vs antipythony.

Byte-exact stdout+stderr+rc comparison per case, via fence-run.sh.
Pattern: .scratch/probe-collections.py (gh #650/#655/#658/#659 class).
COPIED for the fix/661-collections lane with APX pointed at THIS lane's
binary (/Volumes/tmp/apwt/661coll/target-release/antipythony).
"""
import os
import re
import subprocess

ORACLE = "/opt/homebrew/bin/python3.14"
APX = "/Volumes/tmp/apwt/661coll/target-release/antipythony"
FENCE = os.path.expanduser(
    "~/.hermes/skills/software-development/antipythany/scripts/fence-run.sh"
)
HERE = os.path.dirname(os.path.abspath(__file__))

CASES = {
    "co01_counter_init": (
        "from collections import Counter\n"
        "print(Counter('abracadabra'))\n"
        "print(Counter([1,1,2,3,3,3]))\n"
        "print(Counter())\n"
        "print(Counter({'a': 2, 'b': 1}))\n"
    ),
    "co02_counter_most_common": (
        "from collections import Counter\n"
        "c = Counter('abracadabra')\n"
        "print(c.most_common(3))\n"
        "print(c.most_common())\n"
        "print(Counter().most_common(5))\n"
    ),
    "co03_counter_update": (
        "from collections import Counter\n"
        "c = Counter('abc')\n"
        "c.update('bcd')\n"
        "print(c)\n"
        "c.update({'a': -2})\n"
        "print(c)\n"
        "c.update([1, 2])\n"
        "print(c)\n"
    ),
    "co04_counter_arithmetic": (
        "from collections import Counter\n"
        "a = Counter('aabbcc')\n"
        "b = Counter('abb')\n"
        "print(a + b)\n"
        "print(a - b)\n"
        "print(a & b)\n"
        "print(a | b)\n"
    ),
    "co05_counter_unary_neg": (
        "from collections import Counter\n"
        "c = Counter({'a': 2, 'b': -1, 'c': 0})\n"
        "print(+c)\n"
        "print(-c)\n"
        "print(c)\n"
    ),
    "co06_counter_zero_count_keys": (
        "from collections import Counter\n"
        "c = Counter({'a': 1})\n"
        "c['zz'] = 0\n"
        "print(c)\n"
        "del c['zz']\n"
        "print('zz' in c)\n"
        "c['qq']\n"
        "print('qq' in c)\n"
    ),
    "co07_counter_total_elements": (
        "from collections import Counter\n"
        "c = Counter('aabbcc')\n"
        "print(c.total())\n"
        "print(list(c.elements()))\n"
        "print(Counter().total())\n"
    ),
    "co08_defaultdict_missing": (
        "from collections import defaultdict\n"
        "d = defaultdict(list)\n"
        "d['x'].append(1)\n"
        "print(d)\n"
        "d['x'].append(2)\n"
        "print(d)\n"
        "print(d['nope'])\n"
    ),
    "co09_defaultdict_int_setdefault": (
        "from collections import defaultdict\n"
        "d = defaultdict(int)\n"
        "d['a'] += 1\n"
        "print(d)\n"
        "v = d.setdefault('a', 99)\n"
        "print(v, d)\n"
        "w = d.setdefault('b', 7)\n"
        "print(w, d)\n"
    ),
    "co10_defaultdict_factory": (
        "from collections import defaultdict\n"
        "d = defaultdict(lambda: 'D')\n"
        "print(d['k'])\n"
        "print(d.default_factory)\n"
        "e = defaultdict(None)\n"
        "try:\n"
        "    e['x']\n"
        "except KeyError as ex:\n"
        "    print('KeyError:', ex)\n"
    ),
    "co11_defaultdict_repr_after_access": (
        "from collections import defaultdict\n"
        "d = defaultdict(list)\n"
        "print(d)\n"
        "d['a']\n"
        "print(d)\n"
        "print(d.__class__.__name__)\n"
    ),
    "co12_deque_basic": (
        "from collections import deque\n"
        "d = deque([1, 2, 3])\n"
        "d.append(4)\n"
        "print(d)\n"
        "d.appendleft(0)\n"
        "print(d)\n"
        "print(d.popleft(), d.pop())\n"
        "print(d)\n"
    ),
    "co13_deque_rotate": (
        "from collections import deque\n"
        "d = deque([1, 2, 3, 4, 5])\n"
        "d.rotate(2)\n"
        "print(d)\n"
        "d.rotate(-3)\n"
        "print(d)\n"
        "d.rotate(0)\n"
        "print(d)\n"
    ),
    "co14_deque_maxlen": (
        "from collections import deque\n"
        "d = deque([1, 2], maxlen=3)\n"
        "print(d, d.maxlen)\n"
        "d.extend([3, 4])\n"
        "print(d)\n"
        "d.appendleft(9)\n"
        "print(d)\n"
        "e = deque(maxlen=2)\n"
        "e += 'ab'\n"
        "print(e)\n"
    ),
    "co15_deque_extend_index": (
        "from collections import deque\n"
        "d = deque('abc')\n"
        "d.extend('de')\n"
        "d.extendleft('fg')\n"
        "print(d)\n"
        "print(d[0], d[-1], d[2])\n"
        "d[0] = 'X'\n"
        "print(d)\n"
        "try:\n"
        "    d[99]\n"
        "except IndexError as e:\n"
        "    print('IndexError:', e)\n"
    ),
    "co16_deque_remove_reverse": (
        "from collections import deque\n"
        "d = deque([1, 2, 3, 2])\n"
        "d.remove(2)\n"
        "print(d)\n"
        "d.reverse()\n"
        "print(d)\n"
        "d.clear()\n"
        "print(d)\n"
        "try:\n"
        "    d.pop()\n"
        "except IndexError as e:\n"
        "    print('IndexError:', e)\n"
    ),
    "co17_ordereddict_move_to_end": (
        "from collections import OrderedDict\n"
        "od = OrderedDict([('a', 1), ('b', 2), ('c', 3)])\n"
        "od.move_to_end('b')\n"
        "print(list(od.items()))\n"
        "od.move_to_end('a', last=False)\n"
        "print(list(od.items()))\n"
        "try:\n"
        "    od.move_to_end('zz')\n"
        "except KeyError as e:\n"
        "    print('KeyError:', e)\n"
    ),
    "co18_ordereddict_equality_reorder": (
        "from collections import OrderedDict\n"
        "a = OrderedDict([('a', 1), ('b', 2)])\n"
        "b = OrderedDict([('b', 2), ('a', 1)])\n"
        "print(a == b)\n"
        "print(a == {'a': 1, 'b': 2})\n"
        "d = {'a': 1, 'b': 2}\n"
        "print(OrderedDict(d) == d)\n"
    ),
    "co19_ordereddict_popitem_lastfirst": (
        "from collections import OrderedDict\n"
        "od = OrderedDict([('a', 1), ('b', 2), ('c', 3)])\n"
        "print(od.popitem())\n"
        "print(od.popitem(last=False))\n"
        "print(od)\n"
        "try:\n"
        "    od.popitem()\n"
        "    od.popitem()\n"
        "except KeyError as e:\n"
        "    print('KeyError:', e)\n"
    ),
    "co20_namedtuple_fields_asdict": (
        "from collections import namedtuple\n"
        "P = namedtuple('P', ['x', 'y'])\n"
        "p = P(1, 2)\n"
        "print(p.x, p.y)\n"
        "print(P._fields)\n"
        "print(p._asdict())\n"
        "print(p._replace(y=9))\n"
    ),
    "co21_namedtuple_make_defaults": (
        "from collections import namedtuple\n"
        "P = namedtuple('P', 'x y', defaults=[5])\n"
        "print(P(1))\n"
        "print(P._make([3, 4]))\n"
        "try:\n"
        "    P._make([1])\n"
        "except TypeError as e:\n"
        "    print('TypeError:', e)\n"
    ),
    "co22_namedtuple_rename_badfield": (
        "from collections import namedtuple\n"
        "Q = namedtuple('Q', 'x x y', rename=True)\n"
        "print(Q._fields)\n"
        "try:\n"
        "    namedtuple('R', '1 2')\n"
        "except ValueError as e:\n"
        "    print('ValueError:', e)\n"
    ),
    "co23_chainmap": (
        "from collections import ChainMap\n"
        "a = {'x': 1, 'y': 2}\n"
        "b = {'y': 3, 'z': 4}\n"
        "cm = ChainMap(a, b)\n"
        "print(cm['x'], cm['y'], cm['z'])\n"
        "print(cm.maps)\n"
        "cm['y'] = 99\n"
        "print(a)\n"
        "print(cm.parents)\n"
        "print(cm.new_child({'w': 0})['w'])\n"
    ),
    "co24_collections_module_surface": (
        "import collections\n"
        "import collections.abc\n"
        "print(collections.__name__)\n"
        "need = {'Counter','defaultdict','deque','OrderedDict','namedtuple','ChainMap'}\n"
        "print(sorted(need - set(dir(collections))))\n"
        "print('Iterable' in dir(collections.abc))\n"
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
