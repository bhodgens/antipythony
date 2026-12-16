# fused-loop leaf 13 probe: dict op parity across tree / bytecode / OSR tiers
# Each fn runs the dict op in a loop; run the SAME source three ways:
#   (a) tier0 default (tree, PA-lite promotes -> bytecode), (b) APX_TIER=bytecode? etc.
# parity = identical stdout across all routes incl. tier-up mid-loop (OSR).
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

def op_store(d, n):
    for k in range(n):
        d[k + 10] = k
    return len(d)

def op_delitem(d, n):
    for k in range(n):
        del d[k]
    return len(d)

D = build(2000)
print(op_get(D, 2000))
print(op_getitem(D, 2000))
print(op_contains(D, 2000))
D2 = build(500)
print(op_store(D2, 500))
D3 = build(500)
print(op_delitem(D3, 500))
print("miss", op_get(D, 5))
