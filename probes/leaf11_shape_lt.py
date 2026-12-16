# leaf 11 per-shape probes
def cmp_lt(n):
    total = 0
    i = 0
    while i < n:
        total += i
        i += 1
    return total
print(cmp_lt(3000000))
