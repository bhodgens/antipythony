base = None
# gptd10's base from [r82]: find it
import re, subprocess
out = subprocess.run(["grep", "-m1", "ob diag", "/tmp/r97_gptd10.txt"], capture_output=True, text=True).stdout
m = re.search(r"base=(0x[0-9a-f]+)", out)
base = int(m.group(1), 16)
print("base:", hex(base))
for w in [0x10ec41075, 0x10ec4107c, 0x10ec41084, 0x10ec4108a, 0x10ec41098, 0x10ec4109e, 0x10ec411d7]:
    print(hex(w), "rel", hex(w - base))
# known statics: PyFloat_Type etc are LIBPYTHON words, not numpy rels!
# kw0 rel = 0x19075... these are > image size 0x400000? 0x19075 < 0x400000 yes.
# numpy image text/data rels: 0x19075 region = ? check the symbol map:
# 0x1084c0 python_builtins..., 0x19000-ish is... _PyArray_DescrFromScalar?
# Actually these kw0 words are the KEYS' word0 = first 8 bytes of a TYPE
# object = its refcnt+immortal tag or type struct head. For type objects the
# first word is ob_refcnt (immortal = 0x7fffffffffffffff) — not 0x...075.
# A word0 of base+0x19075-STYLE pattern (odd, band-ish) = a FUNCTION POINTER
# — the key is a HEAP block whose word0 = a numpy fn pointer (the dtypemeta
# wrap products' word0=discover shape!). 0x19075 rel: discover=0xd1038,
# 0x19075 is a different fn. Which symbol lives at 0x19075?
# nm: _OBJECT_getitem = 0x17ea4? 0x19075... let's check nm output for 19070-19080.
