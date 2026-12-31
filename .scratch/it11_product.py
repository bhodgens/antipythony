from itertools import product
print(list(product('AB', [1,2])))
print(list(product()))
print(list(product([1], repeat=2)))
print(list(product('ab', repeat=2)))
