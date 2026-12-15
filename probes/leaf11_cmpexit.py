# fused-loop leaf 11 probe: Compare/Bool exit shapes (measure-first)
# cmp_lt: while i < n — the canonical compare-exit while
def cmp_lt(n):
    total = 0
    i = 0
    while i < n:
        total += i
        i += 1
    return total

# cmp_ne: while i != n — equality compare exit
def cmp_ne(n):
    total = 0
    i = 0
    while i != n:
        total += i
        i += 1
    return total

# truthy_exit: while n - i: — Bool exit riding Truthy (arithmetic truthiness)
def truthy_exit(n):
    total = 0
    i = 0
    while n - i:
        total += i
        i += 1
    return total

print(cmp_lt(3000000))
print(cmp_ne(3000000))
print(truthy_exit(3000000))
