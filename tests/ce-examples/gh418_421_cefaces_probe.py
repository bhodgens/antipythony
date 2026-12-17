# gh418_421_cefaces_probe.py — driver for the gh #418-#421 ce face
# battery (the probe-ce-1 cefaces.c sweep battery, landed as the
# differential gate; runs byte-identical under antipythony and CPython).
import sys

sys.path.insert(0, ".")
import cefaces as c


def p(tag, fn, *args):
    try:
        print(tag, fn(*args))
    except Exception as e:
        print(tag, "EXC", type(e).__name__, str(e))


# ---- A: capsule ----
p("A1", c.a_getctx)
p("A2", c.a_setctx_over)
p("A3", c.a_names)
p("A4", c.a_wrongname)
p("A5", c.a_invalid)
p("A6", c.a_null_ctor)
p("A7", c.a_dtor_swap)

# ---- B: PyUnicode_Format ----
p("B1", c.b_fmt1, "%s!", "plain")
p("B2", c.b_fmt1, "%r", "quoted")
p("B3", c.b_fmt1, "%f", 3.14159)
p("B4", c.b_fmt1, "%e", 12345.678)
p("B5", c.b_fmt1, "%g", 0.0001234)
p("B6", c.b_fmt1, "%g", 123456789.0)
p("B7", c.b_fmtt, "%c%c", (65, 66))
p("B8", c.b_fmtt, "100%% %s", ("done",))
p("B9", c.b_fmtt, "[%5s]", ("ab",))
p("B10", c.b_fmtt, "[%-5s]", ("ab",))
p("B11", c.b_fmtt, "[%05d]", (42,))
p("B12", c.b_fmtt, "[%.3f]", (3.14159,))
p("B13", c.b_fmtt, "[%8.2f]", (3.14159,))
p("B14", c.b_fmt1, "%s", None)
p("B15", c.b_fmt1, "%d", 42)
p("B16", c.b_fmtt, "%s and %s", ("x", "y"))
p("B17", c.b_mapping, "%(a)s-%(b)d", {"a": "k", "b": 7})
p("B18", c.b_fmtt, "%s %d", ("only-str",))
p("B19", c.b_fmtt, "%d %d", (1,))

# ---- C: list/dict/tuple ----
p("C1", c.c_list_ops)
p("C2", c.c_list_getitem_neg)
p("C3", c.c_dict_wrongkey)
p("C4", c.c_dict_overwrite)
p("C5", c.c_list_wrongrecv)
p("C6", c.c_tuple_oob, (1, 2, 3), 3)
p("C7", c.c_tuple_oob, (1, 2, 3), -1)
p("C8", c.c_list_setitem_oob, [1, 2], 3, 9)
p("C9", c.c_list_setitem_oob, [1, 2], -1, 9)
p("C10", c.c_tuple_setitem_rc, (5, 6))
p("C11", c.c_tuple_oob, (1, 2, 3), 1)

# ---- D: PyErr ----
p("D1", c.d_roundtrip)
p("D2", c.d_norm_mismatch, TypeError("type-msg"))
p("D3", c.d_matches, IndexError("g"))
p("D4", c.d_getraised)
p("D5", c.d_noerr)

print("DONE")
