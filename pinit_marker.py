import numpy as np
x = np.array((1.0, 2.0, 3.0, 4.0))
print("MULINIT1", repr(np.multiply.reduce(x, initial=1.0)))
print("ADDINIT2", repr(np.add.reduce(x, initial=2.0)))
print("MININIT0", repr(np.minimum.reduce(x, initial=0.0)))
print("MAXINIT9", repr(np.maximum.reduce(x, initial=9.0)))
