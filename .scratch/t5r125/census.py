import numpy as np
print("NUMPY-OK", np.__version__)
m = np.array([[1.0, 2.0], [3.0, 4.0]])
x = np.array([1.0, 2.0])
print("SHAPE", m.shape)
print("MATMUL", repr(m @ m))
ops = {}
try:
    v = x.sum(); ops["x.sum"] = repr(v)
except Exception as e:
    ops["x.sum"] = "ERR " + type(e).__name__ + ": " + str(e)[:120]
try:
    v = m.sum(); ops["m.sum"] = repr(v)
except Exception as e:
    ops["m.sum"] = "ERR " + type(e).__name__ + ": " + str(e)[:120]
try:
    v = m.sum(keepdims=True); ops["m.sum_keepdims"] = repr(v)
except Exception as e:
    ops["m.sum_keepdims"] = "ERR " + type(e).__name__ + ": " + str(e)[:120]
try:
    v = m.prod(); ops["m.prod"] = repr(v)
except Exception as e:
    ops["m.prod"] = "ERR " + type(e).__name__ + ": " + str(e)[:120]
try:
    v = m[0][0]; ops["m[0][0]"] = repr(v)
except Exception as e:
    ops["m[0][0]"] = "ERR " + type(e).__name__ + ": " + str(e)[:120]
try:
    v = x.astype(np.float32); ops["astype"] = repr(v.dtype)
except Exception as e:
    ops["astype"] = "ERR " + type(e).__name__ + ": " + str(e)[:120]
try:
    v = x.mean(); ops["x.mean"] = repr(v)
except Exception as e:
    ops["x.mean"] = "ERR " + type(e).__name__ + ": " + str(e)[:120]
try:
    v = x.max(); ops["x.max"] = repr(v)
except Exception as e:
    ops["x.max"] = "ERR " + type(e).__name__ + ": " + str(e)[:120]
try:
    v = x.argmax(); ops["x.argmax"] = repr(v)
except Exception as e:
    ops["x.argmax"] = "ERR " + type(e).__name__ + ": " + str(e)[:120]
try:
    v = x + 1.0; ops["x+1"] = repr(v)
except Exception as e:
    ops["x+1"] = "ERR " + type(e).__name__ + ": " + str(e)[:120]
try:
    v = x * x; ops["x*x"] = repr(v)
except Exception as e:
    ops["x*x"] = "ERR " + type(e).__name__ + ": " + str(e)[:120]
for k in ops:
    print("CENSUS", k, "->", ops[k])
