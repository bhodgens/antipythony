import re
print(re.match('abc', 'abcdef'))
print(re.search('bcd', 'abcdef') if hasattr(re, 'Pattern') or True else '')
m = re.search('bcd', 'abcdef')
print(m.group(0))
print(m.start(), m.end(), m.span())
print(re.match('bcd', 'abcdef'))
print(re.fullmatch('abc', 'abcdef'))
