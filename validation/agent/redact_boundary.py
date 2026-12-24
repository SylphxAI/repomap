"""Publish verdicts, numeric usage and commitments only. No raw text."""
import json
from pathlib import Path
from boundary import api, ARMS, ROOT, summarize


def main():
    summarize()
    events=[json.loads(s) for s in api.EVENTS.read_text().splitlines()]
    assert len(events)==270
    rows=[]
    for call,row in zip(events[::2],events[1::2]):
        assert call['response']['choices'][0]['finish_reason']=='stop'
        assert set(row)=={'id','arm','verdict','visible','tokens'}
        assert call['id']==row['id'] and call['arm']==row['arm'] in ARMS
        assert 0<=row['id']<45 and isinstance(row['visible'],bool)
        assert row['verdict'] in ('invalid','different','tests','pass')
        t=row['tokens']
        assert set(t)==set(api.FIELDS) and t==call['usage']
        assert all(isinstance(n,int) and 0<n<=4096 for n in t.values())
        assert t['prompt_tokens']+t['completion_tokens']==t['total_tokens']
        assert 'error' not in call and call['request']['max_tokens']==50
        rows.append(row)
    manifest=json.loads((ROOT/'manifest.json').read_text())
    manifest['raw_sha256']=api.digest(api.EVENTS)
    out=Path('boundary-receipts')
    out.mkdir()
    (out/'manifest.json').write_text(json.dumps(manifest,indent=2)+'\n')
    (out/'verdicts.jsonl').write_text(''.join(json.dumps(r)+'\n' for r in rows))


if __name__=='__main__':
    main()
