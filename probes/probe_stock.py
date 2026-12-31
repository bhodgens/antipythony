
import numpy as np
x = np.array((1.0, 2.0, 3.0, 4.0))
print("PRODINIT_U", repr(np.multiply.reduce(x, initial=1.0)))   # 24.0
print("EMPTYPROD", repr(np.multiply.reduce(np.array((), dtype=float), initial=1.0)))  # 1.0
print("SUM_M", repr(x.sum()))        # 10.0
print("DOT_M", repr(np.array((1.0,2.0)).dot(np.array((3.0,4.0)))))  # 11.0
print("MEAN_M", repr(x.mean()))      # 2.5
print("NUMPYOK", np.__version__)
