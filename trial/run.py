"""Hosted coordinator. Private inputs never passed via command line/env; no Docker socket in workers."""
import argparse
import datetime as dt
import itertools
import json
import os
import select
import subprocess as sp
import sys
import tempfile
import threading
import uuid
from pathlib import Path

import tiktoken
from panel import encoded, sha, reconstruct, digest
from workload import WARM, cases, scale, schedule
from score import ENGINES


def utc():
    return dt.datetime.now(dt.timezone.utc).isoformat()


def read(proc,timeout):
    if not select.select([proc.stdout],[],[],timeout)[0]:
        raise TimeoutError
    raw = proc.stdout.readline()
    if not raw:
        raise EOFError
    return json.loads(raw)


class RSS:
    """Observe every PID in this Docker cgroup from outside, not in the GIL of the subject."""
    def __init__(self):
        self.stop = threading.Event()
        self.peak = self.samples = 0
        self.thread = threading.Thread(target=self.sample,daemon=True)

    def sample(self):
        while not self.stop.is_set():
            try:
                resident = 0
                for pid in self.group.read_text().split():
                    try:
                        resident += int(Path(f'/proc/{pid}/statm').read_text().split()[1])
                    except (FileNotFoundError,ProcessLookupError,IndexError):
                        pass
                self.peak = max(self.peak,resident*os.sysconf('SC_PAGE_SIZE'))
                self.samples += 1
            except FileNotFoundError:
                return
            self.stop.wait(.01)

    def start(self,name):
        data = json.loads(sp.check_output(['docker','inspect',name]))[0]
        if data['State']['Running']:
            entry = Path(f"/proc/{data['State']['Pid']}/cgroup").read_text().strip()
            assert entry.startswith('0::/')
            self.group = Path('/sys/fs/cgroup')/entry[4:]/'cgroup.procs'
            assert data['Id'] in str(self.group)
            self.thread.start()


def observe(engine,files,requests,mode,enc):
    ident = 'trial-'+uuid.uuid4().hex
    rss = RSS()
    row = dict(engine=engine,start=utc(),rows=[])
    with tempfile.TemporaryDirectory() as work:
        root = Path(work)
        for path,blob in files.items():
            dst = root/path
            assert dst.is_relative_to(root) and '..' not in dst.parts
            dst.parent.mkdir(exist_ok=True,parents=True)
            dst.write_bytes(blob)
        mount = ['-v',f'{root}:/{mode}'+(':ro' if engine=='candidate' else '')]
        if engine in ('v2','candidate'):
            mount += ['-v',f'{Path(engine).resolve()}:/engine:ro',
                      '-v',f'{Path("models").resolve()}:/tmp/user/.cache/sylphx/models:ro']
        cmd = ['docker','create','--name',ident,'--network=none','--cap-drop=ALL','--security-opt=no-new-privileges',
               '--memory=11g','--pids-limit=512','--user',str(os.getuid()),*mount,'--entrypoint','tail','trial','-f','/dev/null']
        sp.run(cmd,check=True,stdout=sp.DEVNULL)
        try:
            # Start detached then attach via a fresh interactive exec. Init in the
            # container is a tiny waiter so early init bytes cannot be dropped.
            sp.run(['docker','start',ident],stdout=sp.DEVNULL,check=True)
            rss.start(ident)
            proc = sp.Popen(['docker','exec','-i',ident,'python','-u','/opt/trial/session.py',engine,'/'+mode],
                            stdin=sp.PIPE,stdout=sp.PIPE,stderr=sp.DEVNULL)
            try:
                row.update(read(proc,120))
                for req in itertools.chain([dict(id='warm',query=WARM)],requests):
                    proc.stdin.write(encoded(req))
                    proc.stdin.flush()
                    answer = read(proc,600 if req['id']=='warm' else 120)
                    if 'error' not in answer:
                        body = answer.pop('body')
                        answer.update(bytes=len(body.encode()),tokens=len(enc.encode_ordinary(body)),sha=sha(body.encode()),
                                      contains=req['query'] in body)
                    if req['id']=='warm':
                        row['warm'] = answer
                    else:
                        row['rows'].append(dict(id=req['id'],**answer))
            except (TimeoutError,EOFError,BrokenPipeError) as e:
                row['failure'] = type(e).__name__
            finally:
                try:
                    proc.stdin.close()
                    if 'failure' not in row:
                        proc.wait(timeout=45)
                except (BrokenPipeError,sp.TimeoutExpired):
                    row['cleanup'] = 'forced'
        finally:
            rss.stop.set()
            sp.run(['docker','rm','-f',ident],stdout=sp.DEVNULL,check=True)
        assert rss.samples and rss.peak
        row.update(peak=rss.peak,samples=rss.samples,end=utc())
    return row


def run(data,sources,out,smoke=False):
    enc = tiktoken.get_encoding('cl100k_base')
    out.mkdir()
    def inputs():
        if smoke:
            yield 'dev','scale',{'a/service.ts':b'export function readMessage(id:string):string {return "msg:" + id;}\n'},[
                dict(id='sample',query='otherMessage',buffer=dict(path='a/service.ts',source='export function otherMessage(x:string) {return x;}\n'))]
            return
        for row,fs in cases(data,sources):
            yield row['id'],'input',fs,[dict(id=row['id'],query=row['query'])]
        yield 'scale','scale',*scale(data['seed'])
    with (out/'results.jsonl').open('xb') as f:
        for i,(ident,mode,fs,requests) in enumerate(inputs()):
            projection = digest(fs)
            for n in range(len(ENGINES)):
                engine = ENGINES[(i+n)%len(ENGINES)]
                if smoke and engine=='candidate' and not Path('candidate').is_file():
                    continue
                obs = observe(engine,fs,requests,mode,enc)
                f.write(encoded(dict(session=ident,projection=projection,**obs)))
                f.flush()
                if smoke:
                    print(obs,flush=True)
                    assert 'error' not in obs['warm'] and len(obs['rows'])==1 and 'ns' in obs['rows'][0]
            print('session group completed',i+1,flush=True)
    if smoke:
        return
    locked = dict(sha256=sha((out/'results.jsonl').read_bytes()),locked=utc())
    (out/'lock.json').write_bytes(encoded(locked))
    print('LOCK',locked,flush=True)
    (out/'manifest.json').write_bytes(encoded(data))
    costs = {}
    for row in [*data['localization'],*scale(data['seed'])[1]]:
        costs[row['id']] = [len(enc.encode_ordinary(row['query'])),len(enc.encode_ordinary(row.get('buffer',{}).get('source','')))]
    (out/'inputs.json').write_bytes(encoded(costs))


if __name__=='__main__':
    ap = argparse.ArgumentParser()
    ap.add_argument('--smoke',action='store_true')
    ap.add_argument('--replay',type=Path)
    ap.add_argument('out',type=Path)
    opts = ap.parse_args()
    if opts.smoke:
        run(None,None,opts.out,True)
    elif opts.replay:
        data = json.loads(opts.replay.read_bytes())
        with tempfile.TemporaryDirectory() as tmp:
            sources = reconstruct(data,Path(tmp))
        assert all(data[k]==v for k,v in schedule(data,sources).items())
        run(data,sources,opts.out)
    else:
        # Nothing but group numbers on stdout until lock. On harness failure
        # quarantine partial observations; never upload raw partials.
        from cryptography.fernet import Fernet
        from seal import unseal
        key = Fernet(os.environ.pop('T4107_PANEL'))
        try:
            data, sources = unseal(key)
            # Include the exact owner tree in the prior-material overlap veto.
            from panel import git
            tree = git('frozen','ls-tree','-r',os.environ['CANDIDATE'])
            oids = sorted({line.split()[2] for line in tree.splitlines() if b' blob ' in line})
            text = git('frozen','cat-file','--batch',data=b'\n'.join(oids)+b'\n').lower()
            assert all(p['repo'].lower().encode() not in text for p in data['projects'])
            assert all(t['query'].lower().encode() not in text for t in data['localization'])
            del text
            print('Seal, reconstruction and candidate tree overlap checks passed.',flush=True)
            run(data,sources,opts.out)
        except BaseException:
            partial = opts.out/'results.jsonl'
            if partial.exists():
                Path('partial.enc').write_bytes(key.encrypt(partial.read_bytes()))
            sys.exit('Coordinator failure; no unlocked records published')
