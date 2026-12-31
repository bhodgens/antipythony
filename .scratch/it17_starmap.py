from itertools import starmap
print(list(starmap(pow, [(2,3),(3,2),(10,2)])))
print(list(starmap(lambda a,b: a+b, [(1,2)])))
print(list(starmap(max, [[1,5],[2,3]])))
