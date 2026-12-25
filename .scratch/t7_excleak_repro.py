import sys

def f(tag):
    try:
        raise RuntimeError(tag)
    except RuntimeError:
        return 1

def run():
    n = 0
    for t in ('b', 'i'):
        n += f(t)
    return n

print('A:', run(), sys.exc_info()[0])
print('B:', run(), sys.exc_info()[0])
print('C:', run(), sys.exc_info()[0])
