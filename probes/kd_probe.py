
import numpy as np
x = np.array((1.0, 2.0, 3.0, 4.0))
kd = x.sum(keepdims=True)
print("KD_TYPE", type(kd).__name__)
try:
    print("KD_SHAPE", repr(kd.shape))
except Exception as ex:
    print("KD_SHAPE_ERR", type(ex).__name__, str(ex)[:60])
print("KD_VAL", repr(kd))
