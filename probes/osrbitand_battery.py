# fused-loop leaf (osr-bitand): byte-exact battery for the bitwise typed
# op set + new admission shapes. Run under CPython 3.14 and the product on
# every config; outputs must be byte-identical.
import sys


def loop3d(cx, cy, iters):
    total = 0
    x = 0
    while x < 60:
        y = 0
        while y < 60:
            z = 0
            n = 0
            while z < iters:
                n += z * 2
                z += 1
            total += n & 255
            y += 1
        x += 1
    return total


def bitops(n):
    a = 0
    i = 0
    while i < n:
        a |= i * 3
        a ^= i & 7
        a &= 1048575
        i += 1
    return a


def bitor_big(n):
    acc = 0
    i = 0
    while i < n:
        acc |= i
        acc &= -8  # negative operand edge
        i += 1
    return acc


def band_negative(n):
    acc = -1
    i = 0
    while i < n:
        acc &= i * 1000003
        i += 1
    return acc


def bitxor_wide(n):
    acc = 576460752303423488  # 2^59: outside the smi band, inside i64
    i = 0
    while i < n:
        acc ^= 12345
        acc &= (1 << 62) - 1
        i += 1
    return acc


print(loop3d(0, 0, 120))
print(bitops(200000))
print(bitor_big(100000))
print(band_negative(100000))
print(bitxor_wide(100000))
