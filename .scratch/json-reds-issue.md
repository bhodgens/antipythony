## Verified differential probe (24 cases, 15 GREEN / 9 RED)

Probe: `.scratch/probe-json.py` (byte-exact stdout+stderr+rc vs /opt/homebrew/bin/python3.14, 3.14.7, binary rebuilt this session from main @ a29d62a9a). Findings: `.scratch/stdlib-json-findings.md`.

## The 9 REDs
- unread `default=` hook (dumps of non-serializable types).
- unread `object_hook=` (loads object reconstruction).
- unread `parse_int=` (loads int hook).
- int-key sort comparator no-op (sort_keys with non-str keys).
- `-Infinity` gap in the nursery parser.
- iterencode char-fragmenting (streaming output shape).
- two JSONDecodeError type-identity faces (raise-site type + .doc attribute).
- missing SyntaxWarning on invalid-escape strings.

## Cause class
json face band: the vendored json module's hooks never reach the native dumps/loads faces (kwargs-plurality gaps again - the #658 class) + nursery-parser completeness.
