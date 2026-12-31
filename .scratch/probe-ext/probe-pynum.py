"""Stdlib differential probe: pynum band (numeric parse/format) — oracle (3.14) vs antipythony.

Byte-exact stdout comparison per case, via fence-run.sh.
"""
import os
import re
import subprocess
import sys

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
    # --- int str/repr round-trips ---
    "pn01_int_str_repr_roundtrip": "print(str(0), str(1), str(-1), str(123456789), str(-987654321)); print(repr(42), repr(-42))",
    "pn02_int_extremes": "import sys; print(str(sys.maxsize), str(-sys.maxsize-1)); print(str(10**30), str(-10**30)); print(str(2**64), str(2**127))",
    "pn03_int_leading_zeros_parse": "print(int('007'), int('-007'), int('0'), int('-0'), int('  42  '))",
    "pn04_int_bases_parse": "print(int('0x1f', 16), int('0o17', 8), int('0b101', 2), int('ff', 16), int('777', 8), int('z', 36))",
    "pn05_int_hex_oct_bin_format": "print(hex(255), oct(8), bin(5)); print(hex(-255), oct(-8), bin(-5)); print(hex(0), oct(0), bin(0))",
    "pn06_int_format_specs": "print(format(255, 'x'), format(255, '#x'), format(255, 'X'), format(255, '#X')); print(format(5, 'b'), format(5, '#b'), format(5, 'o'), format(5, 'c'))",
    "pn07_int_padding_fill": "print(f'{42:6d}', f'{-42:6d}', f'{42:06d}', f'{-42:06d}', f'{42:<6}|', f'{42:^7}|')",
    "pn08_int_thousands_sep": "print(f'{1234567:,}', f'{-1234567:,}'); print(f'{1234567:_}'); print(format(1234, ',d'), format(1234, ',x'))",
    # --- float str/repr round-trips ---
    "pn09_float_repr_roundtrip": "print(repr(0.1), repr(1.0), repr(-2.5), repr(3.14159), repr(1e100), repr(1e-100))",
    "pn10_float_special_values": "print(repr(float('inf')), repr(float('-inf')), repr(float('nan'))); print(str(float('inf')), str(-0.0), repr(-0.0))",
    "pn11_float_parse": "print(float('1.5'), float('-2'), float('1e3'), float('1E-3'), float('  2.5  '), float('inf'), float('nan') != float('nan'))",
    "pn12_float_shortest_repr": "for v in [0.1, 0.2, 0.3, 1/3, 2/3, 1e-7, 123456.789, 1.1+2.2]: print(repr(v))",
    "pn13_float_format_fixed": "print(f'{1/3:.6f}', f'{2.5:.1f}', f'{-0.000123:.8f}'); print(format(1234.5678, '.2f'), format(1234.5678, '10.3f'))",
    "pn14_float_format_sci_sig": "print(f'{12345.6789:.3e}', f'{0.000123:.2E}', f'{123456:.3g}', f'{0.000123:.3g}', f'{123456:.10g}')",
    "pn15_float_general_format": "print(f'{100000.0:g}', f'{1000000.0:g}', f'{0.0001:g}', f'{123.456:%}', f'{0.5:%}', f'{0.123:.1%}')",
    "pn16_float_int_conversions": "print(int(3.99), int(-3.99), int(3.0)); print(float(7), float(-7)); print(round(2.5), round(3.5), round(-2.5), round(2.675, 2))",
    "pn17_divmod_floor_ceil": "print(divmod(7, 3), divmod(-7, 3), divmod(7.5, 2)); print(7 // 3, -7 // 3, 7.0 // 2); import math; print(math.floor(2.9), math.ceil(2.1), math.trunc(-2.9))",
    "pn18_complex_repr": "print(complex(1, 2), repr(complex(1, 2)), repr(complex(-1, 0)), repr(complex(0, -2)), repr(complex(0, 1)), repr(1+0j))",
    "pn19_complex_ops_format": "c = 3+4j; print(abs(c), c.real, c.imag, c.conjugate()); print(repr(complex(2).sqrt() if hasattr(complex(2), 'sqrt') else 0)); print(f'{c}', f'{c:.2f}')",
    "pn20_bool_is_int": "print(True + 1, False * 10, isinstance(True, int), int(True), float(False), str(True), repr(False))",
    # --- decimal-adjacent formatting ---
    "pn21_decimal_format": "from decimal import Decimal; print(Decimal('0.1'), repr(Decimal('0.1'))); print(Decimal('1.50') + Decimal('2.25')); print(f'{Decimal(\"1.2345\"):.2f}', f'{Decimal(\"7\"):^8}')",
    "pn22_decimal_parse_edge": "from decimal import Decimal; print(Decimal('10'), Decimal('-0.5'), Decimal('1E+2')); print(str(Decimal('0.000')), Decimal('1.10') == Decimal('1.1'))",
    "pn23_fraction_repr": "from fractions import Fraction as F; print(F(1, 3), repr(F(3, 9)), F(1, 2) + F(1, 3)); print(float(F(1, 4)), F(2))",
    "pn24_frac_align_sign_specs": "from fractions import Fraction as F; print(f'{F(1,3):.4f}', f'{F(-1,2):+}'); print(format(42, '=+8d'), format(-42, '=+8d'), format(42, '+'), format(42, ' '))",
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
        f.write(src + "\n")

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
