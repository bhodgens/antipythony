import json
print(json.dumps({'a': [1, 2], 'b': {'c': 1}}, indent=2))
print(json.dumps([1, {'x': 'y'}], indent=4))
print(json.dumps({'a': 1}, indent=None))
