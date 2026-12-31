"""Stdlib differential probe: urllib.parse band (httpx-adjacent) — oracle (3.14) vs antipythony.

Byte-exact stdout comparison per case, via fence-run.sh. Covers the
quote/unquote/percent-encode matrix, parse_qsl, and urljoin edges that
httpx URL handling relies on.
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
    "up01_quote_basic": (
        "from urllib.parse import quote\n"
        "print(quote('hello world'))\n"
        "print(quote('a/b?c=d&e=f'))\n"
        "print(quote(''))\n"
        "print(quote('abc123'))\n"
    ),
    "up02_quote_safe_param": (
        "from urllib.parse import quote\n"
        "print(quote('a/b/c', safe=''))\n"
        "print(quote('a/b/c', safe='/'))\n"
        "print(quote('100% coffee', safe=' '))\n"
        "print(quote('~._-'))\n"
    ),
    "up03_quote_utf8_bytes": (
        "from urllib.parse import quote\n"
        "print(quote('café'))\n"
        "print(quote('日本語'))\n"
        "print(quote(b'\\xc3\\xa9'))\n"
        "print(quote('a\\x00b'))\n"
    ),
    "up04_quote_nonascii_safe": (
        "from urllib.parse import quote\n"
        "print(quote('é', safe='é'))\n"
        "print(quote('ü ü', safe='ü', encoding='latin-1'))\n"
    ),
    "up05_quote_plus_quote_from_bytes": (
        "from urllib.parse import quote_plus, quote_from_bytes\n"
        "print(quote_plus('hello world&more'))\n"
        "print(quote_plus('a b', safe=''))\n"
        "print(quote_from_bytes(b'\\x01\\x02\\xff'))\n"
        "try:\n"
        "    quote_from_bytes('str')\n"
        "except TypeError as e:\n"
        "    print('TypeError:', e)\n"
    ),
    "up06_unquote_basic": (
        "from urllib.parse import unquote\n"
        "print(unquote('hello%20world'))\n"
        "print(unquote('caf%C3%A9'))\n"
        "print(unquote('%E6%97%A5%E6%9C%AC%E8%AA%9E'))\n"
        "print(unquote('no%2Escapes'))\n"
    ),
    "up07_unquote_invalid_escapes": (
        "from urllib.parse import unquote\n"
        "print(unquote('%GG'))\n"
        "print(unquote('%C3'))\n"
        "print(unquote('%%'))\n"
        "print(unquote('%'))\n"
        "print(unquote('%C3%A9%ZZ'))\n"
    ),
    "up08_unquote_errors_encoding": (
        "from urllib.parse import unquote\n"
        "print(unquote('%FF', errors='replace'))\n"
        "print(unquote('%FF', errors='ignore'))\n"
        "print(unquote('%E9', encoding='latin-1'))\n"
        "print(unquote('%80abc', errors='strict'))\n"
    ),
    "up09_unquote_plus": (
        "from urllib.parse import unquote_plus\n"
        "print(unquote_plus('a+b%20c'))\n"
        "print(unquote_plus('a+b', encoding='ascii'))\n"
    ),
    "up10_parse_qsl_basic": (
        "from urllib.parse import parse_qsl, parse_qs\n"
        "print(parse_qsl('a=1&b=2'))\n"
        "print(parse_qsl('a=1&a=2'))\n"
        "print(parse_qs('a=1&b=2&b=3'))\n"
        "print(parse_qsl(''))\n"
        "print(parse_qsl('flag'))\n"
    ),
    "up11_parse_qsl_seps": (
        "from urllib.parse import parse_qsl\n"
        "print(parse_qsl('a=1;b=2', separator=';'))\n"
        "print(parse_qsl('a=1&b=2', separator='&', keep_blank_values=True))\n"
        "print(parse_qsl('a=&b=2', keep_blank_values=True))\n"
        "print(parse_qsl('a=%2Bb+c'))\n"
    ),
    "up12_urlsplit_basics": (
        "from urllib.parse import urlsplit\n"
        "r = urlsplit('https://user:pass@example.com:8080/path/q?a=b#frag')\n"
        "print(r.scheme, r.netloc, r.path, r.query, r.fragment)\n"
        "print(r.username, r.password, r.hostname, r.port)\n"
    ),
    "up13_urlsplit_edge": (
        "from urllib.parse import urlsplit\n"
        "print(urlsplit('mailto:user@example.com'))\n"
        "print(urlsplit('//host/path'))\n"
        "print(urlsplit('relative/path'))\n"
        "print(urlsplit('http://[::1]:8080/x'))\n"
    ),
    "up14_urlunsplit": (
        "from urllib.parse import urlunsplit, urlsplit\n"
        "print(urlunsplit(('http', 'example.com', '/p', 'q=1', 'f')))\n"
        "print(urlunsplit(urlsplit('https://a.b/c?d#e')))\n"
        "print(urlunsplit(('', '', 'p', '', '')))\n"
    ),
    "up15_urljoin_basic": (
        "from urllib.parse import urljoin\n"
        "print(urljoin('http://a.com/p/q.html', 'r.html'))\n"
        "print(urljoin('http://a.com/p/q.html', '/abs'))\n"
        "print(urljoin('http://a.com/p/q.html', 'http://b.com/x'))\n"
        "print(urljoin('http://a.com/p/', '../up'))\n"
    ),
    "up16_urljoin_edges": (
        "from urllib.parse import urljoin\n"
        "print(urljoin('http://a.com', 'x'))\n"
        "print(urljoin('http://a.com/', ''))\n"
        "print(urljoin('', 'rel'))\n"
        "print(urljoin('http://a.com/p?q#f', 'x?y#z'))\n"
    ),
    "up17_urlparse_vs_split": (
        "from urllib.parse import urlparse, urlsplit\n"
        "print(urlparse('http://a.com/p?q#f'))\n"
        "print(urlparse('http://a.com/p?q;f'))\n"
        "print(urlsplit('http://a.com/p?q;f'))\n"
    ),
    "up18_urlencode": (
        "from urllib.parse import urlencode\n"
        "print(urlencode({'a': '1', 'b': 'x y'}))\n"
        "print(urlencode([('a', '1'), ('a', '2')]))\n"
        "print(urlencode({'q': 'a+b'}, quote_via=str.replace) if False else urlencode({'q': 'a b&c'}, safe=''))\n"
    ),
    "up19_urlencode_edges": (
        "from urllib.parse import urlencode\n"
        "print(urlencode({}))\n"
        "print(urlencode({'k': ['v1', 'v2']}, doseq=True))\n"
        "try:\n"
        "    urlencode({'k': ['v1', 'v2']})\n"
        "except TypeError as e:\n"
        "    print('TypeError:', str(e)[:60])\n"
    ),
    "up20_splitquery_splittag": (
        "from urllib.parse import splitquery, splittag\n"
        "print(splitquery('/p?q=1'))\n"
        "print(splitquery('/p'))\n"
        "print(splittag('/p#frag'))\n"
        "print(splittag('/p'))\n"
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
