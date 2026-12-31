import textwrap
print(repr(textwrap.indent('a\nb\nc', '  ')))
print(repr(textwrap.indent('a\n\nb', '  ')))
print(repr(textwrap.indent('a\nb', '>> ', predicate=lambda line: line.startswith('b'))))
print(repr(textwrap.indent('', '  ')))
