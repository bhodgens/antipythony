import ctypes
rw = ctypes.CDLL(None).apx_read_words
rw.argtypes = (ctypes.c_void_p, ctypes.c_void_p, ctypes.c_void_p, ctypes.c_void_p)
rw.restype = None
print("ARGS", repr(rw.argtypes)[:100], type(rw.argtypes))
n = 2
rng = range(n)
print("RANGE-TYPE", type(rng))
for i in rng:
    print("i", i)
