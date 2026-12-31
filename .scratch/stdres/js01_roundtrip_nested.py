import json
v = {'a': [1, 2, {'b': None, 'c': True}], 'd': False}
s = json.dumps(v)
print(s)
print(json.loads(s) == v)
