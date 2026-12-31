import ctypes, hashlib, os, sys
import numpy as np
so = np._core._multiarray_umath.__file__
print("so", so, hashlib.sha256(open(so,'rb').read()).hexdigest()[:16])
libd = ctypes.CDLL(None)
dlsym = libd.dlsym; dlsym.restype = ctypes.c_void_p; dlsym.argtypes=[ctypes.c_void_p, ctypes.c_char_p]
lib = ctypes.PyDLL(so)
handle = lib._handle
for sym in (b"PyDataType_ISEXTENDED", b"PyArray_GetCastSafety", b"PyArray_DescrFromType", b"_PyArray_GetBuf", b"PyArray_Type"):
    a = dlsym(handle, sym)
    print(sym, hex(a) if a else None)
