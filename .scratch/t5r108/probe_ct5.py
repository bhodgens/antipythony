import ctypes, re
libc = ctypes.CDLL(None)
rw = libc.apx_read_words

def read_words(addr, n):
    out = (ctypes.c_ulong * n)()
    got = ctypes.c_ulong(0)
    ok = ctypes.c_int(0)
    rw(ctypes.c_ulong(addr), out, ctypes.byref(got), ctypes.byref(ok))
    if ok.value != 1:
        return None
    return [out[i] for i in range(got.value)]

so = ctypes.CDLL("/Volumes/tmp/t5r64-venv/lib/python3.14/site-packages/numpy/_core/_multiarray_umath.cpython-314-darwin.so")
rp = repr(so.PyInit__multiarray_umath)
m = re.search(r'at 0x([0-9a-f]+)', rp)
init_addr = int(m.group(1), 16)
base = init_addr - 0x135bcc
print("INIT", hex(init_addr), "BASE", hex(base), "page-aligned", base & 0xfff == 0)
# FLOAT_Descr at base+0x2f5470
fd = base + 0x2f5470
w = read_words(fd, 4)
print("FLOAT_Descr words", [hex(x) for x in w] if w else None)
meta = w[1]
w2 = read_words(meta, 8)
print("meta words0-8", [hex(x) for x in w2] if w2 else None)
m3c8 = read_words(meta + 0x3c8, 1)
print("meta+3c8 (dt_slots)", hex(m3c8[0]) if m3c8 else None)
slots = m3c8[0]
sw = read_words(slots, 16)
print("f32_slots words", [f"+{i*8:#x}={hex(x)}" for i,x in enumerate(sw)] if sw else None)
