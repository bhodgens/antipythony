def gen(n):
    total = 0
    for k in range(n):
        total += k
        yield total
    return total
g = gen(1000000)
s = 0
last = None
for v in g:
    last = v
print(last)
