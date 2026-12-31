# R97 wave-3 census, SAFE variant: no PyObject_Repr/AsUTF8 on foreign
# descrs (the repr walk segfaults on numpy internals). Only tp_name reads
# through ctypes with guards + PyDict_Size.
import ctypes
import numpy as np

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
ob, ds = dt_words(np.dtype(np.float32))
w8 = ctypes.c_void_p.from_address(ds + 8).value
i = Dl_info(); dladdr(ctypes.c_void_p(w8), ctypes.pointer(i))
base = i.dli_fbase
print("base =", hex(base))

dict_static = base + 0x32c9c8
dict_ptr = ctypes.c_void_p.from_address(dict_static).value
print("gptd static @+0x32c9c8 ->", hex(dict_ptr) if dict_ptr else 0)

PyDict_Size = ctypes.pythonapi.PyDict_Size
PyDict_Size.restype = ctypes.c_ssize_t
PyDict_Size.argtypes = [ctypes.c_void_p]
PyDict_Next = ctypes.pythonapi.PyDict_Next
PyDict_Next.restype = ctypes.c_int
PyDict_Next.argtypes = [ctypes.c_void_p, ctypes.POINTER(ctypes.c_ssize_t),
                        ctypes.POINTER(ctypes.c_void_p), ctypes.POINTER(ctypes.c_void_p)]

def read_cstr_safe(addr, maxlen=48):
    try:
        b = ctypes.c_char_p(addr)  # only if we know it's valid; guard with try
        return b.value[:maxlen]
    except Exception:
        return None

if dict_ptr:
    n = PyDict_Size(dict_ptr)
    print("PyDict_Size:", n)
    pos = ctypes.c_ssize_t(0)
    k = ctypes.c_void_p(); v = ctypes.c_void_p()
    rows = []
    while PyDict_Next(dict_ptr, ctypes.byref(pos), ctypes.byref(k), ctypes.byref(v)):
        kv = k.value; vv = v.value
        ktp = ctypes.c_void_p.from_address(kv + 8).value if kv else 0
        vtp = ctypes.c_void_p.from_address(vv + 8).value if vv else 0
        # tp_name: [type+0x18 ob_type... no — PyTypeObject tp_name at +0x18 (3.13+ layout: +0x18)
        kname = None
        try:
            kname_ptr = ctypes.c_void_p.from_address(ktp + 0x18).value
            kname = read_cstr_safe(kname_ptr)
        except Exception:
            pass
        vname = None
        try:
            vname_ptr = ctypes.c_void_p.from_address(vtp + 0x18).value
            vname = read_cstr_safe(vname_ptr)
        except Exception:
            pass
        # descr type_num at +0x1c if v is a descr
        vtnum = None
        try:
            vtnum = ctypes.c_int.from_address(vv + 0x1c).value
        except Exception:
            pass
        rows.append((hex(kv) if kv else 0, relname(ktp), kname, relname(vtp), vname, vtnum))
    for r in rows:
        print("  key=%s %s tp_name=%s -> val=%s tp_name=%s type_num=%s" % r)
