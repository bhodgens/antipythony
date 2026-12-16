import sys

def bench_forsum(n):
    s = 0
    for i in range(n):
        s += i
    return s

print(bench_forsum(10000))
print(bench_forsum(10000))
print(bench_forsum(10000))
print(bench_forsum(10000))
print(bench_forsum(10000))
print(bench_forsum(10000))
print(bench_forsum(10000))
print(bench_forsum(10000))
print(bench_forsum(10000))
print(bench_forsum(10000))
print(bench_forsum(3000000))
