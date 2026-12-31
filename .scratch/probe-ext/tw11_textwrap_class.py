import textwrap
w = textwrap.TextWrapper(width=10, initial_indent='* ')
print(w.wrap('hello world again'))
w.break_long_words = False
print(w.wrap('hello worlds again'))
print(w.width, w.initial_indent, w.break_long_words)
