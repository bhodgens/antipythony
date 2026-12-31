# decode the MISS key's identity:
# gptd8: base = 0x10ace8000, kw = 0x10adb91d7 -> rel = 0xd11d7
# kob = base+0x302468 = PyArrayDTypeMeta_Type -> the key IS a DTypeMeta
# object! The key rel 0xd11d7 sits INSIDE the discover fn region:
#   V243_DISCOVER = 0xd1038, discover_extent up to 0x200 (0xd1238)
# 0xd11d7 is ODD (low bit 1) — a TAGGED pointer? d11d6 even...
# 0xd11d7 - 1 = 0xd11d6? Even so it's inside discover+0x19e (mid-fn!).
# OR the key is a descr whose w0 is a FUNCTION pointer word (the walk-shell
# class: word0=discover-fn). kw0 rel = 0xd11d7 = discover(0xd1038)+0x19f.
# A key whose word0 = base+0xd11d7... hmm not the shell (shell word0=0xd1038).
# Decode: the key is a HEAP block (0xbd1d0f000, our-heap band) whose word0
# = base+0xd11d7 and ob_type = PyArrayDTypeMeta_Type. This is numpy's OWN
# half-applied WRAP META product (the R79/R80 wrong-class block: word0 =
# discover+delta from the wrap memcpy of proto+0x80 region words?).
print("key heap block with word0 = base+0xd11d7 (inside/near the discover fn region 0xd1038+0x19f)")
print("ob_type = PyArrayDTypeMeta_Type (rel 0x302468 verified)")
# So numpy is doing GetItemRef(gptd_dict, SOME_DTypeMeta_key) and the dict
# (our minted layout dict) doesn't carry that meta -> MISS(0) -> decline.
# On REAL numpy this lookup would hit when the meta was REGISTERED
# (MapPyTypeToDType registers TYPE objects, and DiscoverDTypeFromScalarType
# answers metas...). The r88 per-meta cast-dict lazy mint claims keys that
# are descr METAS (r88_lazy_meta_cast_dict(key)) — but ONLY in the
# mp-is-null branch, NOT the served branch (d classified OK, dict lookup
# runs, MISS -> 0). THE R98 LEVER: in the served-MISS branch, mirror the
# registration — for a key whose word0 is the discover-family fn word,
# insert the key -> its own meta/descr product? On real numpy the gptd dict
# maps pytype->dtype META. A DTypeMeta key that misses = the meta was never
# REGISTERED (registration happens in MapPyTypeToDType via OUR SetItem which
# served 40 rows into per-receiver dicts...). The receiver here was
# OUR DICT (rw0=0x1 served) — i.e. the gptd WORD points to a dict that does
# not carry the row: the 40 registrations went into OTHER dict instances.
# THE BUG SHAPE: gptd word re-armed EARLY (import start) into dict instance
# A; MapPyTypeToDType's SetItems re-armed into a LATER instance B; numpy's
# walk reads word A. Instance identity mismatch!
