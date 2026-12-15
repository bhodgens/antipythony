def build(n):
    d = {}
    for k in range(n):
        d[k] = k * 2
    return d

def op_get(d, n):
    t = 0
    for k in range(n):
        t += d.get(k, -1)
    return t

def op_getitem(d, n):
    t = 0
    for k in range(n):
        t += d[k]
    return t

def op_contains(d, n):
    t = 0
    for k in range(n):
        if k in d:
            t += 1
    return t

D = build(2000000)
print(op_get(D, 2000000))
print(op_getitem(D, 2000000))
print(op_contains(D, 2000000))
