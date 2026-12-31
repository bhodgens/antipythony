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

def string_at(addr, n):
    # dlsym the real string_at via libc face: _string_at_addr is bound as PYFUNCTYPE - the vendored one lacks argtypes binding. Bind ours:
    sa = libc.string_at
    bind(sa, (ctypes.c_void_p, ctypes.c_void_p), ctypes.py_object)
    return sa(addr, n)

def read_u64(a):
    rw(a, buf, buf + 0x40, buf + 0x48)
    ok = string_at(buf + 0x48, 4)
    okv = struct.unpack('<i', ok)[0]
    if okv != 1:
        return None
    b = string_at(buf, 8)
    return struct.unpack('<Q', b)[0]

so = ctypes.CDLL("/Volumes/tmp/t5r64-venv/lib/python3.14/site-packages/numpy/_core/_multiarray_umath.cpython-314-darwin.so")
rp = repr(so.PyInit__multiarray_umath)
m = re.search(r'at 0x([0-9a-f]+)', rp)
init_addr = int(m.group(1), 16)
base = (init_addr - 0x135bcc) & ~0xfff
found = False
for _ in range(16):
    fd = base + 0x2f5470
    if read_u64(fd) == 0x50000c0000000:
        found = True
        break
    base -= 0x1000
print("BASE", hex(base), "found", found)
if found:
    meta = read_u64(fd + 8)
    print("meta", hex(meta) if meta else None)
    m3c8 = read_u64(meta + 0x3c8)
    print("dt_slots", hex(m3c8) if m3c8 else None)
    for i in range(16):
        v = read_u64(m3c8 + i*8)
        print(f"  +{i*8:#x} = {hex(v) if v is not None else None}")
