import collections
import collections.abc
print(collections.__name__)
need = {'Counter','defaultdict','deque','OrderedDict','namedtuple','ChainMap'}
print(sorted(need - set(dir(collections))))
print('Iterable' in dir(collections.abc))
