import numpy as np
x = np.array((1.0, 2.0, 3.0, 4.0))
print("MULREDUCE", repr(np.multiply.reduce(x)))
print("PROD_M", repr(x.prod()))
print("SUM_M", repr(x.sum()))
print("MIN_M", repr(x.min()))
print("MAX_M", repr(x.max()))
print("MEAN_M", repr(x.mean()))
print("DOT_M", repr(np.array((1.0,2.0)).dot(np.array((3.0,4.0)))))
kd = x.sum(keepdims=True)
print("KEEPDIMS_TYPE", type(kd).__name__)
try:
    print("KEEPDIMS", repr(kd), repr(kd.shape))
except Exception as ex:
    print("KEEPDIMS_ERR", type(ex).__name__, str(ex)[:60])
try:
    print("PRODINIT1", repr(x.prod(initial=1.0)))
except Exception as ex:
    print("PRODINIT1_ERR", type(ex).__name__, str(ex)[:80])
try:
    print("SUMKD", repr(x.sum(keepdims=True)))
except Exception as ex:
    print("SUMKD_ERR", type(ex).__name__, str(ex)[:60])
try:
    print("SUMINIT2", repr(x.sum(initial=2.0)))
except Exception as ex:
    print("SUMINIT2_ERR", type(ex).__name__, str(ex)[:80])
try:
    print("MININIT0", repr(x.min(initial=0.0)))
except Exception as ex:
    print("MININIT0_ERR", type(ex).__name__, str(ex)[:80])
try:
    print("MAXINIT9", repr(x.max(initial=9.0)))
except Exception as ex:
    print("MAXINIT9_ERR", type(ex).__name__, str(ex)[:80])
print("NUMPYOK", np.__version__)
