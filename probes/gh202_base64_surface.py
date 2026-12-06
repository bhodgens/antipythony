import base64, binascii

def t(label, fn):
    try:
        print(label, '->', repr(fn()))
    except Exception as e:
        print(label, '!!', type(e).__name__, '|', e)

# --- surface ---
names = ['b32encode','b32decode','b32hexencode','b32hexdecode',
         'a85encode','a85decode','b85encode','b85decode',
         'z85encode','z85decode','standard_b64encode','standard_b64decode']
print('surface:', all(hasattr(base64, n) for n in names))
print('consts:', base64.MAXLINESIZE, base64.MAXBINSIZE)

# --- b32 ---
t('b32enc abc', lambda: base64.b32encode(b'abc'))
t('b32dec', lambda: base64.b32decode('MFRGG==='))
t('b32dec cf', lambda: base64.b32decode('mfrgg===', casefold=True))
t('b32dec cf str', lambda: base64.b32decode('MFRGG===', 'ignored-truthy'))
t('b32dec map01=L', lambda: base64.b32decode('MFRGG===', map01=b'L'))
t('b32dec badpad', lambda: base64.b32decode('MFRGG=='))
t('b32dec baddigit', lambda: base64.b32decode('MFRG1==='))
t('b32dec 01 nomap', lambda: base64.b32decode('MFRGG01='))
t('b32dec map01 len2', lambda: base64.b32decode('MFRGG===', map01=b'AB'))
t('b32dec pad8', lambda: base64.b32decode('AAAAAAAA'))
t('b32dec pad2', lambda: base64.b32decode('MFRGG2=='))
t('b32enc str', lambda: base64.b32encode('abc'))
t('b32enc empty', lambda: base64.b32encode(b''))
t('b32enc 5b', lambda: base64.b32encode(b'hello'))
t('b32enc bytearray', lambda: base64.b32encode(bytearray(b'abc')))
t('b32dec int', lambda: base64.b32decode(3))
t('b32dec extra kw', lambda: base64.b32decode('MFRGG===', bogus=1))
t('b32enc extraarg', lambda: base64.b32encode(b'abc', None))
t('b32dec extraarg', lambda: base64.b32decode('MFRGG===', True, b'L'))

# --- b32hex ---
t('b32hexenc', lambda: base64.b32hexencode(b'abc'))
t('b32hexdec', lambda: base64.b32hexdecode(base64.b32hexencode(b'abc')))
t('b32hexdec cf', lambda: base64.b32hexdecode(base64.b32hexencode(b'abc').lower(), casefold=True))
t('b32hexdec badpad', lambda: base64.b32hexdecode('MFRGG=='))
t('b32hexdec baddigit', lambda: base64.b32hexdecode('AFBUY9=='))
t('b32hexenc str', lambda: base64.b32hexencode('abc'))

# --- a85 ---
t('a85enc', lambda: base64.a85encode(b'abc'))
t('a85dec', lambda: base64.a85decode(base64.a85encode(b'abc')))
t('a85enc adobe', lambda: base64.a85encode(b'abc', adobe=True))
t('a85dec adobe', lambda: base64.a85decode(base64.a85encode(b'abc', adobe=True), adobe=True))
t('a85dec adobe noend', lambda: base64.a85decode('<~@:E^', adobe=True))
t('a85enc foldspaces', lambda: base64.a85encode(b'    ', foldspaces=True))
t('a85enc wrapcol', lambda: base64.a85encode(b'hello world hello world', wrapcol=8))
t('a85enc wrapcol adobe', lambda: base64.a85encode(b'hello world hello world', wrapcol=8, adobe=True))
t('a85enc pad', lambda: base64.a85encode(b'ab', pad=True))
t('a85enc kw-only', lambda: base64.a85encode(b'ab', False))
t('a85dec foldspaces', lambda: base64.a85decode('y87cUR', foldspaces=True))
t('a85dec z in tuple', lambda: base64.a85decode('87zUR'))
t('a85dec baddigit', lambda: base64.a85decode('8|cURu'))
t('a85dec overflow', lambda: base64.a85decode('s8W-!s8W-!s8W-!s8W-!s8W-!s8W-!s8W-!s8W-!s8W-!'))
t('a85enc empty', lambda: base64.a85encode(b''))
t('a85dec empty', lambda: base64.a85decode(''))
t('a85dec ignorechars', lambda: base64.a85decode('87 cUR'))
t('a85dec y nofold', lambda: base64.a85decode('y'))
t('a85enc str', lambda: base64.a85encode('abcd'))
t('a85enc big', lambda: base64.a85encode(b'\xff' * 40, wrapcol=13, adobe=True))

# --- b85 ---
t('b85enc', lambda: base64.b85encode(b'abc'))
t('b85dec', lambda: base64.b85decode(base64.b85encode(b'abc')))
t('b85enc pad', lambda: base64.b85encode(b'ab', pad=True))
t('b85dec baddigit', lambda: base64.b85decode(b'ab@de'))
t('b85dec overflow', lambda: base64.b85decode(b's8W-!'))
t('b85enc empty', lambda: base64.b85encode(b''))
t('b85dec empty', lambda: base64.b85decode(''))
t('b85enc str', lambda: base64.b85encode('abcd'))
t('b85enc badkw', lambda: base64.b85encode(b'ab', bogus=True))

# --- z85 ---
t('z85enc', lambda: base64.z85encode(b'abc'))
t('z85dec', lambda: base64.z85decode(base64.z85encode(b'abc')))
t('z85enc str', lambda: base64.z85encode('ab'))
t('z85dec badchar', lambda: base64.z85decode(b'@@@@@'))
t('z85enc pad', lambda: base64.z85encode(b'ab'))

# --- standard b64 aliases ---
t('stdenc', lambda: base64.standard_b64encode(b'abc'))
t('stddec', lambda: base64.standard_b64decode('YWJj'))
t('stddec bad', lambda: base64.standard_b64decode('YWJ'))
print('DONE')
