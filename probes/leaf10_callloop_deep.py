def f(a, b):
    return a + b

def bench_calls(n):
    acc = 0
    k = 0
    while k < n:
        acc = acc + f(123456789, k)
        k += 1
    return acc

print(bench_calls(20000))
