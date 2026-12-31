import re
print(re.sub(r'\d+', 'N', 'a1 b22 c333'))
print(re.sub(r'(\w+)@(\w+)', r'\2@\1', 'user@host'))
print(re.sub('x*', '-', 'abc'))
print(re.sub(r'(a)(b)', r'\2\1', 'ab ab'))
