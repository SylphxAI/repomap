import os
import unittest
import cross


class EncoderTest(unittest.TestCase):
    def test_text(self):
        self.assertEqual(cross.prose('fn isValid_json(s: &str)'), 'fn is Valid json s str')

    @unittest.skipUnless('ENCODER_DIR' in os.environ, 'inputs absent')
    def test_forward(self):
        t, _ = cross.load()
        self.assertEqual([t.token_to_id(x) for x in ('[CLS]', '[SEP]', '[PAD]')], [101,102,0])
        hits = [dict(path='a.go', x={}, excerpt='find' * i + ' other stuff'*80) for i in range(10)]
        ids, types = cross.passage(t, [1]*64, hits[0])
        self.assertEqual(len(ids), 195)
        self.assertEqual(types, [0]*66+[1]*129)
        cross.augment('find word', hits)
        self.assertTrue(all(0 <= h['x'][k] <= 1 for h in hits for k in cross.KEYS))
        self.assertEqual(max(h['x']['margin'] for h in hits), 1)
