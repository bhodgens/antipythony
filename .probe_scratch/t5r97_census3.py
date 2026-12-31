import ctypes
import numpy as np
so = np._core._multiarray_umath.__file__
libd = ctypes.CDLL(None)
class Dl_info(ctypes.Structure):
    _fields_ = [("dli_fname", ctypes.c_char_p),("dli_fbase", ctypes.c_void_p),
                ("dli_sname", ctypes.c_char_p),("dli_saddr", ctypes.c_void_p)]
dladdr = libd.dladdr; dladdr.restype = ctypes.c_int; dladdr.argtypes=[ctypes.c_void_p, ctypes.POINTER(Dl_info)]
def base_of(addr):
    i = Dl_info(); ok = dladdr(ctypes.c_void_p(addr), ctypes.pointer(i))
    return i.dli_fbase if ok else None
def dt_words(dtype_obj):
    addr = id(dtype_obj)
    ob_type = ctypes.c_void_p.from_address(addr + 8).value
    dt_slots = ctypes.c_void_p.from_address(ob_type + 0x3c8).value
    return ob_type, dt_slots
ob, ds = dt_words(np.dtype(np.float32))
iks = ctypes.c_void_p.from_address(ds + 8).value
base = base_of(iks)
fn = ctypes.CFUNCTYPE(ctypes.c_int, ctypes.c_void_p, ctypes.c_void_p)(iks)
meta = ob
print("fn rel:", hex(iks-base))
# correct ABI: x1 = the SCALAR's ob_type pointer (fn compares x1 to type words directly)
f32 = np.float32(1.5); pyf = 1.5; pyi = 5; pyl = "s"; arr32 = np.zeros((2,), dtype=np.float32)
def obtype(o):
    return ctypes.c_void_p.from_address(id(o) + 8).value
print("f32scalar ob_type fn:", fn(meta, obtype(f32)))
print("python float:", fn(meta, obtype(pyf)))
print("python int:", fn(meta, obtype(pyi)))
print("python bool:", fn(meta, obtype(True)))
print("python str:", fn(meta, obtype(pyl)))
print("ndarray type:", fn(meta, obtype(arr32)))
# int64 family
ob64, ds64 = dt_words(np.dtype(np.int64))
iks64a = ctypes.c_void_p.from_address(ds64 + 8).value
fn64 = ctypes.CFUNCTYPE(ctypes.c_int, ctypes.c_void_p, ctypes.c_void_p)(iks64a)
print("int64 fn rel:", hex(iks64a-base))
print("int64.is_known(int scalar):", fn64(ob64, obtype(pyi)))
print("int64.is_known(float scalar):", fn64(ob64, obtype(pyf)))
# float64 family (should be same as f32: python_builtins)
obd, dsd = dt_words(np.dtype(np.float64))
print("f64 +0x8 rel:", hex(ctypes.c_void_p.from_address(dsd+8).value - base))
# object family
obo, dso = dt_words(np.dtype(object))
print("object +0x8 rel:", hex(ctypes.c_void_p.from_address(dso+8).value - base))
