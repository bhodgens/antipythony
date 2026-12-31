import numpy as np
x = np.array((1.0, 2.0, 3.0, 4.0))
print("MARKER", repr(np.multiply.reduce(x, initial=1.0)))
print("METHOD", repr(x.prod(initial=1.0)))
