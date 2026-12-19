import pydantic_core as pc
print('__file__', getattr(pc,'__file__',None))
print('version', pc.__version__)
print('MISSING type', type(pc.MISSING).__name__, repr(pc.MISSING))
print('Undefined type', type(pc.PydanticUndefined).__name__)
import pydantic_core._pydantic_core as n
print('nested __file__', getattr(n,'__file__',None))
print('nested gather', n._schema_gather)
import pydantic_core.core_schema as cs
print('core_schema OK', cs.int_schema)
