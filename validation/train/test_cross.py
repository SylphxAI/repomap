import os
import unittest
import cross


class Cross(unittest.TestCase):
    def test_words(self):
        self.assertEqual(cross.words('TraceHTTPError_code => foo.bar'), 'Trace HTTP Error code foo bar')

    @unittest.skipUnless('CROSS_PATH' in os.environ,'needs pinned model data')
    def test_scores(self):
        model=cross.Cross(os.environ['CROSS_PATH'])
        texts=['sort names in alphabetical order', 'def sort_names(names):\n    return sorted(names)',
               'def decode_data(data):\n    return base64.b64decode(data)']
        self.assertEqual(model.score(texts[:1]),[])
        scores=model.score(texts)
        self.assertEqual(len(scores),2)
        for i,v in enumerate([-1.17155,-11.44508]):
            self.assertAlmostEqual(scores[i],v,places=3)
            self.assertAlmostEqual(model.score([texts[0],texts[i+1]])[0],v,places=3)
        before=model.tokens
        model.score(['query '*300,'passage '*300])
        self.assertEqual(model.tokens-before,192)
