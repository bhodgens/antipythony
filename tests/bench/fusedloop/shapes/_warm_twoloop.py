import sys

def bench_twoloop(n):
    s = 0
    for i in range(n):
        s += i
    for j in range(n):
        s += j
    return s

print(bench_twoloop(10000))
print(bench_twoloop(10000))
print(bench_twoloop(10000))
print(bench_twoloop(10000))
print(bench_twoloop(10000))
print(bench_twoloop(10000))
print(bench_twoloop(10000))
print(bench_twoloop(10000))
print(bench_twoloop(10000))
print(bench_twoloop(10000))
print(bench_twoloop(1500000))
