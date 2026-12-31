from itertools import compress
print(list(compress('ABCDEF', [1,0,1,0,1,1])))
print(list(compress('ABC', [True, False, True])))
print(list(compress('ABC', [])))
