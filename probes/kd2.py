import numpy as np
x = np.array((1.0, 2.0, 3.0, 4.0))
kd = np.add.reduce(x, keepdims=True)
print("KDR_TYPE", type(kd).__name__)
try:
    print("KDR_SHAPE", repr(kd.shape), repr(kd))
except Exception as ex:
    print("KDR_ERR", type(ex).__name__, str(ex)[:80])
