# Decode: gptdword=0x0 means [base+common_cache+0x9c8] reads 0 at these
# crossings?? But the oracle census showed the static holds a dict pointer.
# Check gptd_dict_word math: cell = base + common_cache + 0x9c8.
# numpy_image::common_cache() = V243_COMMON_CACHE = 0x32c9c8 (the STATIC
# address). The disasm: `adrp x8, 600; add x8, x8, #0x408` gives
# x8 = 0x32c408?? No — adrp x8, 600 => 0x32c000; then ldr x0, [x8, #0x9c8]
# => 0x32c9c8. So the STATIC ADDRESS IS 0x32c9c8 and the DICT POINTER is
# stored AT 0x32c9c8 — NOT at 0x32c9c8+0x9c8!
# My gptd_dict_word() read base+0x32c9c8+0x9c8 = base+0x33d390 — WRONG CELL.
# That's why 0x0.
print("gptd_dict_word() bug: the dict pointer cell IS base+0x32c9c8 (common_cache itself),")
print("not common_cache+0x9c8. The disasm: adrp x8,600; ldr x0,[x8,#0x9c8] => x8=0x32c000, addr=0x32c9c8.")
print("Fix: gptd_dict_word() := read_unaligned(base + common_cache()).")
