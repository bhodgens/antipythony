import json
for bad in ['{"a":}', '[1,]', '{"a" 1}', 'tru', '{a: 1}', "{'a': 1}"]:
    try:
        json.loads(bad)
        print('NO ERROR:', bad)
    except json.JSONDecodeError as e:
        print(f'{e.__class__.__name__}: {e}')
