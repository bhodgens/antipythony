# GH-429 differential probes: bytes %-formatting (PEP 461).
#
# Each mode prints a truth table over a slice of the bytes % matrix; the
# Rust differential suite byte-compares stdout AND rc against live
# CPython 3.14 (python3.14) and runs antipythony under tree + bytecode +
# adaptive (config via the GH429_PROBE env var — NEVER sys.argv, not
# populated past argv[0] in this runtime).
#
# The `try/except` wrapper is deliberate: every row prints exactly one
# line ("OK <repr-of-result>" or "ERR <Type>: <message>") so a single
# TypeError on an unimplemented shape degrades to a wrong LINE, not a
# crashed probe — the differential still pins the full matrix and the
# missing surface shows up as a byte diff on that row.
#
# Probed truth (CPython 3.14.7, 2026-12-16) is recorded per mode in the
# Rust suite's `expected()`; the live oracle is re-compared every run.

import sys


def row(label, fn):
    try:
        print(label, "OK", repr(fn()))
    except Exception as e:
        print(label, "ERR", type(e).__name__, e)


def fmt(f, *a):
    # bytes-format rows: repr() keeps the gate byte-exact on stdout bytes
    # (non-UTF8 payloads print their escapes; lossy decoding never enters
    # the comparison because both sides run this same source).
    return repr(f % a if len(a) != 1 else f % a[0])


MODE = sys.modules["__main__"].__dict__.get("GH429_PROBE") or __import__("os").environ.get(
    "GH429_PROBE", "int_forms"
)

if MODE == "int_forms":
    # The gh #429 headline rows first.
    row("r01", lambda: fmt(b"%x", 255))
    row("r02", lambda: fmt(b"%X", 255))
    row("r03", lambda: fmt(b"%o", 64))
    row("r04", lambda: fmt(b"%d", 42))
    row("r05", lambda: fmt(b"%d", -255))
    row("r06", lambda: fmt(b"%x", -255))
    row("r07", lambda: fmt(b"%X", -255))
    row("r08", lambda: fmt(b"%o", -255))
    row("r09", lambda: fmt(b"%x", -1))
    row("r10", lambda: fmt(b"%x", 2**200))
    row("r11", lambda: fmt(b"%x", -(2**200)))
    row("r12", lambda: fmt(b"%d", 2**200))
    row("r13", lambda: fmt(b"%X", 2**128))
    row("r14", lambda: fmt(b"%o", 2**96))
    row("r15", lambda: fmt(b"%i", -7))
    row("r16", lambda: fmt(b"%u", 7))
    row("r17", lambda: fmt(b"%d", True))
    row("r18", lambda: fmt(b"%x", True))
    row("r19", lambda: fmt(b"%d", False))
    row("r20", lambda: fmt(b"%x", 0))
    row("r21", lambda: fmt(b"%X", 0))
    row("r22", lambda: fmt(b"%d", 5, 6))  # not all arguments converted
    row("r23", lambda: b"%d%d" % (5,))
    row("r24", lambda: fmt(b"%d", 1.5))
    row("r25", lambda: fmt(b"%x", 1.5))
    row("r26", lambda: fmt(b"%d", "5"))
    row("r27", lambda: fmt(b"%x", "a"))
    row("r28", lambda: fmt(b"%x", 15,))

elif MODE == "objects":
    # %s/%r/%b over the bytes-like + __bytes__ protocol.
    row("o01", lambda: fmt(b"%s", b"xy"))
    row("o02", lambda: fmt(b"%s", bytearray(b"z")))
    row("o03", lambda: fmt(b"%s", memoryview(b"mv")))
    row("o04", lambda: fmt(b"%r", b"q"))
    row("o05", lambda: fmt(b"%r", 5))
    row("o06", lambda: fmt(b"%r", "hi"))
    row("o07", lambda: fmt(b"%r", 1.5))
    row("o08", lambda: fmt(b"%r", True))
    row("o09", lambda: fmt(b"%r", None))
    row("o10", lambda: fmt(b"%b", b"q"))
    row("o11", lambda: fmt(b"%b", bytearray(b"qq")))
    row("o12", lambda: fmt(b"%b", "q"))
    row("o13", lambda: fmt(b"%b", 5))
    row("o14", lambda: fmt(b"%s", "hi"))
    row("o15", lambda: fmt(b"%s", 5))
    row("o16", lambda: fmt(b"%s", None))
    row("o17", lambda: fmt(b"%s", [b"a", b"b"]))
    row("o18", lambda: fmt(b"%s", object()))
    row("o19", lambda: fmt(b"%s%s", b"a", b"b"))
    row("o20", lambda: fmt(b"%s%b", b"a", b"b"))
    # __bytes__ / __str__ / __repr__ user protocols
    row("o21", lambda: fmt(b"%s", type("BB", (), {"__bytes__": lambda self: b"PAYLOAD"})()))
    row("o22", lambda: fmt(b"%b", type("BB", (), {"__bytes__": lambda self: b"PAYLOAD"})()))
    row(
        "o23",
        lambda: fmt(
            b"%s", type("BB2", (), {"__bytes__": lambda self: "not-bytes"})()
        ),
    )
    row(
        "o24",
        lambda: fmt(
            b"%b", type("BB2", (), {"__bytes__": lambda self: "not-bytes"})()
        ),
    )
    row(
        "o25",
        lambda: fmt(
            b"%s",
            type(
                "BANo", (), {"__bytes__": lambda self: bytearray(b"ba")}
            )(),
        ),
    )
    row("o26", lambda: fmt(b"%s", type("SS", (), {"__str__": lambda self: "sss"})()))
    row("o27", lambda: fmt(b"%r", type("RR", (), {"__repr__": lambda self: "rrr"})()))
    # bytes-SUBCLASS operands (payload must ride through)
    row("o28", lambda: fmt(b"%s", type("BS", (bytes,), {})(b"sub")))
    row("o29", lambda: fmt(b"%b", type("BS", (bytes,), {})(b"sub")))
    row("o30", lambda: fmt(b"%r", type("BS", (bytes,), {})(b"zz")))

elif MODE == "char":
    row("c01", lambda: fmt(b"%c", 65))
    row("c02", lambda: fmt(b"%c", b"A"))
    row("c03", lambda: fmt(b"%c", bytearray(b"A")))
    row("c04", lambda: fmt(b"%c", b"AB"))
    row("c05", lambda: fmt(b"%c", b""))
    row("c06", lambda: fmt(b"%c", "a"))
    row("c07", lambda: fmt(b"%c", ""))
    row("c08", lambda: fmt(b"%c", 256))
    row("c09", lambda: fmt(b"%c", -1))
    row("c10", lambda: fmt(b"%c", 0))
    row("c11", lambda: fmt(b"%c", True))
    row("c12", lambda: fmt(b"%c", False))
    row("c13", lambda: fmt(b"%c", 65.0))
    row("c14", lambda: fmt(b"%c", memoryview(b"A")))
    row("c15", lambda: fmt(b"%c", type("IX", (), {"__index__": lambda self: 42})()))

elif MODE == "literal_and_counts":
    row("l01", lambda: repr(b"100%%" % ()))
    row("l02", lambda: repr(b"%%" % ()))
    row("l03", lambda: repr(b"100%%"))
    row("l04", lambda: repr(b"ab%" % ()))
    row("l05", lambda: repr(b"%" % ()))
    row("l06", lambda: repr("%" % ()))
    row("l07", lambda: repr("ab%" % ()))
    row("l08", lambda: fmt(b"%%s", b"a"))  # %% literal then leftover arg
    row("l09", lambda: fmt(b"%s", ()))  # not enough arguments
    row("l10", lambda: fmt(b"%s%s", b"a"))  # not enough arguments
    row("l11", lambda: repr(b"%s" % ()))
    row("l12", lambda: repr(b"%y" % ()))
    row("l13", lambda: repr(b"%y" % (1,)))
    row("l14", lambda: repr("x%y" % (1,)))
    row("l15", lambda: repr(b"xy%y" % ()))
    row("l16", lambda: repr(b"%s%y" % (b"a",)))
    row("l17", lambda: repr("%y" % ()))
    row("l18", lambda: fmt(b"%-y", 1))
    row("l19", lambda: fmt(b"%5y", 1))
    row("l20", lambda: fmt(b"%.2y", 1))

elif MODE == "mapping":
    row("m01", lambda: fmt(b"%(k)s", {b"k": b"v"}))
    row("m02", lambda: fmt(b"%(n)d", {b"n": 5}))
    row("m03", lambda: repr(b"%(k)s" % {"k": b"v"}))  # str key: KeyError
    row("m04", lambda: repr(b"%(zz)s" % {b"k": b"v"}))  # missing
    row("m05", lambda: repr(b"%(k)s" % {b"k": b"v", "j": 2}))  # extra keys fine
    row("m06", lambda: repr(b"%(k)s" % ({b"k": b"v"},)))  # dict in tuple: no mapping
    row("m07", lambda: repr(b"%(k)s" % 5))  # non-dict: format requires a mapping
    row("m08", lambda: repr(b"%(k)s" % {b"k": "sv"}))  # str value through %s: TypeError
    row("m09", lambda: repr(b"%(k)d" % {b"k": "str"}))
    row("m10", lambda: repr(b"%(k)f" % {b"k": "str"}))
    row("m11", lambda: repr(b"%s" % {1: 2}))  # plain %s on a dict: bytes-like err
    row("m12", lambda: repr(b"%(k)s" % {b"k": b"v", b"n": 5}) + " " + repr(b"%(n)d" % {b"k": b"v", b"n": 5}))
    row("m13", lambda: repr("%(k)s" % {"k": 1}))  # str-side mapping still fine
    row("m14", lambda: repr(b"%(k)s%(k)s" % {b"k": b"v"}))  # same key twice

elif MODE == "width_precision":
    row("w01", lambda: fmt(b"%*d", 5, 42))
    row("w02", lambda: fmt(b"%-*d", 5, 42))
    row("w03", lambda: fmt(b"%*d", -5, 42))
    row("w04", lambda: fmt(b"%*.*f", 9, 2, 3.14159))
    row("w05", lambda: fmt(b"%.*s", 2, b"abcdef"))
    row("w06", lambda: fmt(b"%.*s", -2, b"abcdef"))
    row("w07", lambda: fmt(b"%.*d", -3, 42))
    row("w08", lambda: fmt(b"%.*f", -1, 1.23456))
    row("w09", lambda: fmt(b"%*d", "5", 42))
    row("w10", lambda: fmt(b"%*d", b"x", 1))
    row("w11", lambda: fmt(b"%*d", 10**30, 1))
    row("w12", lambda: fmt(b"%*d", -(10**30), 1))
    row("w13", lambda: fmt(b"%*d", True, 42))
    row("w14", lambda: fmt(b"%*d|", False, 42))
    row("w15", lambda: fmt(b"%.5d", 42))
    row("w16", lambda: fmt(b"%.4x", 255))
    row("w17", lambda: fmt(b"%.4x", -255))
    row("w18", lambda: fmt(b"%.2s", b"abcdef"))
    row("w19", lambda: fmt(b"%.3r", b"abcdef"))
    row("w20", lambda: fmt(b"%.2b", bytearray(b"xyz")))
    row("w21", lambda: fmt(b"%4s|", b"ab"))
    row("w22", lambda: fmt(b"%.1s", b"abcdef"))
    row("w23", lambda: fmt(b"%0d|", 5))
    row("w24", lambda: fmt(b"%2c", 65))
    row("w25", lambda: fmt(b"%5.2s|", b"abcdef"))

elif MODE == "flags":
    row("f01", lambda: fmt(b"%-10s|", b"ab"))
    row("f02", lambda: fmt(b"%05d", 42))
    row("f03", lambda: fmt(b"%#x", 255))
    row("f04", lambda: fmt(b"%#X", 255))
    row("f05", lambda: fmt(b"%#o", 255))
    row("f06", lambda: fmt(b"%#x", 0))
    row("f07", lambda: fmt(b"%#o", 0))
    row("f08", lambda: fmt(b"%#d", 255))
    row("f09", lambda: fmt(b"%+d", 42))
    row("f10", lambda: fmt(b"% d", 42))
    row("f11", lambda: fmt(b"% x", 255))
    row("f12", lambda: fmt(b"% +d", 5))
    row("f13", lambda: fmt(b"%-05d|", 5))
    row("f14", lambda: fmt(b"%--5d|", 5))
    row("f15", lambda: fmt(b"%ld", 7))
    row("f16", lambda: fmt(b"%hd", 7))
    row("f17", lambda: fmt(b"%05s|", b"ab"))
    row("f18", lambda: fmt(b"%05c", 65))
    row("f19", lambda: fmt(b"%+x", 255))
    row("f20", lambda: fmt(b"%+o", 255))
    row("f21", lambda: fmt(b"%-8d|", -42))
    row("f22", lambda: fmt(b"%08d", -42))
    row("f23", lambda: fmt(b"%08x", 255))
    row("f24", lambda: fmt(b"%#010x", 255))
    row("f25", lambda: fmt(b"%-#10x|", 255))

elif MODE == "float_forms":
    row("t01", lambda: fmt(b"%f", 1.5))
    row("t02", lambda: fmt(b"%e", 12345.6789))
    row("t03", lambda: fmt(b"%g", 123456789.0))
    row("t04", lambda: fmt(b"%.3g", 0.0001234))
    row("t05", lambda: fmt(b"%.2f", 3))
    row("t06", lambda: fmt(b"%08.3f", 3.14159))
    row("t07", lambda: fmt(b"%-8.2f|", 3.14159))
    row("t08", lambda: fmt(b"%+.1e", 1234.5))
    row("t09", lambda: fmt(b"%f", float("inf")))
    row("t10", lambda: fmt(b"%f", float("-inf")))
    row("t11", lambda: fmt(b"%f", float("nan")))
    row("t12", lambda: fmt(b"%e", float("nan")))
    row("t13", lambda: fmt(b"%g", float("nan")))
    row("t14", lambda: fmt(b"%.0f", 2.5))
    row("t15", lambda: fmt(b"%.0f", 3.5))
    row("t16", lambda: fmt(b"%e", 0.0))
    row("t17", lambda: fmt(b"%g", 1e-05))
    row("t18", lambda: fmt(b"%.50f", 0.1))
    row("t19", lambda: fmt(b"%G", 0.00012))
    row("t20", lambda: fmt(b"%G", 1e-05))
    row("t21", lambda: fmt(b"%g", 100.0))
    row("t22", lambda: fmt(b"%g", 100000.0))
    row("t23", lambda: fmt(b"%g", 1000000.0))
    row("t24", lambda: fmt(b"%.0e", 1234.5))
    row("t25", lambda: fmt(b"%.10g", 0.1))
    row("t26", lambda: fmt(b"%f", "1.5"))
    row("t27", lambda: fmt(b"%f", type("FL", (), {"__float__": lambda self: 2.5})()))
    row("t28", lambda: fmt(b"%f", type("IX", (), {"__index__": lambda self: 42})()))
    row("t29", lambda: fmt(b"%.2e", 12345.6789))
    row("t30", lambda: fmt(b"%F", 1.5))
    row("t31", lambda: fmt(b"%E", 1.5))
    row("t32", lambda: fmt(b"%f", True))
    row("t33", lambda: fmt(b"%f", False))
    row("t34", lambda: fmt(b"%f", 10**400))
    row("t35", lambda: fmt(b"%f", -0.0))

elif MODE == "receiver_types":
    row("v01", lambda: fmt(b"%x", 255))
    row("v02", lambda: fmt(bytearray(b"%x"), 255))
    row("v03", lambda: repr(type(bytearray(b"%d") % 5).__name__))
    row("v04", lambda: fmt(bytearray(b"%(k)s"), {b"k": b"v"}))
    row("v05", lambda: repr(bytearray(b"%y" % ())))
    row("v06", lambda: fmt(bytearray(b"%s"), b"ok"))
    # bytes SUBCLASS receiver: formats through the payload, result plain bytes
    row("v07", lambda: fmt(type("BS", (bytes,), {})(b"%x"), 255))
    row("v08", lambda: repr(type((type("BS", (bytes,), {})(b"%x")) % 255).__name__))
    # str receiver: the shared core's str side stays byte-exact
    row("v09", lambda: repr("%x" % 255))
    row("v10", lambda: repr("%s %s" % ("a", 1)))
    row("v11", lambda: repr("%.2s" % b"abcdef"))
    row("v12", lambda: repr("%r" % b"q"))
    row("v13", lambda: repr("%(k)s" % {"k": 1}))
    row("v14", lambda: repr(b"%d" % 5))
    row("v15", lambda: repr(-255 % 7))  # numeric % untouched
    row("v16", lambda: repr(5.5 % 2.0))  # numeric % untouched
    row("v17", lambda: repr("numeric-str-pct"))

else:
    raise SystemExit("unknown GH429_PROBE mode: " + MODE)
