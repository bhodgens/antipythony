import sys
sys.path.insert(0, "/Users/caimlas/.venv/lib/python3.14/site-packages")
import ctypes
import numpy as np
print("numpy", np.__version__)

def rd(addr, off):
    return ctypes.c_uint64.from_address(addr + off).value

def name_at(p):
    if not p:
        return None
    try:
        b = ctypes.c_char_p(p).value
        return b.decode("ascii", "replace") if b else None
    except Exception:
        return None

def dump(label, addr):
    w0 = rd(addr, 0)
    ob_type = rd(addr, 8)
    tn = name_at(rd(addr, 0x18))
    base = rd(addr, 0x100)
    mro = rd(addr, 0x158)
    base_name = name_at(rd(base, 0x18)) if base else None
    mro_size = rd(mro, 0x10) if mro else None
    print(f"{label}: addr={addr:#x} word0={w0:#x} ob_type={ob_type:#x} tp_name={tn!r}")
    print(f"  +0x100 tp_base={base:#x} name={base_name!r}")
    print(f"  +0x158 tp_mro={mro:#x} size={mro_size}")
    if mro and mro_size and 0 < mro_size <= 8:
        for i in range(mro_size):
            item = rd(mro, 0x20 + 8 * i)
            nm = name_at(rd(item, 0x18)) if item else None
            print(f"    mro[{i}]={item:#x} name={nm!r}")

t = np.dtypes.Float32DType
dump("Float32DType meta", id(t))
try:
    dump("np.float32 scalar class", id(np.float32))
except Exception as e:
    print("np.float32 dump fail:", e)
try:
    dump("np.int64 (PyLongArrType_Type?)", id(np.int64))
except Exception as e:
    print("np.int64 dump fail:", e)
print("A/B-DUMP-DONE")
