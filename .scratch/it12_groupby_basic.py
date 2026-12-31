from itertools import groupby
data = 'AAABBC'
print([(k, list(g)) for k, g in groupby(data)])
print([(k, len(list(g))) for k, g in groupby('aabbbcc')])
