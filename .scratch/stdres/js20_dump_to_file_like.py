import json, io
buf = io.StringIO()
json.dump({'a': [1]}, buf)
print(buf.getvalue())
buf.seek(0)
print(json.load(buf))
