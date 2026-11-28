# L08 (memperf M3): IntVal native i128 fast-path compile-time fold probe.
# Constant-op chains must fold to the same literal the interpreter would
# produce: byte-exact output across small (i128 fast path), big (>i128
# digit-string), and cap-bound (no fold) magnitudes.
x0 = 1 + 2 * 3 - 4
print(x0)
x1 = ((((1 + 1) + 1) + 1) + 1)
print(x1)
x2 = (2 ** 10) * 4 - 100
print(x2)
x3 = 7 // 2, -7 // 2, 7 % -2, -7 % 3
print(x3)
x4 = 1 << 10, 1024 >> 3, -8 >> 1
print(x4)
x5 = 0xFF | 0x0F, 0xFF & 0x0F, 0xFF ^ 0x0F
print(x5)
x6 = 10 ** 0, 0 ** 2, 2 ** -2
print(x6)
x7 = -(-(5)), +(-5), ~5, ~(-5), not 5
print(x7)
x8 = 123456789012345678901234567890 + 1
print(x8)
x9 = 123456789012345678901234567890 * 2 - 111111111111111111111111111110
print(x9)
x10 = 2 ** 100
print(x10)
x11 = 2 ** 100 // 3, 2 ** 100 % 7
print(x11)
x12 = "ab" * 3, 3 * "cd"
print(x12)
x13 = 5 and 6, 0 or 7, not 0
print(x13)
x14 = 1 / 4, -1 / 4
print(x14)
x15 = 340282366920938463463374607431768211455 + 1
print(x15)
x16 = 1_000_000 + 2_000
print(x16)
x17 = 3.5 * 2, 1 + 2.0
print(x17)
# deep constant chain (compile-cost shape: many fold nodes)
x18 = 0 + 1 + 2 + 3 + 4 + 5 + 6 + 7 + 8 + 9 + 10 + 11 + 12 + 13 + 14 + 15
print(x18)
x19 = 100 - 1 - 2 - 3 - 4 - 5 - 6 - 7 - 8 - 9
print(x19)
x20 = 2 * 3 * 4 * 5 * 6 * 7
print(x20)
