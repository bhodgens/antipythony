import ctypes, re
libc = ctypes.CDLL(None)
def bind(fn, at, rt):
    fn.argtypes = at
    fn.restype = rt
malloc = libc.malloc
bind(malloc, (ctypes.c_void_p,), ctypes.c_void_p)
rw = libc.apx_read_words
bind(rw, (ctypes.c_void_p, ctypes.c_void_p, ctypes.c_void_p, ctypes.c_void_p), None)
buf = int(malloc(512))

def read_words(addr, n):
    res = []
    for i in range(n):
        rw(addr + i*8, buf + (i%8)*8, buf + 0x40, buf + 0x48)
        ok = read_u64(buf + 0x48)
        if ok != 1:
            return None
        res.append(read_u64(buf + (i%8)*8))
    return res

def read_u64(a):
    rw(a, buf + 0x100, buf + 0x140, buf + 0x148)
    if read_u64_raw(buf + 0x148) != 1:
        return 0
    return read_u64_raw(buf + 0x100)

def read_u64_raw(a):
    # nested: reuse slots far away
    rw(a, buf + 0x180, buf + 0x1c0, buf + 0x1c8)
    okv = read_slow(buf + 0x1c8)
    if okv != 1:
        return 0
    return read_slow(buf + 0x180)

def read_slow(a):
    # iterative reader using distinct slots: call rw once more into far slots via rw itself is recursive...
    return _slow.get(a, 0)

_slow = {}
print("THIS-APPROACH-RECURSES; use simple single-word read")
