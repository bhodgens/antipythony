import itertools
print(itertools.__name__)
names = {'chain','islice','count','cycle','repeat','combinations','permutations','product','groupby','tee','accumulate','zip_longest','starmap','filterfalse','compress','pairwise','batched'}
print(sorted(names - set(dir(itertools))))
print(itertools.repeat.__name__ if hasattr(itertools.repeat, '__name__') else type(itertools.repeat))
