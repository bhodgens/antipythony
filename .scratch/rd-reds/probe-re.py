"""Stdlib differential probe: re — oracle (3.14) vs antipythony.

Byte-exact stdout+stderr+rc comparison per case, via fence-run.sh.
Pattern: .scratch/probe-collections.py (gh #650/#655/#658/#659 class).
"""
import os
import re
import subprocess

ORACLE = "/opt/homebrew/bin/python3.14"
APX = "/Volumes/tmp/aptarget/rd-reds/release/antipythony"
FENCE = os.path.expanduser("~/.hermes/skills/software-development/antipythany/scripts/fence-run.sh")
HERE = "/Users/caimlas/git/antipythony/.scratch/rd-reds"

CASES = {
    "re01_literal_match_search": (
        "import re\n"
        "print(re.match('abc', 'abcdef'))\n"
        "print(re.search('bcd', 'abcdef') if hasattr(re, 'Pattern') or True else '')\n"
        "m = re.search('bcd', 'abcdef')\n"
        "print(m.group(0))\n"
        "print(m.start(), m.end(), m.span())\n"
        "print(re.match('bcd', 'abcdef'))\n"
        "print(re.fullmatch('abc', 'abcdef'))\n"
    ),
    "re02_match_none_group_fail": (
        "import re\n"
        "m = re.match('xyz', 'abc')\n"
        "print(m)\n"
        "try:\n"
        "    re.search('a', 'bbb').group()\n"
        "except AttributeError as e:\n"
        "    print('AttributeError:', e)\n"
    ),
    "re03_charclass": (
        "import re\n"
        "print(re.findall('[a-c]+', 'abcdcba'))\n"
        "print(re.findall(r'\\d+', 'a1b22c333'))\n"
        "print(re.findall(r'\\w+', 'hello world foo_bar'))\n"
        "print(re.findall(r'\\s', 'a b\\tc'))\n"
        "print(re.findall(r'[^ab]+', 'abcabd'))\n"
    ),
    "re04_anchors": (
        "import re\n"
        "print(re.findall(r'^\\w+', 'one two\\nthree four'))\n"
        "print(re.findall(r'\\w+$', 'one two\\nthree four'))\n"
        "print(re.search(r'\\Aab', 'abab').group())\n"
        "print(re.findall(r'\\bcat\\b', 'cat catalog concat cat.'))\n"
        "print(re.search(r'a\\Z', 'xxa') is not None)\n"
    ),
    "re05_groups_basic": (
        "import re\n"
        "m = re.search(r'(\\d+)-(\\d+)', 'range 10-20 end')\n"
        "print(m.group(0))\n"
        "print(m.group(1), m.group(2))\n"
        "print(m.groups())\n"
        "print(m.span(1))\n"
        "print(m.start(2), m.end(2))\n"
    ),
    "re06_named_groups": (
        "import re\n"
        "m = re.search(r'(?P<year>\\d{4})-(?P<month>\\d{2})', 'on 2024-07 ok')\n"
        "print(m.group('year'), m.group('month'))\n"
        "print(m.groupdict())\n"
        "print(m['year'])\n"
        "print(re.findall(r'(?P<x>\\d)', 'a1b2'))\n"
    ),
    "re07_backrefs": (
        "import re\n"
        "print(re.findall(r'(\\w)\\1', 'aabbbc a bb'))\n"
        "m = re.search(r'(?P<w>ab)\\1', 'abab')\n"
        "print(m.group(0))\n"
        "print(re.search(r'(a)(b)\\2\\1', 'abba').group())\n"
        "print(re.search(r'(a)(b)\\2\\1', 'abab'))\n"
    ),
    "re08_alternation": (
        "import re\n"
        "print(re.findall('cat|dog', 'cat dog bird catfish dogged'))\n"
        "m = re.search('(cat|dog)s?', 'cats')\n"
        "print(m.group(0), m.group(1))\n"
        "print(re.findall('(a|b)+', 'abab'))\n"
    ),
    "re09_quantifiers_greedy_lazy": (
        "import re\n"
        "print(re.search('a+', 'caaat').group())\n"
        "print(re.search('a+?', 'caaat').group())\n"
        "print(re.findall('<.+>', '<a><b>'))\n"
        "print(re.findall('<.+?>', '<a><b>'))\n"
        "print(re.search('a{2,3}', 'aaaa').group())\n"
        "print(re.search('a{2,3}?', 'aaaa').group())\n"
        "print(re.search(r'\\d{3}', 'ab1234cd').group())\n"
        "print(re.search('colou?r', 'color colour').group(0))\n"
    ),
    "re10_lookahead": (
        "import re\n"
        "print(re.findall(r'\\w+(?=\\s)', 'one two three'))\n"
        "print(re.search(r'foo(?=bar)', 'foobar').group())\n"
        "print(re.search(r'foo(?!bar)', 'foobaz') is not None)\n"
        "print(re.search(r'foo(?!bar)', 'foobar'))\n"
    ),
    "re11_lookbehind": (
        "import re\n"
        "print(re.findall(r'(?<=-)\\d+', 'x-1 y-22 z 333'))\n"
        "print(re.search(r'(?<=ab)c', 'abc').group())\n"
        "print(re.search(r'(?<!ab)c', 'xxc').group())\n"
        "print(re.search(r'(?<=ab)c', 'xxc'))\n"
    ),
    "re12_flags_i": (
        "import re\n"
        "print(re.search('hello', 'say HELLO there', re.I).group())\n"
        "print(re.search('hello', 'say HELLO there'))\n"
        "print(re.findall(r'(?i)abc', 'ABC abc Abc'))\n"
    ),
    "re13_flags_m": (
        "import re\n"
        "print(re.findall(r'^\\w+', 'one two\\nthree four', re.M))\n"
        "print(re.findall(r'\\w+$', 'one two\\nthree four', re.M))\n"
        "print(re.findall(r'(?m)^b', 'a\\nb\\nc'))\n"
    ),
    "re14_flags_s": (
        "import re\n"
        "print(re.search('a.b', 'a\\nb'))\n"
        "print(re.search('a.b', 'a\\nb', re.S).group())\n"
        "print(re.findall(r'(?s)a.c', 'a\\nbc'))\n"
    ),
    "re15_flags_x": (
        "import re\n"
        "pat = re.compile(r'''\n"
        "    \\d+   # the number part\n"
        "    -     # dash\n"
        "    \\w+   # word part\n"
        "''', re.X)\n"
        "print(pat.search('code 42-x end').group())\n"
    ),
    "re16_escaped_metachars": (
        "import re\n"
        "print(re.findall(r'\\.', 'a.b.c'))\n"
        "print(re.findall(r'\\+\\*\\?', 'a+*?b'))\n"
        "print(re.findall(r'[\\[\\]]', 'x[1] y[2]'))\n"
        "print(re.findall(r'\\\\', r'a\\b'))\n"
        "print(re.search(r'\\$\\d+', 'price $99').group())\n"
    ),
    "re17_dot_meta": (
        "import re\n"
        "print(re.findall('a.c', 'abc a c axc'))\n"
        "print(re.findall('a\\.c', 'abc a.c'))\n"
    ),
    "re18_compile_reuse": (
        "import re\n"
        "pat = re.compile(r'\\d+')\n"
        "print(type(pat).__name__)\n"
        "print(pat.findall('a1 b22 c333'))\n"
        "print(pat.search('no digits'))\n"
        "print(pat.match('99 bottles').group())\n"
        "print(pat.flags, re.UNICODE)\n"
    ),
    "re19_split": (
        "import re\n"
        "print(re.split(r'\\s+', 'a b  c   d'))\n"
        "print(re.split(',', 'a,b,,c'))\n"
        "print(re.split(r'(\\d)', 'a1b2c'))\n"
        "print(re.split(r'x*', 'abc'))\n"
        "print(re.split(r'\\s+', '  lead trail  '))\n"
    ),
    "re20_sub": (
        "import re\n"
        "print(re.sub(r'\\d+', 'N', 'a1 b22 c333'))\n"
        "print(re.sub(r'(\\w+)@(\\w+)', r'\\2@\\1', 'user@host'))\n"
        "print(re.sub('x*', '-', 'abc'))\n"
        "print(re.sub(r'(a)(b)', r'\\2\\1', 'ab ab'))\n"
    ),
    "re21_subn_count": (
        "import re\n"
        "print(re.subn(r'\\d+', 'N', 'a1 b22 c333'))\n"
        "print(re.subn(r'\\d+', 'N', 'a1 b22', count=1))\n"
        "print(re.subn('q', 'Q', 'abc'))\n"
    ),
    "re22_sub_named_repl": (
        "import re\n"
        "print(re.sub(r'(?P<y>\\d{4})-(?P<m>\\d{2})', r'\\g<m>/\\g<y>', '2024-07'))\n"
        "print(re.sub(r'(\\d)', r'\\1\\1', '123'))\n"
    ),
    "re23_finditer_spans": (
        "import re\n"
        "for m in re.finditer(r'\\d+', 'a1 b22 c333'):\n"
        "    print(m.group(), m.span(), m.start())\n"
        "print(len(list(re.finditer('z', 'abc'))))\n"
    ),
    "re24_match_object_surface": (
        "import re\n"
        "m = re.match(r'(?P<a>\\d+)-(?P<b>\\d+)?', '12-')\n"
        "print(m.group())\n"
        "print(m.group(0, 1))\n"
        "print(m.groups())\n"
        "print(m.groups('D'))\n"
        "print(m.groupdict())\n"
        "print(m.groupdict('D'))\n"
        "print(m.start(), m.end(), m.span())\n"
        "print(m.lastindex)\n"
        "print(m.lastgroup)\n"
        "print(m.re.pattern)\n"
        "print(m.string)\n"
        "print(m.expand(r'\\1/\\2'))\n"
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
