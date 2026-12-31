import ctypes, re
libc = ctypes.CDLL(None)
rw = libc.apx_read_words
# bind argtypes per the v0 face: pointer, pointer, pointer, pointer
try:
    rw.argtypes = [ctypes.c_void_p, ctypes.c_void_p, ctypes.c_void_p, ctypes.c_void_p]
    rw.restype = None
    print("ARGTYPES-BOUND")
except Exception as ex:
    print("AT-ERR", type(ex).__name__, str(ex)[:120])

def read_words(addr, n):
    res = []
    for i in range(n):
        u = ctypes.c_ulong(0)
        got = ctypes.c_ulong(0)
        ok = ctypes.c_int(0)
        rw(ctypes.c_void_p(addr + i*8), ctypes.byref(u), ctypes.byref(got), ctypes.byref(ok))
        if ok.value != 1:
            return None
        res.append(u.value)
    return res

so = ctypes.CDLL("/Volumes/tmp/t5r64-venv/lib/python3.14/site-packages/numpy/_core/_multiarray_umath.cpython-314-darwin.so")
rp = repr(so.PyInit__multiarray_umath)
m = re.search(r'at 0x([0-9a-f]+)', rp)
init_addr = int(m.group(1), 16)
base = (init_addr - 0x135bcc) & ~0xfff
found = False
for _ in range(16):
    fd = base + 0x2f5470
    w = read_words(fd, 2)
    if w and w[0] == 0x50000c0000000:
        found = True
        break
    base -= 0x1000
print("BASE", hex(base), "found", found)
if found:
    print("FLOAT_Descr", [hex(x) for x in w])
    meta = w[1]
    m3c8 = read_words(meta + 0x3c8, 1)
    print("dt_slots", hex(m3c8[0]) if m3c8 else None)
    slots = m3c8[0]
    sw = read_words(slots, 16)
    print("slots words", [f"+{i*8:#x}={hex(x)}" for i,x in enumerate(sw)] if sw else None)
