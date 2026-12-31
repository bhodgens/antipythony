import json
v = {'s': 'tab\there\nnew\x00null"quote\\back'}
s = json.dumps(v)
print(s)
print(json.loads(s) == v)
