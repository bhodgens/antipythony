import json
e = json.JSONEncoder(sort_keys=True)
print(e.encode({'b': 1, 'a': [2]}))
print(list(e.iterencode({'k': [1, 2]})))
print(e.encode('str'))
