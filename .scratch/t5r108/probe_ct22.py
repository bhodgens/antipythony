import ctypes, re, struct
libc = ctypes.CDLL(None)
def bind(fn, at, rt):
    fn.argtypes = at
    fn.restype = rt
malloc = libc.malloc
bind(malloc, (ctypes.c_void_p,), ctypes.c_void_p)
rw = libc.apx_read_words
bind(rw, (ctypes.c_void_p, ctypes.c_void_p, ctypes.c_void_p, ctypes.c_void_p), None)
buf = int(malloc(512))

def read_u64(a):
    # rw reads 8 bytes from a into buf; ok/got at buf+0x40/0x48; then string_at to view
    rw(a, buf, buf + 0x40, buf + 0x48)
    b = ctypes.string_at(buf, 8)
    okb = ctypes.string_at(buf + 0x48, 4)
    ok = struct.unpack('<i', okb)[0]
    if ok != 1:
        return None
    return struct.unpack('<Q', b)[0]

so = ctypes.CDLL("/Volumes/tmp/t5r64-venv/lib/python3.14/site-packages/numpy/_core/_multiarray_umath.cpython-314-darwin.so")
rp = repr(so.PyInit__multiarray_umath)
m = re.search(r'at 0x([0-9a-f]+)', rp)
init_addr = int(m.group(1), 16)
base = (init_addr - 0x135bcc) & ~0xfff
found = False
w=None
for _ in range(16):
    fd = base + 0x2f5470
    w = read_u64(fd)
    if w == 0x50000c0000000:
        found = True
        break
    base -= 0x1000
print("BASE", hex(base), "found", found)
if found:
    meta = read_u64(fd + 8)
    print("FLOAT_Descr meta", hex(meta) if meta else None)
    m3c8 = read_u64(meta + 0x3c8)
    print("dt_slots", hex(m3c8) if m3c8 else None)
    for i in range(16):
        v = read_u64(m3c8 + i*8)
        print(f"  +{i*8:#x} = {hex(v) if v is not None else None}")
