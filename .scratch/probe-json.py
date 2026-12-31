"""Stdlib differential probe: json — oracle (3.14) vs antipythony.

Byte-exact stdout+stderr+rc comparison per case, via fence-run.sh.
Pattern: .scratch/probe-itertools.py (gh #650/#655/#658/#659 class).
"""
import os
import re
import subprocess

ORACLE = "/opt/homebrew/bin/python3.14"
APX = "/Users/caimlas/git/antipythony/target-r20/release/antipythony"
FENCE = os.path.expanduser("~/.hermes/skills/software-development/antipythany/scripts/fence-run.sh")
HERE = os.path.dirname(os.path.abspath(__file__))

CASES = {
    "js01_roundtrip_nested": (
        "import json\n"
        "v = {'a': [1, 2, {'b': None, 'c': True}], 'd': False}\n"
        "s = json.dumps(v)\n"
        "print(s)\n"
        "print(json.loads(s) == v)\n"
    ),
    "js02_roundtrip_unicode": (
        "import json\n"
        "v = {'k': 'caf\\u00e9 \\u4e2d\\u6587 \\U0001f600'}\n"
        "s = json.dumps(v)\n"
        "print(s)\n"
        "print(json.loads(s) == v)\n"
    ),
    "js03_roundtrip_escapes": (
        "import json\n"
        "v = {'s': 'tab\\there\\nnew\\x00null\"quote\\\\back'}\n"
        "s = json.dumps(v)\n"
        "print(s)\n"
        "print(json.loads(s) == v)\n"
    ),
    "js04_indent": (
        "import json\n"
        "print(json.dumps({'a': [1, 2], 'b': {'c': 1}}, indent=2))\n"
        "print(json.dumps([1, {'x': 'y'}], indent=4))\n"
        "print(json.dumps({'a': 1}, indent=None))\n"
    ),
    "js05_sort_keys": (
        "import json\n"
        "print(json.dumps({'b': 1, 'a': 2, 'c': 3}, sort_keys=True))\n"
        "print(json.dumps({'b': 1, 'a': 2}, sort_keys=False))\n"
        "print(json.dumps({10: 'x', 2: 'y'}, sort_keys=True))\n"
    ),
    "js06_separators": (
        "import json\n"
        "print(json.dumps({'a': [1, 2]}, separators=(',', ':')))\n"
        "print(json.dumps({'a': [1, 2]}, separators=(' | ', ' = ')))\n"
        "print(json.dumps([1, 2], separators=(',', '')))\n"
    ),
    "js07_default_hook": (
        "import json\n"
        "from decimal import Decimal\n"
        "class P:\n"
        "    def __init__(self, x): self.x = x\n"
        "def df(o):\n"
        "    if isinstance(o, P): return {'x': o.x}\n"
        "    if isinstance(o, Decimal): return str(o)\n"
        "    raise TypeError('bad')\n"
        "print(json.dumps({'p': P(7), 'd': Decimal('1.5')}, default=df))\n"
        "try:\n"
        "    json.dumps(object())\n"
        "except TypeError as e:\n"
        "    print('TypeError:', e)\n"
    ),
    "js08_object_hook": (
        "import json\n"
        "def hook(d):\n"
        "    return {k: v * 2 for k, v in d.items()}\n"
        "print(json.loads('{\"a\": 1, \"b\": {\"c\": 2}}', object_hook=hook))\n"
    ),
    "js09_parse_float_int": (
        "import json\n"
        "from decimal import Decimal\n"
        "print(json.loads('[1.5, 2.0]', parse_float=Decimal))\n"
        "print(json.loads('{\"n\": 100000000000000000000}', parse_int=str))\n"
        "print(json.loads('[1.5]', parse_float=lambda s: s + '!'))\n"
    ),
    "js10_ensure_ascii": (
        "import json\n"
        "print(json.dumps('caf\\u00e9'))\n"
        "print(json.dumps('caf\\u00e9', ensure_ascii=False))\n"
        "print(json.dumps({'\\u4e2d': 1}, ensure_ascii=False))\n"
    ),
    "js11_floats_inf_nan": (
        "import json\n"
        "print(json.dumps([float('inf'), float('-inf'), float('nan')]))\n"
        "print(json.loads('[Infinity, -Infinity, NaN]'))\n"
        "try:\n"
        "    json.dumps(float('inf'), allow_nan=False)\n"
        "except ValueError as e:\n"
        "    print('ValueError:', e)\n"
    ),
    "js12_arrays_edge": (
        "import json\n"
        "print(json.dumps([]))\n"
        "print(json.loads('[]'))\n"
        "print(json.dumps([[], [[]], [[1]]]))\n"
        "print(json.loads('[[[\"x\"]]]'))\n"
        "print(json.loads(' [ 1 , 2 ] '))\n"
    ),
    "js13_int_keys_coerced": (
        "import json\n"
        "print(json.dumps({1: 'a', 2: 'b'}))\n"
        "print(json.dumps({True: 't', False: 'f'}))\n"
        "print(json.dumps({None: 'n'}))\n"
        "try:\n"
        "    json.dumps({1.5: 'x'})\n"
        "except TypeError as e:\n"
        "    print('TypeError:', e)\n"
    ),
    "js14_decoder_direct": (
        "import json\n"
        "d = json.JSONDecoder()\n"
        "print(d.decode('{\"a\": [1, 2.5, null, true]}'))\n"
        "print(d.decode('   {}  '))\n"
        "try:\n"
        "    d.decode('nope')\n"
        "except json.JSONDecodeError as e:\n"
        "    print('JSONDecodeError:', e)\n"
    ),
    "js15_encoder_direct": (
        "import json\n"
        "e = json.JSONEncoder(sort_keys=True)\n"
        "print(e.encode({'b': 1, 'a': [2]}))\n"
        "print(list(e.iterencode({'k': [1, 2]})))\n"
        "print(e.encode('str'))\n"
    ),
    "js16_decode_errors_pos": (
        "import json\n"
        "for bad in ['{\"a\":}', '[1,]', '{\"a\" 1}', 'tru', '{a: 1}', \"{'a': 1}\"]:\n"
        "    try:\n"
        "        json.loads(bad)\n"
        "        print('NO ERROR:', bad)\n"
        "    except json.JSONDecodeError as e:\n"
        "        print(f'{e.__class__.__name__}: {e}')\n"
    ),
    "js17_scalar_values": (
        "import json\n"
        "for s in ['1', '-1', '1.5', '\"s\"', 'true', 'false', 'null']:\n"
        "    print(repr(json.loads(s)))\n"
        "for v in [1, -1, 1.5, 's', True, False, None]:\n"
        "    print(json.dumps(v))\n"
    ),
    "js18_big_small_ints": (
        "import json\n"
        "big = 123456789012345678901234567890\n"
        "print(json.dumps(big))\n"
        "print(json.loads(json.dumps(big)) == big)\n"
        "print(json.dumps([0, -0, 10 ** 30]))\n"
        "print(json.loads('0'))\n"
        "print(json.loads('-0'))\n"
    ),
    "js19_duplicate_keys": (
        "import json\n"
        "print(json.loads('{\"a\": 1, \"a\": 2}'))\n"
        "print(json.loads('{\"1\": 1, \"1\": 2}'))\n"
    ),
    "js20_dump_to_file_like": (
        "import json, io\n"
        "buf = io.StringIO()\n"
        "json.dump({'a': [1]}, buf)\n"
        "print(buf.getvalue())\n"
        "buf.seek(0)\n"
        "print(json.load(buf))\n"
    ),
    "js21_dumpfile_sort_indent": (
        "import json, io\n"
        "buf = io.StringIO()\n"
        "json.dump({'b': 1, 'a': 2}, buf, sort_keys=True, indent=2)\n"
        "print(buf.getvalue())\n"
    ),
    "js22_deep_nesting": (
        "import json\n"
        "v = x = {}\n"
        "for i in range(50):\n"
        "    x['n'] = {}\n"
        "    x = x['n']\n"
        "s = json.dumps(v)\n"
        "print(len(s))\n"
        "print(json.loads(s) == v)\n"
    ),
    "js23_string_edge_chars": (
        "import json\n"
        "print(json.dumps('\\/'))\n"
        "print(json.dumps('\\u2028\\u2029'))\n"
        "print(json.dumps('\\u2028\\u2029', ensure_ascii=False))\n"
        "print(json.loads('\"\\\\u0041\"'))\n"
        "print(json.loads('\"\\\\/\"'))\n"
        "try:\n"
        "    json.loads('\"\\\\u00\"')\n"
        "except json.JSONDecodeError as e:\n"
        "    print('JSONDecodeError:', e)\n"
    ),
    "js24_json_module_surface": (
        "import json\n"
        "print(json.__name__)\n"
        "need = {'dumps','loads','dump','load','JSONEncoder','JSONDecoder'}\n"
        "print(sorted(need - set(dir(json))))\n"
        "print(json.JSONDecodeError.__mro__[1].__name__)\n"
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
