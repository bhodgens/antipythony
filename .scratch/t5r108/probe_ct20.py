import ctypes
libc = ctypes.CDLL(None)
def bind(fn, at, rt):
    fn.argtypes = at
    fn.restype = rt
malloc = libc.malloc
bind(malloc, (ctypes.c_void_p,), ctypes.c_void_p)
rw = libc.apx_read_words
bind(rw, (ctypes.c_void_p, ctypes.c_void_p, ctypes.c_void_p, ctypes.c_void_p), None)
buf = malloc(256)
addr = int(buf)
print("BUF", hex(addr))
# layout: [0]=addr arg [8]=unused... call read_words(0x1000, out=addr, got=addr+0x40, ok=addr+0x48)
rw(0x1000, addr, addr + 0x40, addr + 0x48)
print("OK1", int(malloc(0) or 0) is not None)
