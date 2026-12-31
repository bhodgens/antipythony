from itertools import groupby
pts = [(1,10),(1,20),(2,5),(3,7)]
print([(k, len(list(g))) for k, g in groupby(pts, key=lambda p: p[0])])
print([k for k, _ in groupby([1,1,2,2,3], key=lambda x: x % 2)])
