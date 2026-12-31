import json, io
buf = io.StringIO()
json.dump({'b': 1, 'a': 2}, buf, sort_keys=True, indent=2)
print(buf.getvalue())
