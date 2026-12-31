import numpy as np
m = np.multiply
print("UFUNC_TOKEN", repr(m), type(m).__name__, getattr(m, '__name__', '?'))
print("REDUCE_ATTR", repr(type(m).reduce) if hasattr(type(m), 'reduce') else '?')
x = np.array((1.0, 2.0))
print("TRY", repr(np.multiply.reduce(x, initial=1.0)))
