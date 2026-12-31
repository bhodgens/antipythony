import json
print(json.dumps('\/'))
print(json.dumps('\u2028\u2029'))
print(json.dumps('\u2028\u2029', ensure_ascii=False))
print(json.loads('"\\u0041"'))
print(json.loads('"\\/"'))
try:
    json.loads('"\\u00"')
except json.JSONDecodeError as e:
    print('JSONDecodeError:', e)
