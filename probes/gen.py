def gen(n):
    total = 0
    for i in range(n):
        total += i * i
        yield total
    return total

s = 0
for v in gen(300000):
    s = v
print(s)
