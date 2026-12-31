from datetime import datetime
print(datetime.strptime('2024-07-15 (Mon)', '%Y-%m-%d (%%a)'))
print(datetime.strptime('100%', '%%d%%'))
try:
    datetime.strptime('x', '%%z')
except ValueError as e:
    print('ValueError:', e)
