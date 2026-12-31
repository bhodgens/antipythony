import json
print(json.dumps({'b': 1, 'a': 2, 'c': 3}, sort_keys=True))
print(json.dumps({'b': 1, 'a': 2}, sort_keys=False))
print(json.dumps({10: 'x', 2: 'y'}, sort_keys=True))
