import textwrap
try:
    print(textwrap.wrap('abc def', width=1))
except ValueError as e:
    print('ValueError:', e)
try:
    textwrap.wrap('abc def', width=0)
except ValueError as e:
    print('ValueError:', e)
