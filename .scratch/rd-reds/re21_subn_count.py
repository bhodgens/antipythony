import re
print(re.subn(r'\d+', 'N', 'a1 b22 c333'))
print(re.subn(r'\d+', 'N', 'a1 b22', count=1))
print(re.subn('q', 'Q', 'abc'))
