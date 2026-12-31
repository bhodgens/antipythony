# R97 wave-3 census: on the ORACLE, read the
# __global_pytype_to_type_dict contents (base+0x32c9c8 -> [+0x9c8] pointer
# = 0x32d390): key -> value via PyDict_Next, dladdr/tp_name-name the keys.
import ctypes, sys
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

so = np._core._multiarray_umath.__file__
# find load base via any code addr... use the dtypemeta approach: read a
# descr's meta and walk to base? Simpler: scan our known statics:
# [FLOAT descr meta +0x3c8] etc. Instead, derive base from a dladdr of a
# function we know: use the is_known fn word from float32's dt_slots.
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
print("global_pytype_to_type_dict static @+0x32c9c8 ->", hex(dict_ptr) if dict_ptr else 0)

# PyDict layout (CPython 3.14 compact): walk via PyDict_Next? simpler: use
# python-level: the dict is a PyObject; use ctypes PyDict_Size via libpython
PyDict_Size = ctypes.pythonapi.PyDict_Size
PyDict_Size.restype = ctypes.c_ssize_t
PyDict_Size.argtypes = [ctypes.c_void_p]
PyDict_Next = ctypes.pythonapi.PyDict_Next
PyDict_Next.restype = ctypes.c_int
PyDict_Next.argtypes = [ctypes.c_void_p, ctypes.POINTER(ctypes.c_ssize_t),
                        ctypes.POINTER(ctypes.c_void_p), ctypes.POINTER(ctypes.c_void_p)]
PyRepr = ctypes.pythonapi.PyObject_Repr
PyRepr.restype = ctypes.c_void_p
PyRepr.argtypes = [ctypes.c_void_p]
PyUnicode_AsUTF8 = ctypes.pythonapi.PyUnicode_AsUTF8
PyUnicode_AsUTF8.restype = ctypes.c_char_p
PyUnicode_AsUTF8.argtypes = [ctypes.c_void_p]
Py_DecRef = ctypes.pythonapi.Py_DecRef

if dict_ptr:
    n = PyDict_Size(dict_ptr)
    print("PyDict_Size:", n)
    pos = ctypes.c_ssize_t(0)
    k = ctypes.c_void_p(); v = ctypes.c_void_p()
    while PyDict_Next(dict_ptr, ctypes.byref(pos), ctypes.byref(k), ctypes.byref(v)):
        kr = PyRepr(k); vr = PyRepr(v)
        ks = PyUnicode_AsUTF8(kr) if kr else b"?"
        vs = PyUnicode_AsUTF8(vr) if vr else b"?"
        # tp_name of key
        ktp = ctypes.c_void_p.from_address(k.value + 8).value if k.value else 0
        vtp = ctypes.c_void_p.from_address(v.value + 8).value if v.value else 0
        print(f"  key={ks.decode()[:40]!r} ({relname(ktp)}) -> val={vs.decode()[:50]!r} ({relname(vtp)})")
        if kr: Py_DecRef(kr)
        if vr: Py_DecRef(vr)
else:
    print("DICT POINTER NULL on the oracle?!")
