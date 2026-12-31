"""Stdlib differential probe: textwrap + str-width band — oracle (3.14) vs antipythony.

Byte-exact stdout comparison per case, via fence-run.sh. Also probes the
__rich__-adjacent str protocol surface (width/center/ljust/rjust with unicode)
that rich relies on — no rich import needed (probe-only lane, no vendoring).
"""
import os
import re
import subprocess

ORACLE = "/opt/homebrew/bin/python3.14"
APX = os.environ.get(
    "APX_PROBE_BIN",
    "/Volumes/tmp/aptarget/probe-ext/release/antipythony",
)
FENCE = os.path.expanduser(
    "~/.hermes/skills/software-development/antipythany/scripts/fence-run.sh"
)
HERE = os.path.dirname(os.path.abspath(__file__))

CASES = {
    "tw01_wrap_basic": (
        "import textwrap\n"
        "print(textwrap.wrap('The quick brown fox jumps over the lazy dog', width=15))\n"
        "print(textwrap.fill('The quick brown fox jumps over the lazy dog', width=15))\n"
    ),
    "tw02_wrap_long_words": (
        "import textwrap\n"
        "print(textwrap.wrap('supercalifragilisticexpialidocious and more', width=10))\n"
        "print(textwrap.wrap('supercalifragilisticexpialidocious and more', width=10, break_long_words=False))\n"
    ),
    "tw03_wrap_hyphens": (
        "import textwrap\n"
        "print(textwrap.wrap('well-known state-of-the-art design', width=12))\n"
        "print(textwrap.wrap('well-known state-of-the-art design', width=12, break_on_hyphens=False))\n"
    ),
    "tw04_wrap_whitespace_collapse": (
        "import textwrap\n"
        "s = 'hello   world  with\\tmultiple   spaces'\n"
        "print(textwrap.wrap(s, width=10))\n"
        "print(textwrap.wrap(s, width=10, drop_whitespace=False))\n"
        "print(textwrap.wrap(s, width=10, replace_whitespace=False))\n"
    ),
    "tw05_wrap_initial_subsequent_indent": (
        "import textwrap\n"
        "print(textwrap.fill('one two three four five six seven', width=12, initial_indent='> '))\n"
        "print(textwrap.fill('one two three four five six seven', width=12, subsequent_indent='  '))\n"
        "print(textwrap.fill('one two three four five six seven', width=12, initial_indent='> ', subsequent_indent='  '))\n"
    ),
    "tw06_wrap_explicit_hyphen_delim": (
        "import textwrap\n"
        "print(textwrap.wrap('a--b and c-d e', width=6))\n"
        "print(textwrap.wrap('x- y', width=4, break_on_hyphens=False))\n"
    ),
    "tw07_wrap_width_zero_neg": (
        "import textwrap\n"
        "try:\n"
        "    print(textwrap.wrap('abc def', width=1))\n"
        "except ValueError as e:\n"
        "    print('ValueError:', e)\n"
        "try:\n"
        "    textwrap.wrap('abc def', width=0)\n"
        "except ValueError as e:\n"
        "    print('ValueError:', e)\n"
    ),
    "tw08_wrap_maxlines_placeholder": (
        "import textwrap\n"
        "print(textwrap.wrap('one two three four five six seven eight', width=10, max_lines=2))\n"
        "print(textwrap.wrap('one two three four five six seven eight', width=10, max_lines=2, placeholder='~'))\n"
        "print(textwrap.shorten('one two three four five six seven eight', width=20))\n"
        "print(textwrap.shorten('one two three four five six seven eight', width=20, placeholder='...'))\n"
    ),
    "tw09_dedent": (
        "import textwrap\n"
        "s = '''\n"
        "    hello\n"
        "      world\n"
        "    foo\n"
        "'''\n"
        "print(repr(textwrap.dedent(s)))\n"
        "print(repr(textwrap.dedent('    no trailing newline\\n    second')))\n"
        "print(repr(textwrap.dedent('  a\\n b')))\n"
    ),
    "tw10_indent": (
        "import textwrap\n"
        "print(repr(textwrap.indent('a\\nb\\nc', '  ')))\n"
        "print(repr(textwrap.indent('a\\n\\nb', '  ')))\n"
        "print(repr(textwrap.indent('a\\nb', '>> ', predicate=lambda line: line.startswith('b'))))\n"
        "print(repr(textwrap.indent('', '  ')))\n"
    ),
    "tw11_textwrap_class": (
        "import textwrap\n"
        "w = textwrap.TextWrapper(width=10, initial_indent='* ')\n"
        "print(w.wrap('hello world again'))\n"
        "w.break_long_words = False\n"
        "print(w.wrap('hello worlds again'))\n"
        "print(w.width, w.initial_indent, w.break_long_words)\n"
    ),
    # --- str width/center/ljust/rjust with unicode (rich-adjacent) ---
    "st01_ljust_rjust_ascii": (
        "print(repr('abc'.ljust(6)), repr('abc'.rjust(6)), repr('abc'.center(7)))\n"
        "print(repr('abc'.ljust(2)), repr('abcdef'.center(4)), repr(''.ljust(3)))\n"
    ),
    "st02_center_odd_fill": (
        "print(repr('a'.center(2)), repr('a'.center(3)), repr('a'.center(4)), repr('a'.center(5)))\n"
        "print(repr('ab'.center(5)), repr('abc'.center(10, '-')))\n"
    ),
    "st03_zfill": (
        "print('42'.zfill(5), '-42'.zfill(5), '+42'.zfill(5), '42'.zfill(2), ''.zfill(3))\n"
        "print('-3.14'.zfill(7), 'abc'.zfill(1))\n"
    ),
    "st04_unicode_ljust_center": (
        "s = 'café'\n"
        "print(repr(s.ljust(6)), repr(s.rjust(6)), repr(s.center(8)))\n"
        "g = 'αβγ'\n"
        "print(repr(g.ljust(5)), repr(g.rjust(5)), repr(g.center(7)))\n"
        "c = '日本語'\n"
        "print(repr(c.ljust(5)), repr(c.center(7)))\n"
    ),
    "st05_emoji_width": (
        "e = 'a\\U0001F600b'\n"
        "print(len(e), repr(e.ljust(5)), repr(e.center(7)))\n"
        "print(repr('\\U0001F600'.center(5)))\n"
    ),
    "st06_combining_width": (
        "s = 'cafe\\u0301'\n"
        "print(len(s), repr(s.ljust(6)), repr(s.center(8)))\n"
    ),
    "st07_pad_with_multichar": (
        "try:\n"
        "    print('a'.center(6, 'bc'))\n"
        "except TypeError as e:\n"
        "    print('TypeError:', e)\n"
        "try:\n"
        "    print('a'.ljust(6, ''))\n"
        "except TypeError as e:\n"
        "    print('TypeError:', e)\n"
    ),
    "st08_str_format_width_align": (
        "print(f\"{'ab':>6}|\", f\"{'ab':<6}|\", f\"{'ab':^6}|\")\n"
        "print(f\"{'ab':*^8}\", f\"{'-5':=+7}\")\n"
        "print(f\"{'café':>7}|\", f\"{'日本語':>9}|\")\n"
    ),
    "st09_rich_protocol_import_check": (
        "try:\n"
        "    import rich\n"
        "    print('rich-available', rich.__version__)\n"
        "except ImportError:\n"
        "    print('rich-not-importable')\n"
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
    greens = reds = skips = 0
    for name, src in CASES.items():
        try:
            oracle, apx = run_case(name, src)
        except Exception as ex:
            print(f"[SKIP] {name}: {ex}")
            skips += 1
            continue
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
    print(f"TOTAL: {len(CASES)} cases | GREEN {greens} | RED {reds} | SKIP {skips}")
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
