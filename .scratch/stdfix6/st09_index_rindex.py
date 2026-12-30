print('hello'.index('l'))
print('hello'.rindex('l'))
try:
    'hello'.index('z')
except ValueError as e:
    print('ValueError:', e)
try:
    'hello'.rindex('z')
except ValueError as e:
    print('ValueError:', e)
