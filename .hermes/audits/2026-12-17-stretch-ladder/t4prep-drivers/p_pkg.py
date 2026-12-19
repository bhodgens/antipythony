import anyio, anyio.abc as a, sys
print('a.__name__', repr(getattr(a,'__name__',None)))
print('a.__package__', repr(getattr(a,'__package__',None)))
print('a.__spec__', repr(getattr(a,'__spec__',None)))
print('sys.modules keys abc?', [k for k in list(sys.modules) if 'abc' in k][:8])
from importlib import import_module
try:
    m = import_module('._streams', 'anyio.abc')
    print('explicit pkg OK', m.__name__)
except Exception as e:
    print('explicit pkg FAIL', type(e).__name__, e)
