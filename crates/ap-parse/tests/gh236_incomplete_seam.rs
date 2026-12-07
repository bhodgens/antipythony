//! ap-parse seam unit check: parse_with_incompleteness classification.
use ap_parse::parse_with_incompleteness;

#[test]
fn incomplete_classification() {
    for src in ["def f():", "x = (1,", "s = \"abc"] {
        let e = parse_with_incompleteness(src).expect_err("must fail");
        assert!(
            e.incomplete,
            "source {src:?} must classify INCOMPLETE (msg: {})",
            e.message
        );
    }
    // gh #236 CPython-probed hard errors: "1 +" is invalid (dangling
    // operator), not incomplete; bad tokens/misindentation are hard.
    for src in ["1 +", "x === 1", "if True:\n    x=1\n        y=2\n"] {
        match parse_with_incompleteness(src) {
            Ok(_) => panic!("source {src:?} should fail"),
            Err(e) => assert!(
                !e.incomplete,
                "source {src:?} must classify HARD error (msg: {})",
                e.message
            ),
        }
    }
    // complete sources parse clean
    for src in ["x = 1", "def f(): pass", "1+1"] {
        assert!(
            parse_with_incompleteness(src).is_ok(),
            "{src:?} should parse"
        );
    }
}
