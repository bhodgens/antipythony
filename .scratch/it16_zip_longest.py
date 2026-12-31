from itertools import zip_longest
print(list(zip_longest('AB', [1,2,3])))
print(list(zip_longest('AB', [1], fillvalue=0)))
print(list(zip_longest()))
