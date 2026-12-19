"""Probe: difflib — SequenceMatcher ops, unified/context diff, get_close_matches."""
import difflib

def t(name, fn):
    try:
        r = repr(fn())
    except Exception as e:
        r = "%s: %r" % (type(e).__name__, str(e))
    print("T %s -> %s" % (name, r))

a = "qabxcd"
b = "abycdf"
t("sm-opcodes", lambda: difflib.SequenceMatcher(None, a, b).get_opcodes())
t("sm-matching-blocks", lambda: difflib.SequenceMatcher(None, a, b).get_matching_blocks())
t("sm-ratio", lambda: round(difflib.SequenceMatcher(None, a, b).ratio(), 5))
t("sm-quick-words", lambda: difflib.SequenceMatcher(None, "abcdef", "fabced").quick_ratio())
t("sm-isjunk", lambda: difflib.SequenceMatcher(lambda x: x == " ", "one two", "two one").ratio())
s1 = ["bacon\n", "eggs\n", "ham\n", "guido\n", "python\n", "tracy\n", "fred\n", "raymond\n"]
s2 = ["bacon\n", "ham\n", "guido\n", "fred\n", "tracy\n", "martha\n", "raymond\n"]
t("ndiff", lambda: list(difflib.ndiff(s1, s2)))
t("unified-diff", lambda: list(difflib.unified_diff(s1, s2, "file1", "file2")))
t("unified-n0", lambda: list(difflib.unified_diff(["a\n"], ["b\n"], n=0)))
t("unified-empty-both", lambda: list(difflib.unified_diff([], [])))
t("unified-no-eol", lambda: list(difflib.unified_diff(["a"], ["b"])))
t("context-diff", lambda: list(difflib.context_diff(s1, s2, "file1", "file2")))
t("context-n0", lambda: list(difflib.context_diff(["a\n"], ["b\n"], n=0)))
t("close-matches", lambda: difflib.get_close_matches("appel", ["ape", "apple", "peach", "puppy"], n=3))
t("close-matches-cutoff", lambda: difflib.get_close_matches("appel", ["ape", "apple", "peach", "puppy"], n=3, cutoff=0.9))
t("close-matches-empty", lambda: difflib.get_close_matches("xyz", ["ape", "apple"]))
t("restore-count", lambda: len(list(difflib.restore(list(difflib.ndiff(s1, s2)), 1))))
t("restore-content", lambda: list(difflib.restore(list(difflib.ndiff(s1, s2)), 1)))
t("sm-autojunk", lambda: difflib.SequenceMatcher(None, "a" * 100 + "b", "a" * 100 + "c").autojunk)
t("sm-long-ratio", lambda: round(difflib.SequenceMatcher(None, "a" * 100 + "b", "a" * 100 + "c").ratio(), 5))
t("sm-identical", lambda: difflib.SequenceMatcher(None, "abc", "abc").ratio())
t("sm-disjoint", lambda: difflib.SequenceMatcher(None, "abc", "xyz").ratio())
t("sm-empty", lambda: difflib.SequenceMatcher(None, "", "x").ratio())
t("sm-get-grouped-opcodes", lambda: list(difflib.SequenceMatcher(None, s1, s2).get_grouped_opcodes()))
t("sm-find-longest", lambda: difflib.SequenceMatcher(None, a, b).find_longest_match(0, len(a), 0, len(b)))
t("htmldiff-smoke", lambda: len(difflib.HtmlDiff().make_table(s1, s2)) > 100)
t("sm-opcodes-identical-lists", lambda: difflib.SequenceMatcher(None, [1,2], [1,2]).get_opcodes())
t("sm-junk-heuristic-ratio", lambda: round(difflib.SequenceMatcher(None, "ab" * 3, "ab" * 3 + "b").ratio(), 5))
t("sm-set-seq2-after", lambda: (lambda sm: (sm.set_seq2("qabxcd"), round(sm.ratio(), 5))[1])(difflib.SequenceMatcher(None, "abycdf")))
t("sm-b2j-keyerror-guard", lambda: difflib.SequenceMatcher(None, "abc", "").get_matching_blocks())
t("restore-gen-repr", lambda: _gen_repr())
t("gen-repr-minimal", lambda: repr((lambda: (yield 1))()))
t("gen-repr-named", lambda: _named_gen_repr())

def _gen_repr():
    g = difflib.restore(list(difflib.ndiff(s1, s2)), 1)
    return "<generator object restore" in repr(g)

def _named_gen_repr():
    def g():
        yield 1
    return repr(g()).split(" at ")[0]

t("htmldiff-file", lambda: len(difflib.HtmlDiff().make_file(s1, s2)) > 100)
