import ctypes
libc = ctypes.CDLL(None)
rw = libc.apx_read_words
rw.argtypes = (ctypes.c_void_p, ctypes.c_void_p, ctypes.c_void_p, ctypes.c_void_p)
rw.restype = None
u = ctypes.c_ulong(0)
bu = ctypes.cast(ctypes.byref(u), ctypes.c_void_p)
print("CAST", repr(bu)[:80], int(bu.value) if bu.value else None)
got = ctypes.cast(ctypes.byref(ctypes.c_ulong(0)), ctypes.c_void_p)
