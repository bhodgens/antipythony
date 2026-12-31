import textwrap
print(textwrap.wrap('one two three four five six seven eight', width=10, max_lines=2))
print(textwrap.wrap('one two three four five six seven eight', width=10, max_lines=2, placeholder='~'))
print(textwrap.shorten('one two three four five six seven eight', width=20))
print(textwrap.shorten('one two three four five six seven eight', width=20, placeholder='...'))
