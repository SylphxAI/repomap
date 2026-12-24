import json
import unittest
import native

class TestNative(unittest.TestCase):
    def test_learn_and_replay(self):
        rows=[]
        for i in range(80):
            files=[dict(path=str(k),x=[float(i%3==k)]+[0]*52) for k in range(4)]
            rows.append(dict(files=files,core=files,gold={str(i%3)},tests=[]))
        model=json.loads(json.dumps(native.fit(rows,4)))
        for r in rows:
            self.assertIn(native.rank(model,r['files'])[0],r['gold'])
        self.assertEqual(native.rank(model,[]),[])
