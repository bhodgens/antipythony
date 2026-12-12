def gen(n):
    i = 0
    while i < n:
        yield i * i
        i += 1

it = gen(5)
vals = list(it)
print(vals)
