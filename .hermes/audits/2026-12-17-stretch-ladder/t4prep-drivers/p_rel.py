import importlib
m = importlib.import_module('._streams', 'anyio.abc')
print('rel1', m.__name__)
m2 = importlib.import_module('anyio.abc._streams')
print('abs ', m2.__name__)
import anyio.abc as a
print('has _streams attr?', hasattr(a, '_streams'))
