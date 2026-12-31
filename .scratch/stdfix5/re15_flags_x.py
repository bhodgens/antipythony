import re
pat = re.compile(r'''
    \d+   # the number part
    -     # dash
    \w+   # word part
''', re.X)
print(pat.search('code 42-x end').group())
