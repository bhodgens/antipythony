import ctypes, re
libc = ctypes.CDLL(None)
def bind(fn, at, rt):
    fn.argtypes = at
    fn.restype = rt
malloc = libc.malloc
bind(malloc, (ctypes.c_void_p,), ctypes.c_void_p)
rw = libc.apx_read_words
bind(rw, (ctypes.c_void_p, ctypes.c_void_p, ctypes.c_void_p, ctypes.c_void_p), None)

buf = malloc(64)
print("BUF", hex(int(buf)) if buf else None)
if buf:
    addr = int(buf)
    for i in range(2):
        # out slot: addr+i*8 ; got: addr+0x10+i*8 ; ok: addr+0x20+i*8
        rw(addr + i*8, addr + 0x10 + i*8, addr + 0x30 + i*8, 0)
