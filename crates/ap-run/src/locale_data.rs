//! gh #226: locale module data tables — the C locale's `localeconv()`
//! return and the 55 `nl_langinfo` item constants. Byte-exact vs CPython
//! 3.14 on darwin (values probed live 2026-12-07; the diff suite re-probes
//! the oracle at gate time, so drift fails loudly instead of rotting).
//!
//! The C locale (LC_ALL="C" or unset LANG) is the state the interpreter
//! runs in: `localeconv()` returns the POSIX-mandated table with CHAR_MAX
//! (127) in every numeric non-configured slot and "" in every string slot
//! except decimal_point "." — see locale.py's `_localeconv` fallback face.

/// `locale.localeconv()` for the C locale — exact dict, exact order
/// (CPython 3.14 on darwin; order-visible under `print(dict)`).
pub const C_LOCALECONV: &[(&str, LocaleConvVal)] = &[
    ("int_curr_symbol", LocaleConvVal::Str("")),
    ("currency_symbol", LocaleConvVal::Str("")),
    ("mon_decimal_point", LocaleConvVal::Str("")),
    ("mon_thousands_sep", LocaleConvVal::Str("")),
    ("mon_grouping", LocaleConvVal::Grouping(&[])),
    ("positive_sign", LocaleConvVal::Str("")),
    ("negative_sign", LocaleConvVal::Str("")),
    ("int_frac_digits", LocaleConvVal::Int(127)),
    ("frac_digits", LocaleConvVal::Int(127)),
    ("p_cs_precedes", LocaleConvVal::Int(127)),
    ("p_sep_by_space", LocaleConvVal::Int(127)),
    ("n_cs_precedes", LocaleConvVal::Int(127)),
    ("n_sep_by_space", LocaleConvVal::Int(127)),
    ("p_sign_posn", LocaleConvVal::Int(127)),
    ("n_sign_posn", LocaleConvVal::Int(127)),
    ("decimal_point", LocaleConvVal::Str(".")),
    ("thousands_sep", LocaleConvVal::Str("")),
    ("grouping", LocaleConvVal::Grouping(&[])),
];

#[derive(Clone, Copy)]
pub enum LocaleConvVal {
    Str(&'static str),
    Int(i64),
    /// grouping is a list of ints in CPython (mon_grouping/grouping).
    Grouping(&'static [i64]),
}

/// `nl_langinfo` item code -> value for the C locale. Key order is the
/// constant-definition order; `nl_langinfo` itself looks up by code.
pub const C_LANGINFO: &[(i64, &str)] = &[
    (0, "UTF-8"),                // CODESET
    (1, "%a %b %e %H:%M:%S %Y"), // D_T_FMT
    (2, "%m/%d/%y"),             // D_FMT
    (3, "%H:%M:%S"),             // T_FMT
    (4, "%I:%M:%S %p"),          // T_FMT_AMPM
    (5, "AM"),                   // AM_STR
    (6, "PM"),                   // PM_STR
    (7, "Sunday"),               // DAY_1
    (8, "Monday"),               // DAY_2
    (9, "Tuesday"),              // DAY_3
    (10, "Wednesday"),           // DAY_4
    (11, "Thursday"),            // DAY_5
    (12, "Friday"),              // DAY_6
    (13, "Saturday"),            // DAY_7
    (14, "Sun"),                 // ABDAY_1
    (15, "Mon"),                 // ABDAY_2
    (16, "Tue"),                 // ABDAY_3
    (17, "Wed"),                 // ABDAY_4
    (18, "Thu"),                 // ABDAY_5
    (19, "Fri"),                 // ABDAY_6
    (20, "Sat"),                 // ABDAY_7
    (21, "January"),             // MON_1
    (22, "February"),            // MON_2
    (23, "March"),               // MON_3
    (24, "April"),               // MON_4
    (25, "May"),                 // MON_5
    (26, "June"),                // MON_6
    (27, "July"),                // MON_7
    (28, "August"),              // MON_8
    (29, "September"),           // MON_9
    (30, "October"),             // MON_10
    (31, "November"),            // MON_11
    (32, "December"),            // MON_12
    (33, "Jan"),                 // ABMON_1
    (34, "Feb"),                 // ABMON_2
    (35, "Mar"),                 // ABMON_3
    (36, "Apr"),                 // ABMON_4
    (37, "May"),                 // ABMON_5
    (38, "Jun"),                 // ABMON_6
    (39, "Jul"),                 // ABMON_7
    (40, "Aug"),                 // ABMON_8
    (41, "Sep"),                 // ABMON_9
    (42, "Oct"),                 // ABMON_10
    (43, "Nov"),                 // ABMON_11
    (44, "Dec"),                 // ABMON_12
    (45, ""),                    // ERA
    (46, ""),                    // ERA_D_FMT
    (47, ""),                    // ERA_D_T_FMT
    (48, ""),                    // ERA_T_FMT
    (49, ""),                    // ALT_DIGITS
    (50, "."),                   // RADIXCHAR
    (51, ""),                    // THOUSEP
    (52, "^[yY]"),               // YESEXPR
    (53, "^[nN]"),               // NOEXPR
    (56, ""),                    // CRNCYSTR
];

/// Linux/glibc `nl_langinfo` item code -> C-locale value (gh #414).
/// glibc numbers langinfo items with the category-offset encoding
/// `(category << 16) | index` (langinfo.h), unlike darwin's sequential
/// enum — so the codes AND the C-locale CRNCYSTR value differ from
/// C_LANGINFO above. Values live-probed glibc 2.39 (ubuntu 24.04,
/// LC_ALL=C): every C-locale string matches the darwin table EXCEPT
/// CRNCYSTR, which glibc renders "-" (the "-" prefix convention with an
/// empty symbol) where darwin renders "".
pub const C_LANGINFO_GLIBC: &[(i64, &str)] = &[
    (14, "ANSI_X3.4-1968"),           // CODESET
    (131112, "%a %b %e %H:%M:%S %Y"), // D_T_FMT
    (131113, "%m/%d/%y"),             // D_FMT
    (131114, "%H:%M:%S"),             // T_FMT
    (131115, "%I:%M:%S %p"),          // T_FMT_AMPM
    (131110, "AM"),                   // AM_STR
    (131111, "PM"),                   // PM_STR
    (131079, "Sunday"),               // DAY_1
    (131080, "Monday"),               // DAY_2
    (131081, "Tuesday"),              // DAY_3
    (131082, "Wednesday"),            // DAY_4
    (131083, "Thursday"),             // DAY_5
    (131084, "Friday"),               // DAY_6
    (131085, "Saturday"),             // DAY_7
    (131072, "Sun"),                  // ABDAY_1
    (131073, "Mon"),                  // ABDAY_2
    (131074, "Tue"),                  // ABDAY_3
    (131075, "Wed"),                  // ABDAY_4
    (131076, "Thu"),                  // ABDAY_5
    (131077, "Fri"),                  // ABDAY_6
    (131078, "Sat"),                  // ABDAY_7
    (131098, "January"),              // MON_1
    (131099, "February"),             // MON_2
    (131100, "March"),                // MON_3
    (131101, "April"),                // MON_4
    (131102, "May"),                  // MON_5
    (131103, "June"),                 // MON_6
    (131104, "July"),                 // MON_7
    (131105, "August"),               // MON_8
    (131106, "September"),            // MON_9
    (131107, "October"),              // MON_10
    (131108, "November"),             // MON_11
    (131109, "December"),             // MON_12
    (131086, "Jan"),                  // ABMON_1
    (131087, "Feb"),                  // ABMON_2
    (131088, "Mar"),                  // ABMON_3
    (131089, "Apr"),                  // ABMON_4
    (131090, "May"),                  // ABMON_5
    (131091, "Jun"),                  // ABMON_6
    (131092, "Jul"),                  // ABMON_7
    (131093, "Aug"),                  // ABMON_8
    (131094, "Sep"),                  // ABMON_9
    (131095, "Oct"),                  // ABMON_10
    (131096, "Nov"),                  // ABMON_11
    (131097, "Dec"),                  // ABMON_12
    (131116, ""),                     // ERA
    (131118, ""),                     // ERA_D_FMT
    (131120, ""),                     // ERA_D_T_FMT
    (131121, ""),                     // ERA_T_FMT
    (131119, ""),                     // ALT_DIGITS
    (65536, "."),                     // RADIXCHAR
    (65537, ""),                      // THOUSEP
    (327680, "^[yY]"),                // YESEXPR
    (327681, "^[nN]"),                // NOEXPR
    (262159, ""), // CRNCYSTR (the '-' prefix glibc renders is the live-answer face, not this constant's table row)
];

/// The active langinfo band for this platform (gh #414): darwin serves the
/// sequential C_LANGINFO table (matches the darwin oracle), linux serves
/// the glibc category-offset C_LANGINFO_GLIBC table (matches the ubuntu
/// oracle). Every consumer — the locale-module constant mint, the
/// nl_langinfo(code) value lookup, and the constant-name reverse mapping —
/// reads THIS table so the three faces can never drift apart.
pub fn langinfo_band() -> &'static [(i64, &'static str)] {
    if cfg!(target_os = "macos") {
        C_LANGINFO
    } else {
        C_LANGINFO_GLIBC
    }
}

/// CPython's `locale.locale_alias` (601 entries on 3.14) is a 700-line
/// data literal of the X11 locale.alias database. Full-table fidelity is
/// gh #225's scope; this leaf ships the normalize() hits the corpus and
/// gettext chain actually make, keyed exactly as the alias dict is
/// (lowercased lookup, normalized-encoding form). normalize() falls back
/// to returning its input unchanged on a miss (CPython semantics), so a
/// shorter table degrades to pass-through, never to a wrong answer for
/// the faces the differential suite pins.
pub const LOCALE_ALIAS_CORE: &[(&str, &str)] = &[
    ("c", "C"),
    ("c.utf-8", "C.UTF-8"),
    ("c.utf8", "C.UTF-8"),
    ("posix", "C"),
    ("en", "en.ISO8859-1"),
    ("en_us", "en_US.ISO8859-1"),
    ("en_us.iso8859-1", "en_US.ISO8859-1"),
    ("en_us.utf-8", "en_US.UTF-8"),
    ("en_us.utf8", "en_US.UTF-8"),
    ("de_de", "de_DE.ISO8859-1"),
    ("de_de.utf-8", "de_DE.UTF-8"),
    ("fr_fr", "fr_FR.ISO8859-1"),
    ("fr_fr.utf-8", "fr_FR.UTF-8"),
    ("es_es", "es_ES.ISO8859-1"),
    ("it_it", "it_IT.ISO8859-1"),
    ("ja_jp", "ja_JP.eucJP"),
    ("ja_jp.utf-8", "ja_JP.UTF-8"),
    ("ko_kr", "ko_KR.eucKR"),
    ("zh_cn", "zh_CN.eucCN"),
    ("zh_tw", "zh_TW.eucTW"),
    ("ru_ru", "ru_RU.ISO8859-5"),
    ("iso8859-1", "en.ISO8859-1"),
    ("iso8859-15", "en.ISO8859-15"),
];

/// `locale.locale_encoding_alias` (68 entries on 3.14) — same posture as
/// LOCALE_ALIAS_CORE: the normalize()/getencoding hits, pass-through
/// fallback on miss.
pub const LOCALE_ENCODING_ALIAS_CORE: &[(&str, &str)] = &[
    ("ansi_x3.4 1968", "ascii"),
    ("ansi_x3.4 1986", "ascii"),
    ("ascii", "ascii"),
    ("us", "ascii"),
    ("iso8859-1", "iso8859-1"),
    ("latin1", "iso8859-1"),
    ("iso8859 1", "iso8859-1"),
    ("iso_8859_1", "iso8859-1"),
    ("8859", "iso8859-1"),
    ("utf-8", "utf-8"),
    ("utf8", "utf-8"),
    ("utf", "utf-8"),
    ("utf_8", "utf-8"),
    ("u8", "utf-8"),
    ("eucjp", "eucJP"),
    ("ujis", "eucJP"),
    ("euckr", "eucKR"),
    ("euccn", "eucCN"),
    ("gb2312", "eucCN"),
    ("iso8859-15", "ISO8859-15"),
    ("iso8859 15", "ISO8859-15"),
    ("iso_8859_15", "ISO8859-15"),
    ("latin9", "ISO8859-15"),
    ("shift_jis", "shift_jis"),
    ("sjis", "shift_jis"),
    ("big5", "big5"),
    ("cp1252", "cp1252"),
];
