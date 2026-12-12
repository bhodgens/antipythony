def add(a, b):
    return a + b

def greet(name, punct="!"):
    return "hi " + name + punct

def vargs(a, *args, **kw):
    return (a, args, kw)

r1 = add(1, 2)
r2 = add(b=3, a=4)
g1 = greet("bob")
g2 = greet("ann", punct="?")
v1 = vargs(1, 2, 3, k=9)
print(r1, r2, g1, g2, v1)
