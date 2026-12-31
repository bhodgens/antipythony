import json
v = {'k': 'caf\u00e9 \u4e2d\u6587 \U0001f600'}
s = json.dumps(v)
print(s)
print(json.loads(s) == v)
