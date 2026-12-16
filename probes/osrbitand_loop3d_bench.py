# osr-bitand bench shape: loop3d cold single-call (the campaign discipline,
# leaves 5+12 verdict table), 3M inner iterations equivalent to the
# consolidated-bench loop3d shape.
import sys

def bench_mandel(cx, cy, iters):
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

print(bench_mandel(0, 0, 833))  # 60*60*833 ~= 3M inner iterations
