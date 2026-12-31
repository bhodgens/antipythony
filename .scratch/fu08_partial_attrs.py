from functools import partial
p = partial(int, base=2)
print(p('101'), p.keywords)
p2 = partial(p, '11')
print(p2(), p2.args, p2.keywords)
print(type(p).__name__)
