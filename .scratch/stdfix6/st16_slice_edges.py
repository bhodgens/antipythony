s = 'abcdef'
print(s[::2], s[::-1], s[-2:])
print(s[1:4], s[-4:-1], s[100:])
print(s[5:1:-1], s[-1:-7:-2])
print(s[::0] if False else 'skip-zero-step')
try:
    s[10]
except IndexError as e:
    print('IndexError:', e)
