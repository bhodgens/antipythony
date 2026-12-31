import re
for m in re.finditer(r'\d+', 'a1 b22 c333'):
    print(m.group(), m.span(), m.start())
print(len(list(re.finditer('z', 'abc'))))
