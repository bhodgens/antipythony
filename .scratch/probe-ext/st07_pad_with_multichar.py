try:
    print('a'.center(6, 'bc'))
except TypeError as e:
    print('TypeError:', e)
try:
    print('a'.ljust(6, ''))
except TypeError as e:
    print('TypeError:', e)
