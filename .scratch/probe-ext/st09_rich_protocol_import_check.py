try:
    import rich
    print('rich-available', rich.__version__)
except ImportError:
    print('rich-not-importable')
