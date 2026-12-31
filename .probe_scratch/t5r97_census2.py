# Census: read live dt_slots +0x8 for float32/int64/object families,
# dladdr-name them via the libpython-loaded numpy (loaded into our process).
import ctypes, hashlib
import numpy as np
so = np._core._multiarray_umath.__file__
print("so", so, hashlib.sha256(open(so,'rb').read()).hexdigest()[:16])

libd = ctypes.CDLL(None)
class Dl_info(ctypes.Structure):
    _fields_ = [("dli_fname", ctypes.c_char_p),("dli_fbase", ctypes.c_void_p),
                ("dli_sname", ctypes.c_char_p),("dli_saddr", ctypes.c_void_p)]
dladdr = libd.dladdr
dladdr.restype = ctypes.c_int
dladdr.argtypes = [ctypes.c_void_p, ctypes.POINTER(Dl_info)]

def relname(addr):
    i = Dl_info()
    ok = dladdr(ctypes.c_void_p(addr), ctypes.pointer(i))
    if ok and i.dli_fbase:
        base = i.dli_fbase
        tag = ""
        if i.dli_sname:
            tag = f"{i.dli_sname.decode()}+{hex(addr-i.dli_saddr)}"
        return f"{hex(addr)} rel={hex(addr-base)} {tag} ({i.dli_fname.decode().split('/')[-1]})"
    return hex(addr)

def dt_words(dtype_obj):
    addr = id(dtype_obj)
    ob_type = ctypes.c_void_p.from_address(addr + 8).value
    dt_slots = ctypes.c_void_p.from_address(ob_type + 0x3c8).value
    out = {}
    for off in (0x00, 0x08, 0x10, 0x18):
        out[off] = ctypes.c_void_p.from_address(dt_slots + off).value
    return ob_type, dt_slots, out

for fam in [np.float32, np.float64, np.int64, np.int8, np.bool_, np.dtype(object).type]:
    d = np.dtype(fam)
    ob_type, dt_slots, w = dt_words(d)
    print(f"--- {np.dtype(fam)} ob_type={hex(ob_type)} dt_slots={hex(dt_slots)}")
    for off, val in w.items():
        nm = relname(val) if val else "0"
        print(f"   [+{hex(off)}] = {nm}")

# call float32's is_known_scalar_type(meta, obj) with various inputs
f32 = np.float32(1.5)
arr32 = np.zeros((2,), dtype=np.float32)
i64 = np.int64(7)
pyf = 1.5
none_ = None
ob_type, dt_slots, w = dt_words(np.dtype(np.float32))
iks_addr = w[0x08]
print("f32 is_known_scalar_type addr:", relname(iks_addr))
iks = ctypes.CFUNCTYPE(ctypes.c_int, ctypes.c_void_p, ctypes.c_void_p)(iks_addr)
print("  (f32scalar):", iks(ob_type, id(f32)))
print("  (f32 ndarray):", iks(ob_type, id(arr32)))
print("  (int64 scalar):", iks(ob_type, id(i64)))
print("  (python float):", iks(ob_type, id(pyf)))
print("  (None):", iks(ob_type, id(none_)))
# also int64 family on float32 scalar
ob64, ds64, w64 = dt_words(np.dtype(np.int64))
iks64 = ctypes.CFUNCTYPE(ctypes.c_int, ctypes.c_void_p, ctypes.c_void_p)(w64[0x08])
print("int64 family addr:", relname(w64[0x08]))
print("  int64.is_known(f32 scalar):", iks64(ob64, id(f32)))
