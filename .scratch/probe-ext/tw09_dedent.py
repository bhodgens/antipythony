import textwrap
s = '''
    hello
      world
    foo
'''
print(repr(textwrap.dedent(s)))
print(repr(textwrap.dedent('    no trailing newline\n    second')))
print(repr(textwrap.dedent('  a\n b')))
