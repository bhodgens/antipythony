r"""
CSV parsing and writing (antipythony vendored face).

gh #279: the module face is the CPython 3.14 Lib/csv.py public shape
(PSF-2.0) — DictReader/DictWriter/Sniffer/Dialect verbatim class bodies —
with the _csv C-accelerator re-exports (reader/writer/registrars/QUOTE_*)
implemented as pure-Python engines. The seven re-export callables are
post-exec stamped to the builtin_function_or_method kind by the importer's
C_ACCEL_FACES table (gh #319 face-fixup pattern); DictReader/DictWriter are
real classes, and the re internals stay OFF the module face (CPython
imports them inside function bodies).
"""

import types

from io import StringIO

__all__ = ["QUOTE_MINIMAL", "QUOTE_ALL", "QUOTE_NONNUMERIC", "QUOTE_NONE",
           "QUOTE_STRINGS", "QUOTE_NOTNULL",
           "Error", "Dialect", "excel", "excel_tab",
           "field_size_limit", "reader", "writer",
           "register_dialect", "get_dialect", "list_dialects", "Sniffer",
           "unregister_dialect", "DictReader", "DictWriter",
           "unix_dialect"]

__version__ = "1.0"

QUOTE_MINIMAL = 0
QUOTE_ALL = 1
QUOTE_NONNUMERIC = 2
QUOTE_NONE = 3
QUOTE_STRINGS = 4
QUOTE_NOTNULL = 5


class Error(Exception):
    pass


class _Dialect:
    """The _csv.Dialect face (CPython: `from _csv import Dialect as
    _Dialect`) — the C-level dialect wrapper. Constructing it from a
    Dialect instance runs the _csv validation contract (TypeError rows);
    csv.Dialect._validate re-raises them as Error per CPython Lib/csv.py."""

    def __init__(self, dialect_instance):
        for name in ("delimiter", "quotechar", "escapechar", "doublequote",
                     "skipinitialspace", "lineterminator", "quoting"):
            if not hasattr(dialect_instance, name):
                raise TypeError('Dialect.__init__() got an unsupported keyword argument "%s"'
                                % name)
        delimiter = dialect_instance.delimiter
        if not (isinstance(delimiter, str) and len(delimiter) == 1):
            raise TypeError('"delimiter" must be a unicode character, not %s'
                            % type(delimiter).__name__)
        quotechar = dialect_instance.quotechar
        if quotechar is not None:
            if not (isinstance(quotechar, str) and len(quotechar) == 1):
                raise TypeError('"quotechar" must be a unicode character, not %s'
                                % type(quotechar).__name__)
        escapechar = dialect_instance.escapechar
        if escapechar is not None:
            if not (isinstance(escapechar, str) and len(escapechar) == 1):
                raise TypeError('"escapechar" must be a unicode character, not %s'
                                % type(escapechar).__name__)
        lineterminator = dialect_instance.lineterminator
        if not isinstance(lineterminator, str):
            raise TypeError('"lineterminator" must be a string')
        quoting = dialect_instance.quoting
        if not isinstance(quoting, int) or quoting < 0 or quoting > 5:
            raise TypeError('"quoting" must be an integer in the range 0-5')
        for atn in ("delimiter", "quotechar", "escapechar", "doublequote",
                    "skipinitialspace", "lineterminator", "quoting"):
            setattr(self, atn, getattr(dialect_instance, atn))


# ==== CPython 3.14 Lib/csv.py verbatim class bodies (PSF-2.0) ====

class Dialect:
    """Describe a CSV dialect.

    This must be subclassed (see csv.excel).  Valid attributes are:
    delimiter, quotechar, escapechar, doublequote, skipinitialspace,
    lineterminator, quoting.

    """
    _name = ""
    _valid = False
    # placeholders
    delimiter = None
    quotechar = None
    escapechar = None
    doublequote = None
    skipinitialspace = None
    lineterminator = None
    quoting = None

    def __init__(self):
        if self.__class__ != Dialect:
            self._valid = True
        self._validate()

    def _validate(self):
        try:
            _Dialect(self)
        except TypeError as e:
            # Re-raise to get a traceback showing more user code.
            raise Error(str(e)) from None

class excel(Dialect):
    """Describe the usual properties of Excel-generated CSV files."""
    delimiter = ','
    quotechar = '"'
    doublequote = True
    skipinitialspace = False
    lineterminator = '\r\n'
    quoting = QUOTE_MINIMAL

class excel_tab(excel):
    """Describe the usual properties of Excel-generated TAB-delimited files."""
    delimiter = '\t'

class unix_dialect(Dialect):
    """Describe the usual properties of Unix-generated CSV files."""
    delimiter = ','
    quotechar = '"'
    doublequote = True
    skipinitialspace = False
    lineterminator = '\n'
    quoting = QUOTE_ALL


class DictReader:
    def __init__(self, f, fieldnames=None, restkey=None, restval=None,
                 dialect="excel", *args, **kwds):
        if fieldnames is not None and iter(fieldnames) is fieldnames:
            fieldnames = list(fieldnames)
        self._fieldnames = fieldnames   # list of keys for the dict
        self.restkey = restkey          # key to catch long rows
        self.restval = restval          # default value for short rows
        self.reader = reader(f, dialect, *args, **kwds)
        self.dialect = dialect
        self.line_num = 0

    def __iter__(self):
        return self

    @property
    def fieldnames(self):
        if self._fieldnames is None:
            try:
                self._fieldnames = next(self.reader)
            except StopIteration:
                pass
        self.line_num = self.reader.line_num
        return self._fieldnames

    @fieldnames.setter
    def fieldnames(self, value):
        self._fieldnames = value

    def __next__(self):
        if self.line_num == 0:
            # Used only for its side effect.
            self.fieldnames
        row = next(self.reader)
        self.line_num = self.reader.line_num

        # unlike the basic reader, we prefer not to return blanks,
        # because we will typically wind up with a dict full of None
        # values
        while row == []:
            row = next(self.reader)
        d = dict(zip(self.fieldnames, row))
        lf = len(self.fieldnames)
        lr = len(row)
        if lf < lr:
            d[self.restkey] = row[lf:]
        elif lf > lr:
            for key in self.fieldnames[lr:]:
                d[key] = self.restval
        return d

    __class_getitem__ = classmethod(types.GenericAlias)


class DictWriter:
    def __init__(self, f, fieldnames, restval="", extrasaction="raise",
                 dialect="excel", *args, **kwds):
        if fieldnames is not None and iter(fieldnames) is fieldnames:
            fieldnames = list(fieldnames)
        self.fieldnames = fieldnames    # list of keys for the dict
        self.restval = restval          # for writing short dicts
        extrasaction = extrasaction.lower()
        if extrasaction not in ("raise", "ignore"):
            raise ValueError("extrasaction (%s) must be 'raise' or 'ignore'"
                             % extrasaction)
        self.extrasaction = extrasaction
        self.writer = writer(f, dialect, *args, **kwds)

    def writeheader(self):
        header = dict(zip(self.fieldnames, self.fieldnames))
        return self.writerow(header)

    def _dict_to_list(self, rowdict):
        if self.extrasaction == "raise":
            # antipythony: dict-view set ops (keys() - list) are a documented
            # runtime gap; the comprehension keeps the ValueError message
            # format identical to CPython's (repr join over the wrong keys).
            wrong_fields = [k for k in rowdict if k not in self.fieldnames]
            if wrong_fields:
                raise ValueError("dict contains fields not in fieldnames: "
                                 + ", ".join([repr(x) for x in wrong_fields]))
        return (rowdict.get(key, self.restval) for key in self.fieldnames)

    def writerow(self, rowdict):
        return self.writer.writerow(self._dict_to_list(rowdict))

    def writerows(self, rowdicts):
        return self.writer.writerows(map(self._dict_to_list, rowdicts))

    __class_getitem__ = classmethod(types.GenericAlias)


class Sniffer:
    '''
    "Sniffs" the format of a CSV file (i.e. delimiter, quotechar)
    Returns a Dialect object.
    '''
    def __init__(self):
        # in case there is more than one possible delimiter
        self.preferred = [',', '\t', ';', ' ', ':']


    def sniff(self, sample, delimiters=None):
        """
        Returns a dialect (or None) corresponding to the sample

        If several delimiters fit the sample equally well, the
        delimiters listed in the preferred attribute are preferred, in
        that order, no matter how many times each of them occurs.
        """

        sample = sample.replace('\r\n', '\n').replace('\r', '\n')

        quotechar, doublequote, delimiter, skipinitialspace = \
                   self._guess_quote_and_delimiter(sample, delimiters)
        if not delimiter:
            delimiter, skipinitialspace = self._guess_delimiter(sample,
                                                                delimiters)

        if not delimiter:
            raise Error("Could not determine delimiter")

        class dialect(Dialect):
            _name = "sniffed"
            lineterminator = '\r\n'
            quoting = QUOTE_MINIMAL
            # escapechar = ''

        dialect.doublequote = doublequote
        dialect.delimiter = delimiter
        # _csv.reader won't accept a quotechar of ''
        dialect.quotechar = quotechar or '"'
        dialect.skipinitialspace = skipinitialspace

        return dialect


    def _guess_quote_and_delimiter(self, data, delimiters):
        """
        Looks for text enclosed between two identical quotes
        (the probable quotechar) which are preceded and followed
        by the same character (the probable delimiter).
        For example:
                         ,'some text',
        The quote with the most wins, same with the delimiter.
        If there is no quotechar the delimiter can't be determined
        this way.
        """
        import re

        # The body of a quoted field ends at the first quote which is
        # not doubled, as it does for a reader.  A lazy ".*?" scans to
        # the end of the sample instead, from every start: quadratically.
        body = r'(?:(?P=quote){2}|(?!(?P=quote)).)*+'
        matches = []
        for restr in (r'(?P<delim>[^\w\n"\'])(?P<space> ?)(?P<quote>["\'])%s(?P=quote)(?P=delim)',   # ,"...",
                      r'(?:^|\n)(?P<quote>["\'])%s(?P=quote)(?P<delim>[^\w\n"\'])(?P<space> ?)',     #  "...",
                      r'(?P<delim>[^\w\n"\'])(?P<space> ?)(?P<quote>["\'])%s(?P=quote)(?:$|\n)',  # ,"..."
                      r'(?:^|\n)(?P<quote>["\'])%s(?P=quote)(?:$|\n)'):                           #  "..." (no delim, no space)
            regexp = re.compile(restr % body, re.DOTALL | re.MULTILINE)
            matches = regexp.findall(data)
            if matches:
                break

        if not matches:
            # (quotechar, doublequote, delimiter, skipinitialspace)
            return ('', False, None, 0)
        quotes = {}
        delims = {}
        spaces = 0
        groupindex = regexp.groupindex
        for m in matches:
            n = groupindex['quote'] - 1
            key = m[n]
            if key:
                quotes[key] = quotes.get(key, 0) + 1
            try:
                n = groupindex['delim'] - 1
                key = m[n]
            except KeyError:
                continue
            if key and (delimiters is None or key in delimiters):
                delims[key] = delims.get(key, 0) + 1
            try:
                n = groupindex['space'] - 1
            except KeyError:
                continue
            if m[n]:
                spaces += 1

        quotechar = max(quotes, key=quotes.get)

        if delims:
            delim = max(delims, key=delims.get)
            skipinitialspace = delims[delim] == spaces
            if delim == '\n': # most likely a file with a single column
                delim = ''
        else:
            # there is *no* delimiter, it's a single column of quoted data
            delim = ''
            skipinitialspace = 0

        # A doubled quote character inside a quoted field means
        # a double quoted format.  Match whole fields, so that a match
        # cannot slide across field boundaries.
        doublequote = False
        if delim:
            dq_regexp = re.compile(
                    r"(?:(?<=%(delim)s)|^)%(space)s%(quote)s"     # ,"
                    r"((?:%(quote)s%(quote)s|[^%(quote)s]++)*+)"  # the body
                    r"%(quote)s(?:%(delim)s|$)"                   # ",
                    % {'delim': re.escape(delim), 'quote': quotechar,
                       # Skipping spaces after a space rescans them.
                       'space': ' *+' if delim != ' ' else ''},
                    re.MULTILINE)
            dquotechar = quotechar * 2
            doublequote = any(dquotechar in m[1]
                              for m in dq_regexp.finditer(data))

        return (quotechar, doublequote, delim, skipinitialspace)


    def _guess_delimiter(self, data, delimiters):
        """
        The delimiter /should/ occur the same number of times on
        each row. However, due to malformed data, it may not. We don't want
        an all or nothing approach, so we allow for small variations in this
        number.
          1) build a table of the frequency of each character on every line.
          2) build a table of frequencies of this frequency (meta-frequency?),
             e.g.  'x occurred 5 times in 10 rows, 6 times in 1000 rows,
             7 times in 2 rows'
          3) use the mode of the meta-frequency to determine the /expected/
             frequency for that character
          4) find out how often the character actually meets that goal
          5) the character that best meets its goal is the delimiter
        For performance reasons, the data is evaluated in chunks, so it can
        try and evaluate the smallest portion of the data possible, evaluating
        additional chunks as necessary.
        """

        data = list(filter(None, data.split('\n')))

        ascii = [chr(c) for c in range(127)] # 7-bit ASCII

        # build frequency tables
        chunkLength = min(10, len(data))
        iteration = 0
        charFrequency = {}
        modes = {}
        delims = {}
        start, end = 0, chunkLength
        while start < len(data):
            iteration += 1
            for line in data[start:end]:
                for char in ascii:
                    metaFrequency = charFrequency.get(char, {})
                    # must count even if frequency is 0
                    freq = line.count(char)
                    # value is the mode
                    metaFrequency[freq] = metaFrequency.get(freq, 0) + 1
                    charFrequency[char] = metaFrequency

            for char in charFrequency.keys():
                items = list(charFrequency[char].items())
                if len(items) == 1 and items[0][0] == 0:
                    continue
                # get the mode of the frequencies
                if len(items) > 1:
                    modes[char] = max(items, key=lambda x: x[1])
                    # adjust the mode - subtract the sum of all
                    # other frequencies
                    items.remove(modes[char])
                    modes[char] = (modes[char][0], modes[char][1]
                                   - sum(item[1] for item in items))
                else:
                    modes[char] = items[0]

            # build a list of possible delimiters
            modeList = modes.items()
            total = float(min(chunkLength * iteration, len(data)))
            # (rows of consistent data) / (number of rows) = 100%
            consistency = 1.0
            # minimum consistency threshold
            threshold = 0.9
            while len(delims) == 0 and consistency >= threshold:
                for k, v in modeList:
                    if v[0] > 0 and v[1] > 0:
                        if ((v[1]/total) >= consistency and
                            (delimiters is None or k in delimiters)):
                            delims[k] = v
                consistency -= 0.01

            if len(delims) == 1:
                delim = list(delims.keys())[0]
                skipinitialspace = (data[0].count(delim) ==
                                    data[0].count("%c " % delim))
                return (delim, skipinitialspace)

            # analyze another chunkLength lines
            start = end
            end += chunkLength

        if not delims:
            return ('', 0)

        # if there's more than one, fall back to a 'preferred' list
        if len(delims) > 1:
            for d in self.preferred:
                if d in delims.keys():
                    skipinitialspace = (data[0].count(d) ==
                                        data[0].count("%c " % d))
                    return (d, skipinitialspace)

        # nothing else indicates a preference, pick the character that
        # dominates(?)
        items = [(v,k) for (k,v) in delims.items()]
        items.sort()
        delim = items[-1][1]

        skipinitialspace = (data[0].count(delim) ==
                            data[0].count("%c " % delim))
        return (delim, skipinitialspace)


    def has_header(self, sample):
        # Creates a dictionary of types of data in each column. If any
        # column is of a single type (say, integers), *except* for the first
        # row, then the first row is presumed to be labels. If the type
        # can't be determined, it is assumed to be a string in which case
        # the length of the string is the determining factor: if all of the
        # rows except for the first are the same length, it's a header.
        # Finally, a 'vote' is taken at the end for each column, adding or
        # subtracting from the likelihood of the first row being a header.

        rdr = reader(StringIO(sample), self.sniff(sample))

        header = next(rdr) # assume first row is header

        columns = len(header)
        columnTypes = {}
        for i in range(columns): columnTypes[i] = None

        checked = 0
        for row in rdr:
            # arbitrary number of rows to check, to keep it sane
            if checked > 20:
                break
            checked += 1

            if len(row) != columns:
                continue # skip rows that have irregular number of columns

            for col in list(columnTypes.keys()):
                thisType = complex
                try:
                    thisType(row[col])
                except (ValueError, OverflowError):
                    # fallback to length of string
                    thisType = len(row[col])

                if thisType != columnTypes[col]:
                    if columnTypes[col] is None: # add new column type
                        columnTypes[col] = thisType
                    else:
                        # type is inconsistent, remove column from
                        # consideration
                        del columnTypes[col]

        # finally, compare results against first row and "vote"
        # on whether it's a header
        hasHeader = 0
        for col, colType in columnTypes.items():
            if isinstance(colType, int): # it's a length
                if len(header[col]) != colType:
                    hasHeader += 1
                else:
                    hasHeader -= 1
            else: # attempt typecast
                try:
                    colType(header[col])
                except (ValueError, TypeError):
                    hasHeader += 1
                else:
                    hasHeader -= 1

        return hasHeader > 0

# ---------------------------------------------------------------------------
# The _csv re-export surface: pure-Python engines built inside ONE factory
# scope so the module face carries only the oracle names (+ _Dialect).
# The registry/limit state rides _Dialect class attrs (the oracle's own
# module-level private).
# ---------------------------------------------------------------------------

_Dialect._registry = {}
_Dialect._limit = [131072]


def _build_engines():
    QUOTE_MINIMAL, QUOTE_ALL, QUOTE_NONNUMERIC = 0, 1, 2
    QUOTE_NONE, QUOTE_STRINGS, QUOTE_NOTNULL = 3, 4, 5
    # The module-global Dialect class, captured before any local `class
    # Dialect(...)` registration copy shadows the name inside this scope
    # (the registered face class must be NAMED "Dialect" — the oracle's
    # type(csv.get_dialect(name)).__name__ row).
    _BaseDialect = Dialect

    def _check_dialect_attrs(d):
        for name in ("delimiter", "quotechar", "escapechar", "doublequote",
                     "skipinitialspace", "lineterminator", "quoting"):
            if not hasattr(d, name):
                raise TypeError('"%s" is not a valid dialect' % name)
        delimiter = d.delimiter
        if not (isinstance(delimiter, str) and len(delimiter) == 1):
            raise Error('"delimiter" must be a unicode character, not %s'
                        % type(delimiter).__name__)
        quotechar = d.quotechar
        if quotechar is not None:
            if not (isinstance(quotechar, str) and len(quotechar) == 1):
                raise Error('"quotechar" must be a unicode character, not %s'
                            % type(quotechar).__name__)
        escapechar = d.escapechar
        if escapechar is not None:
            if not (isinstance(escapechar, str) and len(escapechar) == 1):
                raise Error('"escapechar" must be a unicode character, not %s'
                            % type(escapechar).__name__)
        lineterminator = d.lineterminator
        if not isinstance(lineterminator, str):
            raise Error('"lineterminator" must be a string')
        quoting = d.quoting
        if not isinstance(quoting, int) or quoting < 0 or quoting > 5:
            raise Error('"quoting" must be an integer in the range 0-5')

    # The _csv C defaults (used when the BASE Dialect class is handed to
    # reader/writer/register_dialect with no explicit attr — the oracle's
    # register_dialect('m1') rows; a Dialect SUBCLASS keeps its explicit
    # None placeholders and errors like the oracle's m2 probe).
    _CSV_DEFAULTS = {"delimiter": ",", "quotechar": '"', "escapechar": None,
                     "doublequote": True, "skipinitialspace": False,
                     "lineterminator": "\r\n", "quoting": 0}

    def _fill_defaults(cls):
        for atn, dv in _CSV_DEFAULTS.items():
            try:
                v = cls.__dict__.get(atn, getattr(cls, atn, None))
            except Exception:
                v = None
            if v is None:
                setattr(cls, atn, dv)
        return cls

    def _resolve_dialect(dialect, fmtparams):
        if isinstance(dialect, str):
            dia = _Dialect._registry.get(dialect)
            if dia is None:
                raise Error("unknown dialect")
            dialect = dia
        if isinstance(dialect, Dialect):
            if fmtparams:
                class _over(type(dialect)):
                    pass
                for k, v in fmtparams.items():
                    setattr(_over, k, v)
                d = _over()
            else:
                d = dialect
        elif isinstance(dialect, type) and issubclass(dialect, Dialect):
            class _sub(dialect):
                pass
            for k, v in fmtparams.items():
                setattr(_sub, k, v)
            if dialect is Dialect:
                _fill_defaults(_sub)
            d = _sub()
        else:
            class _excel_default(excel):
                pass
            for k, v in fmtparams.items():
                setattr(_excel_default, k, v)
            d = _excel_default()
        return d

    class _reader:
        """Pure-Python reader: multiline quoted fields, doubled-quote
        unescaping, escapechar, skipinitialspace, line_num."""

        def __init__(self, csvfile, d):
            self._file = csvfile
            self._dialect = d
            self.line_num = 0
            self._it = iter(csvfile)
            self._buf = ""
            self._eof = False

        def _pull(self):
            try:
                line = next(self._it)
            except StopIteration:
                return None
            self.line_num += 1
            if isinstance(line, bytes):
                line = line.decode("utf-8")
            return line

        def __iter__(self):
            return self

        def __next__(self):
            while True:
                if self._buf == "" and not self._eof:
                    nxt = self._pull()
                    if nxt is None:
                        self._eof = True
                    else:
                        self._buf = nxt
                rec = self._parse()
                if rec is not None and rec != []:
                    return rec
                if self._eof:
                    if rec == []:
                        return rec
                    raise StopIteration

        def _parse(self):
            d = self._dialect
            delim = d.delimiter
            quotechar = d.quotechar or '"'
            escapechar = d.escapechar
            skipinit = d.skipinitialspace
            fields, cur = [], []
            i, n = 0, len(self._buf)
            in_quotes = False
            started = False
            while i < n:
                ch = self._buf[i]
                if in_quotes:
                    if ch == quotechar:
                        if i + 1 >= n and not self._eof:
                            return None  # a doubled quote may span the break
                        if d.doublequote and i + 1 < n and self._buf[i + 1] == quotechar:
                            cur.append(quotechar)
                            i += 2
                            continue
                        in_quotes = False
                        started = True
                        i += 1
                        continue
                    if escapechar is not None and ch == escapechar and i + 1 < n:
                        cur.append(self._buf[i + 1])
                        i += 2
                        continue
                    cur.append(ch)
                    i += 1
                    continue
                if skipinit and ch == " " and not started and not cur:
                    i += 1
                    continue
                if ch == delim:
                    fields.append("".join(cur))
                    cur = []
                    started = False
                    i += 1
                    continue
                if ch == quotechar and not started and not cur:
                    in_quotes = True
                    started = True
                    i += 1
                    continue
                if escapechar is not None and ch == escapechar and i + 1 < n:
                    cur.append(self._buf[i + 1])
                    started = True
                    i += 2
                    continue
                if ch == "\r" or ch == "\n":
                    rest = self._buf[i:]
                    if rest.startswith("\r\n"):
                        rest = rest[2:]
                    else:
                        rest = rest[1:]
                    fields.append("".join(cur))
                    self._buf = rest
                    return fields
                cur.append(ch)
                started = True
                i += 1
            if in_quotes:
                # unbalanced quotes at end of buffer: pull the next line
                if self._eof:
                    fields.append("".join(cur))
                    self._buf = ""
                    return fields
                nxt = self._pull()
                if nxt is None:
                    self._eof = True
                    fields.append("".join(cur))
                    self._buf = ""
                    return fields
                self._buf = self._buf + nxt
                return None  # retry with the joined buffer
            # record terminator missing at EOF
            fields.append("".join(cur))
            self._buf = ""
            return fields if fields != [""] else None

    def reader(csvfile, dialect="excel", **fmtparams):
        try:
            iter(csvfile)
        except TypeError:
            raise TypeError("'%s' object is not iterable" % type(csvfile).__name__)
        d = _resolve_dialect(dialect, fmtparams)
        _check_dialect_attrs(d)
        return _reader(csvfile, d)

    class _writer:
        """Pure-Python writer over the QUOTE_* rows (escapechar,
        doublequote). None always writes as ''."""

        def __init__(self, csvfile, d):
            self._file = csvfile
            self._dialect = d

        def _quote_field(self, v):
            d = self._dialect
            delim = d.delimiter
            quotechar = d.quotechar or '"'
            escapechar = d.escapechar
            if v is None:
                s = ""
            elif isinstance(v, str):
                s = v
            else:
                s = str(v)
            q = d.quoting
            needs = False
            if q == QUOTE_ALL:
                needs = True
            elif q == QUOTE_NONNUMERIC:
                needs = v is None or s == ""
                if not needs:
                    try:
                        complex(s)
                    except ValueError:
                        needs = True
            elif q == QUOTE_STRINGS:
                needs = isinstance(v, str)
            elif q == QUOTE_NOTNULL:
                needs = v is not None
            elif q == QUOTE_NONE:
                needs = False
            else:
                needs = (delim in s or quotechar in s
                         or "\r" in s or "\n" in s)
            if needs and q != QUOTE_NONE:
                if d.doublequote:
                    body = s.replace(quotechar, quotechar * 2)
                else:
                    body = s
                return quotechar + body + quotechar
            if escapechar is not None:
                out = []
                for c in s:
                    if c in (delim, escapechar, quotechar, "\r", "\n"):
                        out.append(escapechar + c)
                    else:
                        out.append(c)
                return "".join(out)
            if q == QUOTE_NONE and (delim in s or quotechar in s
                                    or "\r" in s or "\n" in s):
                raise Error("need to escape, but no escapechar set")
            return s

        def writerow(self, row):
            d = self._dialect
            # antipythony: a generator expression consumed by str.join
            # swallows mid-iteration exceptions on this runtime (documented
            # gap); the list comprehension raises QUOTE_NONE escape errors
            # exactly like CPython's writerow.
            return self._file.write(
                d.delimiter.join([self._quote_field(v) for v in row])
                + d.lineterminator
            )

        def writerows(self, rows):
            for row in rows:
                self.writerow(row)

    def writer(csvfile, dialect="excel", **fmtparams):
        d = _resolve_dialect(dialect, fmtparams)
        _check_dialect_attrs(d)
        return _writer(csvfile, d)

    def register_dialect(name, dialect=Dialect, **fmtparams):
        if isinstance(name, Dialect):
            dialect = name
            name = dialect._name
        if not isinstance(name, str):
            raise TypeError("name must be a string")
        if isinstance(dialect, str):
            base = _Dialect._registry.get(dialect)
            if base is None:
                raise Error("unknown dialect")
            class Dialect(base):
                pass
            for k, v in fmtparams.items():
                setattr(Dialect, k, v)
            dialect = Dialect
        elif isinstance(dialect, type) and issubclass(dialect, _BaseDialect):
            class Dialect(dialect):
                pass
            for k, v in fmtparams.items():
                setattr(Dialect, k, v)
            if dialect is _BaseDialect:
                _fill_defaults(Dialect)
            dialect = Dialect
        else:
            class _frominst(Dialect):
                pass
            for atn in ("delimiter", "quotechar", "escapechar", "doublequote",
                        "skipinitialspace", "lineterminator", "quoting"):
                setattr(_frominst, atn, getattr(dialect, atn, None))
            for k, v in fmtparams.items():
                setattr(_frominst, k, v)
            dialect = _frominst
        _check_dialect_attrs(dialect)
        # CPython registers a _csv.Dialect INSTANCE (get_dialect returns an
        # object whose type __name__ is "Dialect", not the bare class).
        _Dialect._registry[name] = dialect()

    def unregister_dialect(name):
        if _Dialect._registry.pop(name, None) is None:
            raise Error("unknown dialect")

    def get_dialect(name):
        d = _Dialect._registry.get(name)
        if d is None:
            raise Error("unknown dialect")
        return d

    def list_dialects():
        return list(_Dialect._registry.keys())

    def field_size_limit(*new_limit):
        old = _Dialect._limit[0]
        if new_limit:
            if len(new_limit) > 1:
                raise TypeError(
                    "field_size_limit() takes at most 1 argument (%d given)"
                    % len(new_limit))
            _Dialect._limit[0] = new_limit[0]
        return old

    return (reader, writer, register_dialect, unregister_dialect,
            get_dialect, list_dialects, field_size_limit)


(reader, writer, register_dialect, unregister_dialect,
 get_dialect, list_dialects, field_size_limit) = _build_engines()

# gh #279 kind faces: the seven re-exports are _csv C functions on the
# oracle face — stamp the fleet marker attr (gh #319 posture; the runtime
# type-name faces read it as builtin_function_or_method).
for _fn in (reader, writer, register_dialect, unregister_dialect,
            get_dialect, list_dialects, field_size_limit):
    try:
        _fn.__ap_cfunc__ = None
    except Exception:
        pass
del _fn
del _build_engines

# The registered built-in dialects (CPython Lib/csv.py exec order).
register_dialect("excel", excel)
register_dialect("excel-tab", excel_tab)
register_dialect("unix", unix_dialect)

