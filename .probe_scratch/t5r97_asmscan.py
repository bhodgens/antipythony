# R97 wave-3 target decode: read numpy's _populate_arrays_dict /
# set_typeinfo equivalents — find what populates
# __global_pytype_to_type_dict and with WHICH descr the float32 type row
# lands. Also decode PyArray_DescrFromScalar (the fallback arm).
import subprocess
ASM = "/tmp/t5r97_multarr.asm"
lines = open(ASM, errors="replace").read().splitlines()

# find the dict-populate writes: grep for the __global_pytype_to_type_dict literal in code
hits = [i for i, l in enumerate(lines) if "global_pytype_to_type_dict" in l]
print("literal refs:", len(hits))
for i in hits[:20]:
    print(lines[i])
