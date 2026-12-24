"""Synthetic Go sources only. Sites point at the selector name, in bytes."""
from pathlib import Path
import re
from tempfile import TemporaryDirectory
import unittest

import evidence


class EvidenceTest(unittest.TestCase):
    def setUp(self):
        d = TemporaryDirectory()
        self.addCleanup(d.cleanup)
        self.root = Path(d.name)

    def task(self, code, receiver='r *Box'):
        files = {'def.go': f'package p\nfunc ({receiver}) Check() {{}}\n',
                 'calls.go': 'package p\n' + code}
        sites = []
        for file, text in files.items():
            data = text.encode()
            (self.root / file).write_bytes(data)
            line, caller = 1, '<module>'
            for i, body in enumerate(data.split(b'\n'), 1):
                head = re.match(rb'func (?:\(.*?\) )?(\w+)', body)
                if head:
                    line, caller = i, head[1].decode()
                for m in re.finditer(rb'\bCheck\b', body):
                    offset = sum(len(s)+1 for s in data.split(b'\n')[:i-1]) + m.start()
                    sites.append(dict(Key=f'{file}:{offset}', File=file, Offset=offset, Line=i,
                                      Caller=f'{file}:{line}#{caller}'))
        return dict(Package='p', Target=sites[0]['Caller'], Name='Check',
                    Def=sites[0], Sites=sites[1:])

    def test_budget_and_stable_order(self):
        t = self.task('''func (b *Box) Run(a, c *Box, d Other) {
    d.Check()
    mystery().Check()
    a.Check()
    b.Check()
    c.Check()
    new(Box).Check()
}''')
        ids = list(range(6))
        self.assertEqual(evidence.menu(self.root, t, ids), [1, 2, 3, 4, 5])
        self.assertEqual(evidence.menu(self.root, t, ids, 1), [3])
        self.assertEqual(evidence.menu(self.root, t, ids, 3), [2, 3, 5])
        self.assertEqual(evidence.menu(self.root, t, ids, 6), ids)
        self.assertEqual(evidence.menu(self.root, t, [0, 1, 4], 2), [1, 4])
        self.assertEqual(evidence.menu(self.root, t, ids, 0), [])
        self.assertTrue(all(not evidence.context(self.root, t, i) for i in ids))

    def test_construction_and_context(self):
        t = self.task('''func Run() {
    y := NewOther()
    y.Check()
    var a, z *Box
    a.Check()
    b := &Box{}
    b.Check()
    c, err := NewBox()
    c.Check()
    var d = Other{}
    d.Check()
    e := new(Other)
    e.Check()
    var f *external.Box
    f.Check()
}''')
        ids = list(range(7))
        self.assertEqual(evidence.menu(self.root, t, ids), [0, 1, 2, 3])
        self.assertEqual(evidence.menu(self.root, t, ids, 3), [1, 2, 3])
        self.assertEqual(evidence.context(self.root, t, 1), 'var a, z *Box')
        self.assertEqual(evidence.context(self.root, t, 3), 'c, err := NewBox()')
        self.assertEqual(evidence.context(self.root, t, 4), 'var d = Other{}')

    def test_generics_comments_utf8_and_method_expressions(self):
        t = self.task('''func Run(δ *Box[int]) {
    // δ := new(Other)
    _ = `δ := Other{}`
    _ = "δ := Other{}"; δ./* hi */Check()
    (*Box[int]).Check(δ)
    (&Box[int]{}).Check()
    Other{}.Check()
}''', receiver='*Box[T]')
        ids = list(range(4))
        self.assertEqual(evidence.menu(self.root, t, ids), [0, 1, 2])
        self.assertEqual(evidence.menu(self.root, t, ids, 2), [1, 2])
        self.assertEqual(evidence.context(self.root, t, 0), '')

    def test_shadowing_and_uncertain_selectors(self):
        t = self.task('''func (b *Other) Run() {
    b.Check()
    func(b *Box) { b.Check() }(nil)
    {
        b := new(Box)
        b.Check()
    }
    b.Check()
    holder.b.Check()
    b.Child().Check()
    transform(b).Check()
}''')
        self.assertEqual(evidence.menu(self.root, t, list(range(7))), [1, 2, 4, 5, 6])
        self.assertEqual(evidence.context(self.root, t, 2), 'b := new(Box)')
        self.assertEqual(evidence.context(self.root, t, 3), '')

    def test_type_assertions_constructors_and_parentheses(self):
        t = self.task('''func Run(a any, b *Other) {
    object().Check()
    r := newClient()
    r.Check()
    a.(*Other).Check()
    a.(client).Check()
    (b).Check()
    get(b).Check()
}''', receiver='client')
        ids = list(range(6))
        self.assertEqual(evidence.menu(self.root, t, ids), [0, 1, 3, 5])
        self.assertEqual(evidence.menu(self.root, t, ids, 1), [3])
        self.assertEqual(evidence.menu(self.root, t, ids, 2), [1, 3])

    def test_dont_prune_on_expired_binding_or_container_type(self):
        t = self.task('''func Run(b *Box, xs Boxes) {
    if b := new(Other); b != nil {
        b.Check()
    }
    b.Check()
    xs[0].Check()
}''')
        self.assertEqual(evidence.menu(self.root, t, [0, 1, 2]), [1, 2])
        self.assertEqual(evidence.context(self.root, t, 1), '')

    def test_context_bound_and_same_line(self):
        t = self.task('''func Run() {
    x := new(Box); x.Check()
    y := Box{} // ''' + 'λ'*150 + '''
    y.Check()
}''')
        self.assertEqual(evidence.context(self.root, t, 0), '')
        self.assertEqual(evidence.context(self.root, t, 1), ('y := Box{} // ' + 'λ'*150)[:120])


if __name__ == '__main__':
    unittest.main()
