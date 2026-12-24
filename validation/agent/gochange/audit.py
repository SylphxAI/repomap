"""Reconstruct all type checks and prompt hashes from the redacted receipts."""
if not __debug__: raise RuntimeError("checks required")
import trial,json,tempfile,os,subprocess as sp
from pathlib import Path
D=Path('receipts')
meta=json.loads((D/'meta.json').read_bytes())
panel=json.loads((D/'panel.json').read_bytes())
events=json.loads((D/'events.json').read_bytes())
with tempfile.TemporaryDirectory() as work:
    judge = sp.Popen(['go','run','scope.go',work],stdin=sp.PIPE,stdout=sp.PIPE,env=dict(os.environ,CGO_ENABLED='0',GOPROXY='off',GOTOOLCHAIN='local'))
    frame=[]
    while True:
        t=json.loads(judge.stdout.readline())
        if t==None:break
        frame.append(t)
    files={str(f.relative_to(work)):trial.digest(f.read_bytes()) for f in sorted(Path(work).glob('*/*.go'))}
    assert trial.digest(trial.encode(files))==meta['files_sha']
    assert trial.choose(frame)==panel and trial.digest(trial.encode(frame))==meta['frame_sha']
    for r in events:
        t=panel[r['id']];fb=''
        for e in r['events']:
            prompt=trial.prompt(Path(work)/t['Package'].replace('/','_'),t,r['ids'],fb)
            assert trial.digest(prompt.encode())==e['prompt_sha']
            if e['edits'] is None:continue
            judge.stdin.write(trial.encode(dict(Package=t['Package'],Target=t['Target'],Edits=e['edits']))+b'\n');judge.stdin.flush()
            c=json.loads(judge.stdout.readline());assert c['Pass']==e['passed'] and trial.digest(trial.encode(c))==e['report_sha']
            fb=(f"Previous selection {e['action']} failed: "f"{c['File']}:{c['Line']}: {c['Msg'][:160]}\nTry a replacement selection. ")
    judge.stdin.close();assert judge.wait()==0
print('Verified',len(frame),len(events))
