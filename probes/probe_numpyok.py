import numpy as np
x = np.ones((2, 2), dtype=np.float32)
print("NUMPYOK", np.__version__)
print("DTYPES", len([t for t in [np.dtype(n) for n in ('bool','int8','int16','int32','int64','uint8','uint16','uint32','uint64','float16','float32','float64','complex64','complex128','datetime64','timedelta64','str_')] if t is not None]))
