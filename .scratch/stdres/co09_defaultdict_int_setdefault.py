from collections import defaultdict
d = defaultdict(int)
d['a'] += 1
print(d)
v = d.setdefault('a', 99)
print(v, d)
w = d.setdefault('b', 7)
print(w, d)
