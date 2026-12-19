from importlib import import_module
# level=1, single-component package (works per trunk code path)
try: print('A', import_module('.warnings','pydantic').__name__)
except Exception as e: print('A FAIL', type(e).__name__, e)
# level=1, two-component package (suspected off-by-one)
try: print('B', import_module('._streams','anyio.abc').__name__)
except Exception as e: print('B FAIL', type(e).__name__, e)
# level=2 two-component package
try: print('C', import_module('.._core','anyio.abc').__name__)
except Exception as e: print('C FAIL', type(e).__name__, e)
