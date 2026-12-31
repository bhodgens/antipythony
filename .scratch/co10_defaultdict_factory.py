from collections import defaultdict
d = defaultdict(lambda: 'D')
print(d['k'])
print(d.default_factory)
e = defaultdict(None)
try:
    e['x']
except KeyError as ex:
    print('KeyError:', ex)
