# bench shapes: the gh#352 arith/loop slice, function-local (JIT-routed
# through a def — module-level loops never reach tier-1).
import sys

def bench_intsum(n):
    total = 0
    i = 0
    while i < n:
        total += i
        i += 1
    return total

def bench_intmul(n):
    total = 0
    i = 0
    while i < n:
        total += i * 3
        i += 1
    return total

def bench_mandel(cx, cy, iters):
    # scalar inner loop, int-ish arithmetic on iter counter (floats excluded
    # from A-4 P1; this shape measures loop/arith floor)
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

def bench_widen(n):
    acc = 576460752303423488  # 2^59: outside the smi band, inside i64
    j = 0
    while j < n:
        acc += 1000000
        j += 1
    return acc

def bench_divmod(n):
    total = 0
    i = 1
    while i <= n:
        total += i // 3
        total += i % 7
        i += 1
    return total

print(bench_mandel(0, 0, 120))
print(bench_mandel(0, 0, 120))
print(bench_mandel(0, 0, 120))
print(bench_mandel(0, 0, 120))
print(bench_mandel(0, 0, 120))
print(bench_mandel(0, 0, 120))
print(bench_mandel(0, 0, 120))
print(bench_mandel(0, 0, 120))
print(bench_mandel(0, 0, 120))
print(bench_mandel(0, 0, 120))
print(bench_mandel(0, 0, 120))
