import ctypes, re
libc = ctypes.CDLL(None)
rw = libc.apx_read_words
rw.argtypes = (ctypes.c_void_p, ctypes.c_void_p, ctypes.c_void_p, ctypes.c_void_p)
rw.restype = None
print("TYPES", type(ctypes.c_void_p), repr(ctypes.c_void_p)[:60])
a = ctypes.c_void_p(0x1000)
print("A", repr(a)[:80], int(a.value))
