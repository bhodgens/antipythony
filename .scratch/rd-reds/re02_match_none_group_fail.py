import re
m = re.match('xyz', 'abc')
print(m)
try:
    re.search('a', 'bbb').group()
except AttributeError as e:
    print('AttributeError:', e)
