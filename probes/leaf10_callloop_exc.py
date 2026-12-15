def f(a, b):
    if b == 3:
        raise ValueError("boom")
    return a + b

def bench_calls(n):
    acc = 0
    k = 0
    while k < n:
        acc = acc + f(1, k)
        k += 1
    return acc

try:
    bench_calls(100)
except ValueError as e:
    print("caught", e)
print("after")
