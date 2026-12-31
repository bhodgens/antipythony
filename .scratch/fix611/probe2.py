import builtins
t = getattr(builtins.str, '__new__', None)
print('new name:', getattr(t, '__name__', None))
print('is marker:', getattr(t, '__name__', '') == '__object_new2__')
class NS(str, enum.module if False else object): pass
import enum
# simulate _find_new_ for member_type=str
member_type = builtins.str
__new__ = None
for method in ('__new_member__', '__new__'):
    for possible in (member_type, None):
        target = getattr(possible, method, None) if possible is not None else None
        print(method, possible, '->', getattr(target, '__name__', None))
