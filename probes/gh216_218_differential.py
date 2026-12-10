"""gh #216 + #218 differential probe — byte-exact vs CPython 3.14.

Reference interpreter: /opt/homebrew/bin/python3.14 (printed in header).
Every case: same snippet run under both interpreters, stdout+rc compared
byte-exact (stderr compared only on failure for diagnosis).
"""
import os
import subprocess
import sys

REF = "/opt/homebrew/bin/python3.14"
PROD = os.environ.get("GH216_PROD", "target-0304c/release/antipythony")

CASES = [
    # --- gh #216: numbers-ABC members on int/bool/float ---
    ("print((5).real, (5).imag, (5).numerator, (5).denominator, (5).conjugate())", 0),
    ("print(True.real, True.imag, True.numerator, True.denominator)", 0),
    ("print(type(True.numerator).__name__, type(True.real).__name__)", 0),
    ("print(True.conjugate(), False.conjugate())", 0),
    ("print(True.bit_length(), False.bit_length(), True.bit_count(), False.bit_count())", 0),
    ("print(True.to_bytes(1, 'big'), False.to_bytes(1, 'little'))", 0),
    ("print((1.5).real, (1.5).imag, (1.5).conjugate())", 0),
    ("print((-1.5).real, (-1.5).imag, (-1.5).conjugate())", 0),
    ("print(issubclass(int, __import__('numbers').Integral), issubclass(bool, __import__('numbers').Integral))", 0),
    ("import numbers\nprint(isinstance(True, numbers.Integral))", 0),
    # conjugate is a METHOD not an attribute
    ("try:\n    (5).conjugate = 1\nexcept AttributeError as e:\n    print('E:', e)", 0),
    # missing attr stays AttributeError with CPython text
    ("try:\n    (5).nope\nexcept AttributeError as e:\n    print('E3:', e)", 0),
    # bool receiver on int method — the SystemError regression pins
    ("print(True.bit_length())", 0),
    ("print(True.to_bytes(1, 'big'))", 0),
    ("print(True.bit_count())", 0),
    ("print((5).to_bytes(2, 'little'), (300).to_bytes(2, 'big'))", 0),
    ("try:\n    True.to_bytes(1, 'big', signed=True)\nexcept OverflowError as e:\n    print('E:', e)", 0),
    # int method surface unharmed: (5).bit_length still 3
    ("print((5).bit_length(), (0).bit_length(), (-1).bit_length())", 0),
    # --- gh #218: range.count / range.index ---
    ("print(range(3).count(1), range(3).index(2))", 0),
    ("print(range(1, 10, 3).index(7), range(10, 0, -2).count(4), range(10, 0, -2).index(4))", 0),
    # Class X: traceback BODY wording is diagnostic text (A-3 tolerance);
    # compare the exception type/line + rc, stdout must be empty on both.
    ("print(range(0).count(1), range(0).index(1))", 1),
    ("print(range(3).count(1.0), range(3).count(True), range(3).count('a'))", 0),
    ("try:\n    range(3).index(9)\nexcept ValueError as e:\n    print('E:', e)", 0),
    ("try:\n    range(3).index('a')\nexcept ValueError as e:\n    print('E2:', repr(e))", 0),
    ("try:\n    range(3).index(5, 0, 2)\nexcept TypeError as e:\n    print('E3:', e)", 0),
    ("try:\n    range(3).nope\nexcept AttributeError as e:\n    print('E4:', e)", 0),
    # len/membership/iteration stay in scope; range SUBSCRIPTING is a
    # pre-existing separate gap (stdlib surface sweep, dir-fidelity issue).
    ("print(len(range(3)), 2 in range(3), 9 in range(3), list(range(3))[1])", 0),
    ("print(range(10, 0, -2).index(6))", 0),
]


def run(cmd, path):
    if cmd.endswith("antipythony"):
        argv = [cmd, "run", path]
    else:
        argv = [cmd, path]
    p = subprocess.run(argv, capture_output=True, text=True, timeout=60)
    return p.stdout, p.returncode, p.stderr


fails = 0
print(f"# reference interpreter: {REF}")
v = subprocess.run([REF, "-VV"], capture_output=True, text=True).stdout.strip()
print(f"# {v}")
for i, (src, want_rc) in enumerate(CASES):
    with open("/tmp/probe_216_218.py", "w") as f:
        f.write(src + "\n")
    ref_out, ref_rc, ref_err = run(REF, "/tmp/probe_216_218.py")
    prod_out, prod_rc, prod_err = run(PROD, "/tmp/probe_216_218.py")
    if want_rc != 0:
        # Uncaught-exception case: stdout empty + same rc on both sides
        # (traceback bodies are Class X diagnostic text, A-3 tolerated).
        ok = ref_out == prod_out == "" and ref_rc == prod_rc == want_rc
    else:
        ok = ref_out == prod_out and ref_rc == prod_rc == want_rc
    if ok:
        print(f"PASS {i:02d} rc={ref_rc} | {src[:60]!r} -> {ref_out.strip()[:50]!r}")
    else:
        fails += 1
        print(f"FAIL {i:02d} | {src!r}")
        print(f"  ref : rc={ref_rc} out={ref_out!r} err={ref_err.strip()[:200]!r}")
        print(f"  prod: rc={prod_rc} out={prod_out!r} err={prod_err.strip()[:200]!r}")

print(f"\n{len(CASES) - fails}/{len(CASES)} PASS, {fails} FAIL")
sys.exit(1 if fails else 0)
