# Census: dt_slots+0x8 is_known_scalar_type on the oracle (numpy 2.4.3)
# 1) dladdr-name the word at +0x8 for several families (float32, int64, object)
# 2) signature probe: call it with float32 scalar / float32 ndarray / int
# 3) verify never-clobber target words on our walk-slots shell read 0 there
import ctypes, sys, os
import numpy as np
print("numpy", np.__version__, "python", sys.version.split()[0])

so_path = np.core._multiarray_umath.__file__
so_path = os.path.realpath(so_path)
import hashlib
h = hashlib.sha256(open(so_path,'rb').read()).hexdigest()
print("so:", so_path)
print("sha256:", h)

lib = ctypes.CDLL(so_path)
base = ctypes.cast(lib._multiarray_umath, ctypes.c_void_p).value  # not the load base; use dladdr instead

# Use dladdr to get load base of the .so: take address of a known export and query dladdr
libd = ctypes.CDLL(None)  # libSystem: dladdr
dladdr = libd.dladdr
dladdr.restype = ctypes.c_int
dladdr.argtypes = [ctypes.c_void_p, ctypes.POINTER(ctypes.c_void_p*4)]

def dladdr_base(fnptr):
    info = (ctypes.c_void_p*4)()
    ok = dladdr(fnptr, ctypes.pointer(info))
    return ok, info

# seed export: PyArray_GetCastSafety or any symbol; use np float64 type num fn — use 'PyArray_Type' via module handle
# Easiest: address of numpy's own function object? Use ctypes: take the address of np.arange.__cfunction__? Simpler: use dlsym on the lib for a known export
dlsym = libd.dlsym
dlsym.restype = ctypes.c_void_p
dlsym.argtypes = [ctypes.c_void_p, ctypes.c_char_p]
RTLD_DEFAULT = ctypes.c_void_p(0)
lib._handle = lib._handle  # CDLL has _handle on CPython
handle = lib._handle
addr_multiarray = dlsym(handle, b"_multiarray_umath")
print("_multiarray_umath dlsym:", hex(addr_multiarray) if addr_multiarray else None)

# Get load base via dladdr of that symbol
class Dl_info(ctypes.Structure):
    _fields_ = [("dli_fname", ctypes.c_char_p),
                ("dli_fbase", ctypes.c_void_p),
                ("dli_sname", ctypes.c_char_p),
                ("dli_saddr", ctypes.c_void_p)]
dladdr2 = libd.dladdr
dladdr2.restype = ctypes.c_int
dladdr2.argtypes = [ctypes.c_void_p, ctypes.POINTER(Dl_info)]

info = Dl_info()
ok = dladdr2(ctypes.c_void_p(addr_multiarray), ctypes.pointer(info))
base = info.dli_fbase
print("dladdr ok", ok, "fbase", hex(base), "sname", info.dli_sname, "saddr", hex(info.dli_saddr))

def relname(addr):
    i = Dl_info()
    ok = dladdr2(ctypes.c_void_p(addr), ctypes.pointer(i))
    if ok and i.dli_sname:
        return f"{i.dli_sname.decode()} +{hex(addr - i.dli_saddr)}"
    return hex(addr) + (f" rel={hex(addr-base)}" if addr>base else "")

# read dt_slots for a family via descr -> ob_type -> meta -> +0x3c8
def read_words(dtype_obj, count=6):
    addr = id(dtype_obj)
    descr = ctypes.c_void_p(addr)
    ob_type = ctypes.c_void_p.from_address(addr + 8).value
    dt_slots = ctypes.c_void_p.from_address(ob_type + 0x3c8).value
    return ob_type, dt_slots

for fam in [np.float32, np.float64, np.int64, np.dtype(object).type, np.int8]:
    d = np.dtype(fam)
    ob_type, dt_slots = read_words(d)
    words = []
    for off in (0x00, 0x08, 0x10, 0x18, 0x20):
        w = ctypes.c_void_p.from_address(dt_slots + off).value
        words.append((hex(off), w, relname(w) if w else "0"))
    print(f"family {fam}: ob_type={hex(ob_type)} dt_slots={hex(dt_slots)}")
    for off, w, nm in words:
        print(f"   [{off}] = {hex(w) if w else 0}  {nm}")

# signature probe: is_known_scalar_type(meta, obj) -> int (npy_bool)
f32 = np.float32(1.5)
arr32 = np.zeros((2,), dtype=np.float32)
ob_type, dt_slots = read_words(np.dtype(np.float32))
iks = ctypes.CFUNCTYPE(ctypes.c_int, ctypes.c_void_p, ctypes.c_void_p)(ctypes.c_void_p.from_address(dt_slots+8).value)
meta = ob_type
print("is_known_scalar_type(float32 scalar):", iks(meta, id(f32)))
print("is_known_scalar_type(float32 ndarray):", iks(meta, id(arr32)))
print("is_known_scalar_type(python float):", iks(meta, id(1.5)))
print("is_known_scalar_type(None):", iks(meta, id(None)))
