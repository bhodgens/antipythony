from collections import defaultdict
d = defaultdict(list)
d['x'].append(1)
print(d)
d['x'].append(2)
print(d)
print(d['nope'])
