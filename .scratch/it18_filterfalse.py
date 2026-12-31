from itertools import filterfalse
print(list(filterfalse(lambda x: x % 2, range(6))))
print(list(filterfalse(None, [0,1,0,2])))
print(list(filterfalse(bool, [])))
