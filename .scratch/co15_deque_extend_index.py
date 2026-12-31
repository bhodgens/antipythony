from collections import deque
d = deque('abc')
d.extend('de')
d.extendleft('fg')
print(d)
print(d[0], d[-1], d[2])
d[0] = 'X'
print(d)
try:
    d[99]
except IndexError as e:
    print('IndexError:', e)
