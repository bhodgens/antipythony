from itertools import tee
a, b = tee([1,2,3])
print(list(a), list(b))
a, b = tee('xy')
print(next(a), next(b), list(a), list(b))
print(list(tee([], 2)[0]))
