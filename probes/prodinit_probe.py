
import numpy as np
x = np.array((1.0, 2.0, 3.0, 4.0))
print("PRODINIT1", repr(x.prod(initial=1.0)))          # oracle 24.0
print("PRODFN_INIT1", repr(np.prod(x, initial=1.0)))   # oracle 24.0
print("MULRED_INIT1", repr(np.multiply.reduce(x, initial=1.0)))  # oracle 24.0
print("PRODINIT5", repr(np.prod((1.0, 2.0), initial=5.0)))  # oracle 10.0
print("SUMPLAIN", repr(x.sum()))                        # 10.0
print("NUMPYOK", np.__version__)
