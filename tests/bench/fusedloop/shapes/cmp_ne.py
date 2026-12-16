def cmp_ne(n):
    total = 0
    i = 0
    while i != n:
        total += i
        i += 1
    return total
print(cmp_ne(3000000))
