import json
v = x = {}
for i in range(50):
    x['n'] = {}
    x = x['n']
s = json.dumps(v)
print(len(s))
print(json.loads(s) == v)
