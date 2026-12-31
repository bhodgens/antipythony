#!/usr/bin/env python3
"""T9 PyNum differential corpus (gh #604). Prints `OK <name> :: <value>` lines.

Same file runs on BOTH arms. All output is deterministic, string-formatted,
byte-comparable. Never raises past a case: failures print `FAIL <name> :: ...`.
"""
import sys, os, copy, pickle, math, decimal, numbers, platform

sys.path.insert(0, "/Volumes/tmp/t9pynum/site")  # pinned pynum==0.0.1 staging
import pynum
from pynum import factorial

print("python", platform.python_version())
print("pynum-file", pynum.__file__)
print("decimal-face", "C" if "libmpdec" in repr(decimal.getcontext()) or hasattr(decimal, "_decimal") else "py")
print("has-_decimal", str(sys.modules["decimal"].__file__))

_results = []

def check(name, value):
    _results.append("OK %s :: %s" % (name, value))

def checkfail(name, exc):
    _results.append("FAIL %s :: %s: %s" % (name, type(exc).__name__, exc))

def case(fn):
    try:
        fn()
    except Exception as e:
        checkfail(fn.__name__, e)

# ---------------- big-int ops ----------------
@case
def case01_bigint_add_mul():
    a = 123456789012345678901234567890123456789
    b = 987654321098765432109876543210987654321
    check("case01", str(a + b) + "|" + str(a * b))

@case
def case02_bigint_pow():
    check("case02", str(pow(7, 200))[:120] + "|len=" + str(len(str(7 ** 200))))

@case
def case03_bigint_floordiv_mod():
    a = 10 ** 60 + 12345
    b = 10 ** 17 + 7
    check("case03", "%d|%d|%d" % (a // b, a % b, divmod(a, b)[0] == a // b))

@case
def case04_bigint_bitops():
    x = (1 << 512) - 1
    check("case04", str((x >> 128).bit_length()) + "|" + str(bin(x ^ (x << 1)).count("1")) + "|" + str((x & 0xFF).bit_count()))

@case
def case05_fact_factorial_class():
    f = factorial()
    check("case05", str(f.find_fact(30)))

# ---------------- decimal precision band ----------------
import decimal
D = decimal.Decimal

@case
def case06_decimal_mul_prec50():
    decimal.getcontext().prec = 50
    a = D("1.234567890123456789012345678901234567890123456789012")
    b = D("9.876543210987654321098765432109876543210987654321098")
    check("case06", str(a * b))

@case
def case07_decimal_div_roundhalf_even():
    decimal.getcontext().prec = 28
    decimal.getcontext().rounding = decimal.ROUND_HALF_EVEN
    check("case07", str(D(2) / D(3)) + "|" + str(D(10) / D(7)))

@case
def case08_decimal_div_roundhalf_up():
    decimal.getcontext().prec = 28
    decimal.getcontext().rounding = decimal.ROUND_HALF_UP
    check("case08", str(D(2) / D(3)) + "|" + str(D(10) / D(7)))

@case
def case09_decimal_exp_ln_50():
    decimal.getcontext().prec = 50
    check("case09", str(D(2).ln())[:60] + "|" + str(D(2).exp())[:60])

@case
def case10_decimal_sqrt_50():
    decimal.getcontext().prec = 50
    check("case10", str(D(2).sqrt()) + "|" + str(D("1e-30").sqrt()))

# ---------------- float math/cmath + int<->str limits ----------------
@case
def case11_math_constants():
    check("case11", "%.17g|%.17g|%.17g" % (math.pi, math.e, math.tau))

@case
def case12_math_transcendental():
    check("case12", "%.17g|%.17g|%.17g" % (math.exp(1), math.log(10), math.sqrt(2)))

@case
def case13_decimal_complex_format():
    decimal.getcontext().prec = 28
    z = decimal.Decimal(2).sqrt()
    check("case13", str(z) + "|" + str(-z) + "|" + str(z * z))

@case
def case14_int_max_str_digits():
    sys.set_int_max_str_digits(700)
    try:
        int("9" * 800)
        check("case14", "no-error")
    except ValueError as e:
        check("case14", "ValueError:%d" % e.args[0] if False else "ValueError:" + str(e)[:60])
    finally:
        sys.set_int_max_str_digits(0)

# ---------------- numbers ABC dispatch ----------------
class Registered(numbers.Number):
    """Class registered as a virtual Number subclass."""

numbers.Number.register(Registered)

class MyInt(int):
    pass

@case
def case15_abc_isinstance_builtin():
    check("case15", "%s|%s|%s|%s|%s" % (
        isinstance(1, numbers.Number), isinstance(1.5, numbers.Number),
        isinstance(1 + 2j, numbers.Number), isinstance(True, numbers.Integral),
        isinstance(10 ** 100, numbers.Integral)))

@case
def case16_abc_registration():
    r = Registered()
    check("case16", "%s|%s|%s|%s" % (
        isinstance(r, numbers.Number), isinstance(r, numbers.Real),
        issubclass(Registered, numbers.Number), 2 in Registered.__subclasses__()))

@case
def case17_abc_subclass_hierarchy():
    check("case17", "%s|%s|%s|%s" % (
        issubclass(bool, numbers.Integral), issubclass(float, numbers.Rational),
        issubclass(int, numbers.Rational), issubclass(complex, numbers.Real)))

@case
def case18_abc_duck_typing():
    class Fake:
        pass
    check("case18", "%s|%s" % (isinstance(Fake(), numbers.Number), isinstance(MyInt(3), numbers.Integral)))

@case
def case19_operator_overload_dispatch():
    class Vector:
        def __init__(self, v):
            self.v = v
        def __add__(self, o):
            if not isinstance(o, Vector):
                return NotImplemented
            return Vector(self.v + o.v)
        def __radd__(self, o):
            return Vector(self.v + o)
        def __pow__(self, o):
            return Vector(self.v ** o) if isinstance(o, int) else Vector(self.v ** o.v)
        def __eq__(self, o):
            return self.v == o.v
    v = Vector(2) + Vector(3)
    p = Vector(2) ** 100
    check("case19", str(v.v) + "|" + str(p.v) + "|" + str(5 + Vector(1) == Vector(6)))

# ---------------- copy / deepcopy ----------------
@case
def case20_copy_deepcopy_int_decimal():
    d = D("3.14159")
    d2 = copy.deepcopy(d)
    check("case20", str(d2) + "|" + repr(copy.copy(10 ** 50)) + "|" + str(d2 == d))

@case
def case21_copy_deepcopy_custom_number():
    r = Registered()
    r.x = [1, 2, [3]]
    r2 = copy.deepcopy(r)
    r2.x[2].append(4)
    check("case21", str(r.x) + "|" + str(r2.x))

# ---------------- pickle round-trip ----------------
@case
def case22_pickle_roundtrip():
    big = 10 ** 90 + 42
    d = D("2.718281828459045")
    b1 = pickle.loads(pickle.dumps(big))
    b2 = pickle.loads(pickle.dumps(d))
    check("case22", str(b1) + "|" + str(b2) + "|%s|%s" % (type(b2).__module__, b1 == big))

# ---------------- str<->int conversion surfaces ----------------
@case
def case23_str_roundtrip():
    n = 98765432109876543210
    check("case23", str(int(str(n))) + "|" + str(int(str(n), 10)) + "|" + str(int("0x%xf" % 15, 16)))

@case
def case24_big_str_int():
    s = "123456789" * 8  # 72 digits
    check("case24", str(int(s) * 2)[:80] + "|len=" + str(len(str(int(s) ** 2))))

@case
def case25_int_repr_bases():
    x = 255 * (2 ** 64) + 12345
    check("case25", hex(x) + "|" + oct(x) + "|" + bin(x))

@case
def case26_decimal_str_format():
    decimal.getcontext().prec = 28
    d = D(1) / D(8)
    check("case26", "%s|%s|%.10f|%e" % (d, -d, d, d))

for line in _results:
    print(line)
print("TOTAL", len(_results))
