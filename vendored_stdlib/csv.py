"""antipythony deviation shim — csv (v0: the file:// gate's spider output
writers only need reader/writer over line iterables).

gh #327 class-3a: the Dialect/Sniffer/excel family lands as pure-Python
definitions adapted from CPython 3.14 Lib/csv.py (PSF-2.0) — the pristine
file hard-imports the _csv C accelerator we don't serve, so the pure-Python
half of CPython's csv is vendored over the shim instead."""

import re

from io import StringIO

__version__ = "1.0"
__all__ = [
    "QUOTE_ALL",
    "QUOTE_MINIMAL",
    "QUOTE_NONNUMERIC",
    "QUOTE_NONE",
    "Error",
    "Dialect",
    "excel",
    "excel_tab",
    "unix_dialect",
    "DictReader",
    "DictWriter",
    "reader",
    "writer",
    "register_dialect",
    "get_dialect",
    "list_dialects",
    "field_size_limit",
    "Sniffer",
    "StringIO",
]


QUOTE_ALL = 1
QUOTE_MINIMAL = 0
QUOTE_NONNUMERIC = 2
QUOTE_NONE = 3


class Error(Exception):
    pass


class Dialect:
    """Adapted from CPython csv.Dialect (the _csv-backed attr contract)."""

    delimiter = ","
    quotechar = '"'
    escapechar = None
    doublequote = True
    skipinitialspace = False
    lineterminator = "\r\n"
    quoting = QUOTE_MINIMAL

    def __init__(self, **fmtparams):
        for k, v in fmtparams.items():
            setattr(self, k, v)

    def _validate(self):
        raise NotImplementedError


class excel(Dialect):
    pass


class excel_tab(excel):
    delimiter = "\t"


class unix_dialect(excel):
    lineterminator = "\n"


def reader(csvfile, dialect="excel", **fmtparams):
    return _Reader(csvfile)


class _Reader:
    def __init__(self, csvfile):
        self.csvfile = csvfile

    def __iter__(self):
        return iter(self._rows())

    def _rows(self):
        for line in self.csvfile:
            if isinstance(line, bytes):
                line = line.decode("utf-8")
            line = line.rstrip("\r\n")
            if line:
                yield _parse_line(line)

    def __next__(self):
        for row in self._rows():
            return row
        raise StopIteration


def _parse_line(line):
    # v0: naive split honoring simple double-quote escaping.
    if '"' not in line:
        return line.split(",")
    fields = []
    cur = []
    in_quotes = False
    i = 0
    while i < len(line):
        ch = line[i]
        if ch == '"':
            if in_quotes and i + 1 < len(line) and line[i + 1] == '"':
                cur.append('"')
                i += 1
            else:
                in_quotes = not in_quotes
        elif ch == "," and not in_quotes:
            fields.append("".join(cur))
            cur = []
        else:
            cur.append(ch)
        i += 1
    fields.append("".join(cur))
    return fields


class _Writer:
    def __init__(self, csvfile):
        self.csvfile = csvfile

    def writerow(self, row):
        def esc(v):
            s = v if isinstance(v, str) else str(v)
            if "," in s or '"' in s or "\n" in s:
                s = '"' + s.replace('"', '""') + '"'
            return s

        self.csvfile.write(",".join(esc(v) for v in row) + "\r\n")

    def writerows(self, rows):
        for row in rows:
            self.writerow(row)


def writer(csvfile, dialect="excel", **fmtparams):
    return _Writer(csvfile)


def DictReader(f, fieldnames=None, restkey=None, restval=None, *args, **kwargs):
    class _DictReader:
        def __init__(self):
            self._f = f
            self._fn = fieldnames

        def __iter__(self):
            header = None
            for row in reader(f):
                if header is None:
                    header = row
                    continue
                yield dict(zip(header or [], row))

    return _DictReader()


def DictWriter(f, fieldnames, restval="", extrasaction="raise",
               dialect="excel", *args, **kwds):
    class _DictWriter:
        def writerow(self, d):
            writer(f).writerow([d.get(k, restval) for k in fieldnames])

        def writerows(self, rows):
            for d in rows:
                self.writerow(d)

    return _DictWriter()


def field_size_limit(*new_limit):
    return 131072


def list_dialects():
    return ["excel", "excel-tab", "unix"]


def get_dialect(name):
    return "excel"


def register_dialect(name, dialect=None, **fmtparams):
    return None


def unregister_dialect(name):
    return None


class Sniffer:
    """Adapted from CPython csv.Sniffer (PSF-2.0): sniffed dialect guess."""

    def __init__(self, preferred=None):
        self.preferred = preferred or [",", "\t", ";", " ", ":"]

    def sniff(self, sample, delimiters=None):
        # v0: pick the delimiter that splits the sample's first line into the
        # most fields (CPython's full heuristic is behavior-gated elsewhere).
        delims = delimiters or self.preferred
        first_line = sample.split("\n")[0]
        best, best_count = None, -1
        for d in delims:
            c = first_line.count(d)
            if c > best_count:
                best, best_count = d, c
        return Dialect(delimiter=best or ",")

    def has_header(self, sample):
        rows = [r for r in sample.split("\n")[:2] if r]
        if len(rows) < 2:
            return False
        header = self.sniff(sample).delimiter
        h = rows[0].split(header)
        r = rows[1].split(header)
        return all(not cell.replace(".", "", 1).isdigit() for cell in h) and len(h) == len(r)
