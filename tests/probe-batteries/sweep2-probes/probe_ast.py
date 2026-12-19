"""Probe: ast — parse/dump/unparse/NodeTransformer/literal_eval (pure-object surface)."""
import ast

def t(name, fn):
    try:
        r = repr(fn())
    except Exception as e:
        r = "%s: %r" % (type(e).__name__, str(e))
    print("T %s -> %s" % (name, r))

def _fn_node():
    return ast.parse("def f():\n    pass").body[0]

def _named_gen_repr():
    def g():
        yield 1
    return repr(g()).split(" at ")[0]

t("parse-expr", lambda: ast.dump(ast.parse("1 + 2")))
t("parse-assign", lambda: ast.dump(ast.parse("x = 1")))
t("parse-call", lambda: ast.dump(ast.parse("f(a, b=c)")))
t("parse-mode-eval", lambda: ast.dump(ast.parse("1 + 2", mode="eval")))
t("parse-mode-exec-empty", lambda: ast.dump(ast.parse("", mode="exec")))
t("parse-syntax-error", lambda: ast.parse("def f(:"))
t("parse-type-comments", lambda: ast.parse("x = 1  # type: int", type_comments=True) is not None)
t("parse-unicode", lambda: ast.dump(ast.parse("héllo = 1")))
t("parse-walrus", lambda: ast.parse("a := 1", mode="eval") is not None)
t("parse-match", lambda: ast.dump(ast.parse("match x:\n    case 1: pass"))[:60])
t("literal-eval-int", lambda: ast.literal_eval("42"))
t("literal-eval-str", lambda: ast.literal_eval("'hello'"))
t("literal-eval-list", lambda: ast.literal_eval("[1, [2, 3], 'a']"))
t("literal-eval-dict", lambda: ast.literal_eval("{'a': 1}"))
t("literal-eval-tuple-paren", lambda: ast.literal_eval("(1, 2)"))
t("literal-eval-tuple-bare", lambda: ast.literal_eval("1, 2"))
t("literal-eval-binop", lambda: ast.literal_eval("1 + 2"))
t("literal-eval-name", lambda: ast.literal_eval("x"))
t("literal-eval-call", lambda: ast.literal_eval("f(1)"))
t("literal-eval-neg-num", lambda: ast.literal_eval("-5"))
t("literal-eval-pow", lambda: ast.literal_eval("2 ** 3"))
t("literal-eval-bytes", lambda: ast.literal_eval("b'abc'"))
t("literal-eval-set", lambda: ast.literal_eval("{1, 2}"))
t("literal-eval-fstring", lambda: ast.literal_eval("f'{1}'"))
t("get-docstring-module", lambda: ast.get_docstring(ast.parse('"""module doc"""\nx = 1')))
t("get-docstring-fn", lambda: ast.get_docstring(_fn_node()))
t("get-docstring-none", lambda: ast.get_docstring(ast.parse("def f():\n    pass").body[0]))
t("get-docstring-clean", lambda: ast.get_docstring(ast.parse('"""\n    indented\n    doc\n    """\nx=1'), clean=True))
t("get-docstring-unclean", lambda: ast.get_docstring(ast.parse('"""\n    indented\n    doc\n    """\nx=1'), clean=False))
t("node-type-name", lambda: type(ast.parse("x")).__name__)
t("iter-fields", lambda: list(ast.iter_fields(ast.Name(id="q"))))
t("iter-child-nodes", lambda: [type(n).__name__ for n in ast.iter_child_nodes(ast.parse("x = 1"))])
t("walk-nodes", lambda: [type(n).__name__ for n in ast.walk(ast.parse("f(1 + 2)"))])
t("node-unknown-attr", lambda: ast.Name(id="x").zzz)
t("node-no-kwargs", lambda: ast.Name())
t("node-set-ctx", lambda: (lambda n: (setattr(n, "ctx", None), "set-ok")[1])(ast.Name(id="x")))
t("fix-missing-locations", lambda: (lambda n: (ast.fix_missing_locations(n), n.lineno, n.col_offset)[1:])(ast.Name(id="y")))
t("increment-lineno", lambda: (lambda n: (ast.increment_lineno(n, 5), n.lineno)[1])(ast.parse("x\ny").body[0]))
t("copy-location", lambda: (lambda a, b: (ast.copy_location(b, a), b.lineno == a.lineno)[1])(ast.parse("x").body[0], ast.Name(id="z")))
t("unparse-simple", lambda: ast.unparse(ast.parse("x = 1")))
t("unparse-call", lambda: ast.unparse(ast.parse("f(a, *b, **c)")))
t("unparse-ifexp", lambda: ast.unparse(ast.parse("a if b else c")))
t("unparse-fstring", lambda: ast.unparse(ast.parse("f'x={x}'")))
t("unparse-walrus", lambda: ast.unparse(ast.parse("(x := 5)")))
t("unparse-delete", lambda: ast.unparse(ast.parse("del x, y")))
t("unparse-global", lambda: ast.unparse(ast.parse("global a, b")))
t("unparse-slice", lambda: ast.unparse(ast.parse("x[1:2:3]")))
t("unparse-lambda", lambda: ast.unparse(ast.parse("lambda x, y=1: x")))
t("unparse-decorator", lambda: ast.unparse(ast.parse("@d\ndef f(): pass")))
t("unparse-await", lambda: ast.unparse(ast.parse("async def f():\n    await g()")))
t("transform-name", lambda: ast.unparse(_NameUpper().visit(ast.parse("x + y"))))
t("transform-constant", lambda: ast.dump(_ConstFold().visit(ast.parse("1 + 1")), annotate_fields=False))
t("visit-count", lambda: _visit_count(ast.parse("x = 1")))
t("constant-value-type", lambda: type(ast.Constant(value=42)).__name__)
t("Constant-eq", lambda: ast.Constant(value=1) == ast.Constant(value=1))
t("Constant-repr", lambda: repr(ast.Constant(value="s")))
t("node-missing-required", lambda: ast.Assign())
t("parse-BytesLiteral", lambda: ast.dump(ast.parse("b'x'"))[:70])
t("compile-only-ast", lambda: type(compile("x=1", "<s>", "exec", ast.PyCF_ONLY_AST)).__name__)
t("PyCF-flags-const", lambda: ast.PyCF_ONLY_AST != 0)
t("dump-indent", lambda: ast.dump(ast.parse("x = 1"), indent=4)[:40])
t("dump-no-annotations", lambda: ast.dump(ast.parse("x = 1"), annotate_fields=False))
t("dump-include-attrs", lambda: ast.dump(ast.Name(id="x"), include_attributes=True))

class _NameUpper(ast.NodeTransformer):
    def visit_Name(self, node):
        return ast.Name(id=node.id.upper(), ctx=node.ctx)

class _ConstFold(ast.NodeTransformer):
    def visit_BinOp(self, node):
        l = ast.literal_eval(node.left) if isinstance(node.left, ast.Constant) else None
        r = ast.literal_eval(node.right) if isinstance(node.right, ast.Constant) else None
        if l is not None and r is not None:
            return ast.Constant(value=l + r)
        return node

def _visit_count(tree):
    c = [0]
    class V(ast.NodeVisitor):
        def generic_visit(self, node):
            c[0] += 1
            super().generic_visit(node)
    V().visit(tree)
    return c[0]
