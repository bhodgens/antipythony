def bench_aug(n):
    total = 0
    i = 0
    while i < n:
        total += i
        i += 1
    return total
print(bench_aug(3000000))
