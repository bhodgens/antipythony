import re
print(re.findall('cat|dog', 'cat dog bird catfish dogged'))
m = re.search('(cat|dog)s?', 'cats')
print(m.group(0), m.group(1))
print(re.findall('(a|b)+', 'abab'))
