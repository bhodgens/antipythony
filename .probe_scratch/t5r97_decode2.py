# THE DECODE:
# base = 0x10eb70000
# kw0 rels: 0xd1075..0xd109e and the MISS key 0xd11d7.
# V243_DISCOVER = 0xd1038. So ALL these key word0s are INSIDE the discover
# fn region (0xd1038 + 0x3d..0x66, + 0x19f for the MISS key)!
# These keys are HEAP BLOCKS whose word0 = base+discover+delta — the
# walk-shell/dtypemeta-WRAP-PRODUCT class (the R79/R80 wrong-class blocks:
# "word0=discover-fn" — here delta'd INTO discover's body, i.e. the wrap
# memcpy'd code-pointer-ish words from proto+0x80+delta).
# kob = PyArrayDTypeMeta_Type (rel 0x302468) — the key IS a dtypemeta
# product block. numpy is asking the gptd dict (which maps PYTYPE ->
# DTypeMeta on real numpy) for one of OUR-HEAP dtypemeta products... 
# WAIT — no: on real numpy the gptd dict keys are PYTYPE objects and the
# values are dtype METAS. numpy LOOKS UP with key = [obj+0x8] (the obj's
# TYPE). Here key = a HEAP BLOCK with word0 = discover+delta and
# ob_type = PyArrayDTypeMeta_Type. So [obj+0x8] (the obj's ob_type) IS the
# dtypemeta product. That's the half-applied wrap: the ARRAY object's
# ob_type word points at a heap dtypemeta WRAP product whose word0 is a
# garbage code pointer (discover+delta).
# On real numpy: the array's ob_type = the WRAPPED family META (a real
# dtypemeta whose +0x3c8 etc. are wired), and DiscoverDTypeAndShape's obj
# branch reads... hold on: at @0xd4c44-0xd4c50 the fallback FIRST compares
# [x20+0x8] against base+0x300408 = PyArray_Type == check! `adrp x8, 556;
# add x8, x8, #0x408` => 0x300000+0x408 = 0x300408. nm: PyArray_Type?
# If ob_type == PyArray_Type => 0xd4db0 (the ARRAY branch — answers the
# obj's own DESCR/meta directly, the accept band for ARRAYS!).
# OUR KEY: ob_type = PyArrayDTypeMeta_Type (the meta product) — NOT
# PyArray_Type. The obj here IS a descr/meta-typed block.
# rel of 0x300408 vs nm _PyArray_Type... PyArray_Type = 0x302468? no that's
# DTypeMeta. Check nm for 300408.
import subprocess
out = subprocess.run(["bash","-c","nm /Users/caimlas/.venv/lib/python3.14/site-packages/numpy/_core/_multiarray_umath.cpython-314-darwin.so | sort | awk '$1 >= \"0000000000030000\" && $1 <= \"0000000000030500\" {print}'"],capture_output=True,text=True).stdout
print(out)
