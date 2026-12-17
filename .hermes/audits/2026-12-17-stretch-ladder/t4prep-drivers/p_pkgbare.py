import sys
sys.modules['anyio.abc'].__name__ = 'abc'
from importlib import import_module
try: print('D', import_module('._streams','abc').__name__)
except Exception as e: print('D FAIL', type(e).__name__, e)
