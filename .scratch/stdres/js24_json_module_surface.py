import json
print(json.__name__)
need = {'dumps','loads','dump','load','JSONEncoder','JSONDecoder'}
print(sorted(need - set(dir(json))))
print(json.JSONDecodeError.__mro__[1].__name__)
