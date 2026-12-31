from collections import Counter
c = Counter({'a': 1})
c['zz'] = 0
print(c)
del c['zz']
print('zz' in c)
c['qq']
print('qq' in c)
