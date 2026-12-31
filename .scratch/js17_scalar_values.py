import json
for s in ['1', '-1', '1.5', '"s"', 'true', 'false', 'null']:
    print(repr(json.loads(s)))
for v in [1, -1, 1.5, 's', True, False, None]:
    print(json.dumps(v))
