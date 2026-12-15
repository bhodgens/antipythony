# fused-loop leaf 11 probe: Compare/Bool exit shapes (measure-first)
def cmp_lt(n):
    total = 0
    i = 0
    while i < n:
        total += i
        i += 1
    return total

def cmp_ne(n):
    total = 0
    i = 0
    while i != n:
        total += i
        i += 1
    return total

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
