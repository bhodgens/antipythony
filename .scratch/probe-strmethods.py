"""Stdlib differential probe: str methods — oracle (3.14) vs antipythony.

Byte-exact stdout+stderr+rc comparison per case, via fence-run.sh.
Pattern: .scratch/probe-collections.py (gh #650/#655 class).
"""
import os
import re
import subprocess

ORACLE = "/opt/homebrew/bin/python3.14"
APX = "/Users/caimlas/git/antipythony/target-r20/release/antipythony"
FENCE = os.path.expanduser("~/.hermes/skills/software-development/antipythany/scripts/fence-run.sh")
HERE = os.path.dirname(os.path.abspath(__file__))

CASES = {
    "st01_case_ops": (
        "print('hello WORLD'.upper())\n"
        "print('Hello World'.lower())\n"
        "print('hello world'.title())\n"
        "print('hello wORLD'.capitalize())\n"
        "print('Hello World'.casefold())\n"
        "print('AbCdEf'.swapcase())\n"
        "print(''.upper(), ''.casefold())\n"
    ),
    "st02_case_unicode": (
        "print('straße'.upper())\n"
        "print('STRASSE'.casefold())\n"
        "print('İstanbul'.lower())\n"
        "print('ﬁ'.upper())\n"
        "print('xyz90'.title())\n"
        "print(\"don't do that\".title())\n"
    ),
    "st03_strip": (
        "print('  hi  '.strip())\n"
        "print('xxhixx'.strip('x'))\n"
        "print('  hi  '.lstrip(), '  hi  '.rstrip())\n"
        "print('xyabcxy'.lstrip('xy'), 'xyabcxy'.rstrip('yx'))\n"
        "print('\\t\\n hi \\n\\t'.strip())\n"
        "print(''.strip(), 'aaa'.strip('a'))\n"
    ),
    "st04_split": (
        "print('a,b,c'.split(','))\n"
        "print('a,b,c'.split(',', 1))\n"
        "print('  a  b  '.split())\n"
        "print(''.split(','), ''.split())\n"
        "print('aXXbXXc'.split('XX'))\n"
        "print('a,b,,c'.split(','))\n"
        "print(',a,'.split(','))\n"
    ),
    "st05_rsplit": (
        "print('a,b,c'.rsplit(','))\n"
        "print('a,b,c'.rsplit(',', 1))\n"
        "print('  a  b  '.rsplit())\n"
        "print('aXXbXXc'.rsplit('XX', 1))\n"
        "print(''.rsplit(','))\n"
    ),
    "st06_splitlines": (
        "print('a\\nb\\rc\\r\\nd'.splitlines())\n"
        "print('a\\nb'.splitlines(True))\n"
        "print('a\\nb'.splitlines(keepends=True))\n"
        "print('no newline'.splitlines())\n"
        "print(''.splitlines())\n"
        "print('trailing\\n'.splitlines())\n"
    ),
    "st07_join_replace": (
        "print(','.join(['a', 'b', 'c']))\n"
        "print('-'.join(()), '-'.join(['solo']))\n"
        "print('abab'.replace('ab', 'xy'))\n"
        "print('aaaa'.replace('aa', 'b', 1))\n"
        "print('abc'.replace('z', 'q'))\n"
        "print('abc'.replace('', '-'))\n"
    ),
    "st08_find_rfind": (
        "print('hello world'.find('o'))\n"
        "print('hello world'.rfind('o'))\n"
        "print('hello'.find('z'), 'hello'.rfind('z'))\n"
        "print('aaa'.find('a', 1), 'aaa'.find('a', 1, 2))\n"
        "print('hello'.find(''))\n"
    ),
    "st09_index_rindex": (
        "print('hello'.index('l'))\n"
        "print('hello'.rindex('l'))\n"
        "try:\n"
        "    'hello'.index('z')\n"
        "except ValueError as e:\n"
        "    print('ValueError:', e)\n"
        "try:\n"
        "    'hello'.rindex('z')\n"
        "except ValueError as e:\n"
        "    print('ValueError:', e)\n"
    ),
    "st10_count_startsend": (
        "print('banana'.count('an'))\n"
        "print('banana'.count('a', 2), 'banana'.count('a', 2, 4))\n"
        "print('hello'.startswith('he'), 'hello'.startswith('lo'))\n"
        "print('hello'.endswith('lo'), ('hello'.startswith(('x', 'he'))))\n"
        "print('hello'.endswith(('z', 'lo')))\n"
        "print('hello'.startswith('e', 1))\n"
    ),
    "st11_align_zfill": (
        "print('hi'.center(10))\n"
        "print('hi'.center(10, '*'))\n"
        "print('hi'.center(3, '*'))\n"
        "print('a'.ljust(5, '-'), 'a'.rjust(5, '-'))\n"
        "print('42'.zfill(5), '-42'.zfill(5), 'a1'.zfill(3))\n"
        "print('hi'.center(2), 'toolong'.ljust(3))\n"
    ),
    "st12_format_basic": (
        "print('{} and {}'.format('a', 'b'))\n"
        "print('{1}{0}{1}'.format('x', 'y'))\n"
        "print('{name}={val}'.format(name='n', val=1))\n"
        "print('{:5}|{:<5}|{:>5}|{:^5}|'.format(1, 2, 3, 4))\n"
        "print('{:.2f}'.format(3.14159))\n"
        "print('{:05.1f}'.format(3.14159))\n"
        "print('{{literal}}'.format())\n"
    ),
    "st13_fstring_basic": (
        "x = 42\n"
        "print(f'x={x}')\n"
        "print(f'{x:06b}')\n"
        "name = 'w'\n"
        "print(f'hello {name}!')\n"
        "print(f'{3.14159:.3f}')\n"
        "print(f'{x=}')\n"
    ),
    "st14_encode_decode": (
        "print('héllo'.encode('utf-8'))\n"
        "print(b'caf\\xc3\\xa9'.decode('utf-8'))\n"
        "try:\n"
        "    b'\\xff'.decode('utf-8')\n"
        "except UnicodeDecodeError as e:\n"
        "    print('UnicodeDecodeError:', e)\n"
        "print('€'.encode('utf-16'))\n"
        "print(b'\\xff'.decode('utf-8', 'replace'))\n"
        "print('a\\xc3\\xa9'.encode('ascii', 'backslashreplace'))\n"
    ),
    "st15_is_methods": (
        "print('abc'.isalpha(), 'ab1'.isalpha(), ''.isalpha())\n"
        "print('123'.isdigit(), '12.3'.isdigit(), ''.isdigit())\n"
        "print('   '.isspace(), 'x y'.isspace())\n"
        "print('abc123'.isalnum(), 'a b'.isalnum())\n"
        "print('ABC'.isupper(), 'abc'.islower(), 'Title'.istitle())\n"
        "print('²'.isdigit(), '①'.isdigit())\n"
    ),
    "st16_slice_edges": (
        "s = 'abcdef'\n"
        "print(s[::2], s[::-1], s[-2:])\n"
        "print(s[1:4], s[-4:-1], s[100:])\n"
        "print(s[5:1:-1], s[-1:-7:-2])\n"
        "print(s[::0] if False else 'skip-zero-step')\n"
        "try:\n"
        "    s[10]\n"
        "except IndexError as e:\n"
        "    print('IndexError:', e)\n"
    ),
    "st17_iter_misc": (
        "print(len('héllo'), 'é' in 'héllo')\n"
        "print(sorted(set('abca')))\n"
        "print(list('abc'), tuple('ab'))\n"
        "print('a'.join('xyz'))\n"
        "print(min('bca'), max('bca'))\n"
    ),
    "st18_partition_methods": (
        "print('a=b'.partition('='))\n"
        "print('a=b=c'.partition('='))\n"
        "print('nope'.partition('='))\n"
        "print('a=b=c'.rpartition('='))\n"
        "print('nope'.rpartition('='))\n"
    ),
    "st19_format_map_dyn": (
        "print('{a}-{b}'.format_map({'a': 1, 'b': 2}))\n"
        "print('{0}{1}{0}'.format('a', 'b'))\n"
        "print('{:+d}'.format(5), '{:+d}'.format(-5))\n"
        "print('{:#o} {:#x} {:#b}'.format(8, 255, 5))\n"
        "print('{:,}'.format(1234567))\n"
        "print('{:%}'.format(0.25))\n"
    ),
    "st20_edge_nul_unicode": (
        "print('a\\x00b'.upper())\n"
        "print(len('a\\x00b'), 'a\\x00b'.find('b'))\n"
        "print(''.encode('utf-8'))\n"
        "print('日本語'.count('本'))\n"
        "print('مثال'.upper())\n"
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
