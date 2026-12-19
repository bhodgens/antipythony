"""Probe: gettext — NullTranslations/GNUTranslations surface + dgettext error paths.
Uses a real msgfmt-built .mo (verified working on the oracle) so the .mo rows
measure the GNUTranslations parser, not a corrupt-file error path."""
import gettext
import os

def t(name, fn):
    try:
        r = repr(fn())
    except Exception as e:
        r = "%s: %r" % (type(e).__name__, str(e))
    print("T %s -> %s" % (name, r))

t("nulltranslation-gettext", lambda: gettext.NullTranslations().gettext("hello"))
t("nulltranslation-ngettext", lambda: gettext.NullTranslations().ngettext("%d file", "%d files", 1))
t("nulltranslation-ngettext-pl", lambda: gettext.NullTranslations().ngettext("%d file", "%d files", 5))
t("nulltranslation-info", lambda: gettext.NullTranslations().info())
t("nulltranslation-charset", lambda: gettext.NullTranslations().charset())
t("nulltranslation-output", lambda: (lambda nt: (nt.set_output_charset("utf-8"), nt.get_output_charset())[1])(gettext.NullTranslations()))
t("nulltranslation-add-fallback", lambda: (lambda nt: (nt.add_fallback(gettext.NullTranslations()), nt.gettext("x"))[1])(gettext.NullTranslations()))
t("translation-class", lambda: gettext.translation.__module__)
t("find-nonexistent", lambda: gettext.find("nosuchdomain_nope", "/nonexistent/path"))
t("dgettext-nonexistent", lambda: gettext.dgettext("nosuchdomain_nope", "hello"))
t("dngettext-nonexistent", lambda: gettext.dngettext("nosuchdomain_nope", "%d f", "%d fs", 3))
t("gettext-nonexistent", lambda: gettext.gettext("hello world"))
t("ngettext-nonexistent", lambda: gettext.ngettext("%d apple", "%d apples", 2))
t("pgettext-nonexistent", lambda: gettext.pgettext("ctx", "hello"))
t("translation-missing-localedir", lambda: gettext.translation("nosuchdomain_nope", localedir="/nonexistent", fallback=True).gettext("x"))
t("translation-no-fallback-raises", lambda: gettext.translation("nosuchdomain_nope", localedir="/nonexistent"))
t("c2py-simple", lambda: gettext.c2py("n == 1")(1))
t("c2py-plural", lambda: gettext.c2py("n != 1")(2))
t("c2py-complex", lambda: gettext.c2py("n%10==1 && n%100!=11 ? 0 : n%10>=2 && n%10<=4 ? 1 : 2")(21))
t("c2py-error", lambda: gettext.c2py("n === 1"))
t("c2py-badname", lambda: gettext.c2py("m == 1"))
t("localedir-defaults", lambda: [n for n in dir(gettext) if not n.startswith("_")][:30])

import tempfile
d = tempfile.mkdtemp()
localedir = os.path.join(d, "fr", "LC_MESSAGES")
os.makedirs(localedir)
os.system("printf 'msgid \"\"\\nmsgstr \"\"\\n\"Content-Type: text/plain; charset=UTF-8\\\\n\"\\n\\nmsgid \"apple\"\\nmsgstr \"pomme\"\\n\\nmsgid \"%%d apple\"\\nmsgid_plural \"%%d apples\"\\nmsgstr[0] \"%%d pomme\"\\nmsgstr[1] \"%%d pommes\"\\n' > /tmp/sweep2_testdom.po && msgfmt -o %s/testdom.mo /tmp/sweep2_testdom.po 2>/dev/null || true" % os.path.join(localedir, "").replace("%", "%%").rstrip("/"))
t("find-real", lambda: gettext.find("testdom", d, languages=["fr"]))
t("mo-exists", lambda: os.path.exists(os.path.join(localedir, "testdom.mo")))
t("translation-real", lambda: gettext.translation("testdom", d, languages=["fr"], fallback=True).gettext("apple"))
t("ngettext-real", lambda: gettext.translation("testdom", d, languages=["fr"], fallback=True).ngettext("%d apple", "%d apples", 1))
t("ngettext-real-pl", lambda: gettext.translation("testdom", d, languages=["fr"], fallback=True).ngettext("%d apple", "%d apples", 3))
t("info-real", lambda: gettext.translation("testdom", d, languages=["fr"], fallback=True).info())
t("charset-real", lambda: gettext.translation("testdom", d, languages=["fr"], fallback=True).charset())
t("mo-corrupt", lambda: _corrupt_mo(d))

def _corrupt_mo(dirpath):
    d2 = os.path.abspath(os.path.join(dirpath, "..", "badloc"))
    loc = os.path.join(d2, "en", "LC_MESSAGES")
    os.makedirs(loc, exist_ok=True)
    with open(os.path.join(loc, "corrupt.mo"), "wb") as f:
        f.write(b"\x00" * 64)
    try:
        return repr(gettext.translation("corrupt", d2, languages=["en"], fallback=False).gettext("x"))
    except Exception as e:
        return "%s: %s" % (type(e).__name__, e)
