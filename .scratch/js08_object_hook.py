import json
def hook(d):
    return {k: v * 2 for k, v in d.items()}
print(json.loads('{"a": 1, "b": {"c": 2}}', object_hook=hook))
