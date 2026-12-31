import os
WT = "/Volumes/tmp/apwt/t5r97"
p = os.path.join(WT, "crates/ap-ce/src/numpy_image.rs")
lines = open(p).read().splitlines()
import re
want = ["object_getitem", "object_setitem", "legacy_setitem", "known_scalar", "want", "pub fn", "discover()", "dtype_meta_type", "pylong_slots"]
for i, l in enumerate(lines):
    if "known" in l.lower() or "getitem" in l or "setitem" in l or "LEGACY_SETITEM" in l:
        print(i+1, l[:160])
