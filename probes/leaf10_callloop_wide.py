def f(a, b):
    t = (a + b) * 2
    t = t - (a - b) // 3
    t = t + (t // 7) - (t % 11)
    t = t * 3 - b
    t = t // 5 + a
    return t

def bench_calls(n):
    acc = 0
    k = 0
    while k < n:
        acc = acc + f(900000000000000000, k)
        k += 1
    return acc

print(bench_calls(60000))
