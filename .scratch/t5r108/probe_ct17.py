import ctypes
rw = ctypes.CDLL(None).apx_read_words
rw.argtypes = (ctypes.c_void_p, ctypes.c_void_p, ctypes.c_void_p, ctypes.c_void_p)
rw.restype = None
u = ctypes.c_ulong(0)
got = ctypes.c_ulong(0)
ok = ctypes.c_int(0)
a = ctypes.c_void_p(0x1000)
rw(a, ctypes.byref(u), ctypes.byref(got), ctypes.byref(ok))
print("OK", ok.value, "GOT", got.value, "U", u.value, type(u.value))
