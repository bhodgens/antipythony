from functools import singledispatch
@singledispatch
def area(obj):
    return 'generic'
@area.register(int)
def _(obj):
    return 'int'
@area.register(list)
def _(obj):
    return 'list'
print(area('str'), area(3), area([1]))
print(area.registry.keys().__len__() >= 3)
