# T5 R97 census — is_known_scalar_type ground truth (oracle, live ctypes + dladdr)
# + product posture (from the R95/R96 census scripts' pattern)
import ctypes, hashlib, sys, os
import numpy as np

so = np._core._multiarray_umath.__file__
SHA = hashlib.sha256(open(so,'rb').read()).hexdigest()
print("so:", so)
print("sha256:", SHA)
assert SHA.startswith("700142ac"), "STOCK .so MISMATCH"

libd = ctypes.CDLL(None)
class Dl_info(ctypes.Structure):
    _fields_ = [("dli_fname", ctypes.c_char_p),("dli_fbase", ctypes.c_void_p),
                ("dli_sname", ctypes.c_char_p),("dli_saddr", ctypes.c_void_p)]
dladdr = libd.dladdr; dladdr.restype = ctypes.c_int
dladdr.argtypes = [ctypes.c_void_p, ctypes.POINTER(Dl_info)]

def relname(addr):
    i = Dl_info()
    ok = dladdr(ctypes.c_void_p(addr), ctypes.pointer(i))
    if ok and i.dli_fbase:
        tag = f"{i.dli_sname.decode()}+{hex(addr-i.dli_saddr)}" if i.dli_sname else ""
        return f"rel={hex(addr-i.dli_fbase)} {tag}"
    return hex(addr)

def dt_words(dtype_obj):
    addr = id(dtype_obj)
    ob_type = ctypes.c_void_p.from_address(addr + 8).value
    dt_slots = ctypes.c_void_p.from_address(ob_type + 0x3c8).value
    return ob_type, dt_slots

def obtype(o):
    return ctypes.c_void_p.from_address(id(o) + 8).value

FAMS = [np.float32, np.float64, np.int64, np.int8, np.uint8, np.bool_,
        np.dtype(object).type, np.dtype(str).type if hasattr(np,'str_') else np.str_]
print("\n== dt_slots +0x8 census per family ==")
for fam in FAMS:
    d = np.dtype(fam)
    ob, ds = dt_words(d)
    w8 = ctypes.c_void_p.from_address(ds + 8).value
    print(f"  {str(np.dtype(fam)):8s} +0x8 = {relname(w8) if w8 else '0 (UNWIRED)'}")

print("\n== signature (arm64 SysV: x0=meta arg (UNUSED by body), x1=scalar's ob_type; w0=npy_bool) ==")
pyf, pyi, pyb, pys = 1.5, 5, True, "s"
f32 = np.float32(1.5); arr32 = np.zeros((2,), dtype=np.float32)
families = {}
for fam in [np.float32, np.int64, np.dtype(object).type]:
    ob, ds = dt_words(np.dtype(fam))
    addr8 = ctypes.c_void_p.from_address(ds + 8).value
    fn = ctypes.CFUNCTYPE(ctypes.c_int, ctypes.c_void_p, ctypes.c_void_p)(addr8)
    key = str(np.dtype(fam))
    families[key] = fn
    print(f"  {key}.is_known_scalar_type(meta, X[+8]):")
    for name, o in [("python float", pyf), ("python int", pyi), ("python bool", pyb),
                    ("python str", pys), ("np.float32 scalar", f32),
                    ("np.float32 ndarray TYPE", arr32), ("NoneType", None)]:
        try:
            t = obtype(o)
        except Exception:
            t = obtype(type(None))
        print(f"    {name:24s} ob_type={hex(t)} -> {fn(ob, t)}")

print("\n== meta words at the probe site ==")
for fam in [np.float32, np.int64]:
    ob, ds = dt_words(np.dtype(fam))
    b8 = ctypes.c_void_p.from_address(ob + 0x3b8).value
    b0 = ctypes.c_void_p.from_address(ob + 0x3b0).value
    c8 = ctypes.c_void_p.from_address(ob + 0x3c8).value
    print(f"  {str(np.dtype(fam)):8s} meta={hex(ob)} [meta+0x3b8] scalar_type={relname(b8) if b8 else 0}")
    print(f"           [meta+0x3b0] type_num={hex(b0) if b0 else 0}   [meta+0x3c8] dt_slots={hex(c8)}")

print("\n== refcount words of the two +0x8 fns (immortal-tag class check) ==")
ob, ds = dt_words(np.dtype(np.float32))
a = ctypes.c_void_p.from_address(ds + 8).value
w0 = ctypes.c_int.from_address(a).value
print(f"  python_builtins_are_known_scalar_types w0(refcnt lo)={hex(w0 & 0xffffffff)} full={hex(w0)}")
