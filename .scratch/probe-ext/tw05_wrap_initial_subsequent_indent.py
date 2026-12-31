import textwrap
print(textwrap.fill('one two three four five six seven', width=12, initial_indent='> '))
print(textwrap.fill('one two three four five six seven', width=12, subsequent_indent='  '))
print(textwrap.fill('one two three four five six seven', width=12, initial_indent='> ', subsequent_indent='  '))
