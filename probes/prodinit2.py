
import numpy as np
x = np.array((1.0, 2.0, 3.0, 4.0))
e = np.array((), dtype=float)
print("MULRED_INIT1", repr(np.multiply.reduce(x, initial=1.0)))    # 24.0
print("EMPTYPROD", repr(np.multiply.reduce(e, initial=1.0)))       # oracle 1.0
print("SUM_INIT2", repr(np.add.reduce(x, initial=2.0)))            # oracle 12.0
print("MIN_INIT0", repr(np.minimum.reduce(x, initial=0.0)))        # oracle 0.0
print("MAX_INIT9", repr(np.maximum.reduce(x, initial=9.0)))        # oracle 9.0
print("NUMPYOK", np.__version__)
