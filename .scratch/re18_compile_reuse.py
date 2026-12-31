import re
pat = re.compile(r'\d+')
print(type(pat).__name__)
print(pat.findall('a1 b22 c333'))
print(pat.search('no digits'))
print(pat.match('99 bottles').group())
print(pat.flags, re.UNICODE)
