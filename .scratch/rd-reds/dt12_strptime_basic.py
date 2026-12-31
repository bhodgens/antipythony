from datetime import datetime
print(datetime.strptime('2024-07-15', '%Y-%m-%d'))
print(datetime.strptime('15/07/2024 13:45', '%d/%m/%Y %H:%M'))
print(datetime.strptime('2024-07-15T13:45:30', '%Y-%m-%dT%H:%M:%S'))
try:
    datetime.strptime('junk', '%Y-%m-%d')
except ValueError as e:
    print('ValueError:', e)
