"""Fixed context study. One new engine per task; no intermediate scores."""
import concurrent.futures as cf
import os
from pathlib import Path
import signal
import sys
import tempfile

from custody import c, N, HERE, TRAIN, checked, require, digest, encode
from analyze import score
import compare
import mosaic
import torch
from safetensors.torch import load_file

ENGINE = '0c5ff85c202907942f0dd957c8b1ba7af90c79ee0d676ed1d5a0c4b55fc5776c'
WEIGHTS = '42b64cb3533922875963347e21fe5920e35d2c9d1dccad0034da72b85dc4f44c'


def revise(root, ids, query, hits, model):
    raw = [dict(path=h['file'], start=h['start'], end=h['end']) for h in hits[:10]]
    files = {path:(root/path).read_bytes() for path in dict.fromkeys(h['path'] for h in raw)}
    learned, lexical = mosaic.predict(model, query, files, raw)
    return {k:[[ids[h['path']],h['start'],h['end']] for h in marks]
            for k,marks in [('mosaic',learned), ('lexical',lexical)]}


def load():
    torch.set_num_threads(1)
    net = mosaic.ribbons.Ribbon()
    net.input = torch.nn.Linear(mosaic.F,32)
    weights = TRAIN / 'results/51621540196/model.safetensors'
    require(digest(weights.read_bytes()) == WEIGHTS)
    net.load_state_dict(load_file(weights))
    return net.eval()


def init():
    global net
    net = load()
    compare.revise = revise
    signal.signal(signal.SIGALRM, compare.interrupt)


def measure(job):
    i, repo, task, binary, cache = job
    parent, sha = task['parent'], task['commit']
    require(c.git(repo,'rev-parse',sha+'^').decode().strip() == parent)
    query = c.subject(repo,sha)
    gold = c.gold(repo,parent,sha)
    require(digest(query.encode()) == task['query'] and digest(encode(gold)) == task['targets'])
    with tempfile.TemporaryDirectory(dir=repo.parent, prefix='.mcp-') as tmp:
        root = Path(tmp)/'src'
        ids = compare.snapshot(repo,parent,root,task['snapshot'])
        row = dict(id=f'm{i+1:03}',repo=f'r{i//5+1:02}',cohort='ABCDEF'[i//80],gold={ids[k]:v for k,v in gold.items()})
        env = dict(c.SAFE, GIT_CEILING_DIRECTORIES=tmp, TMPDIR=tmp, XDG_CACHE_HOME=str(cache),
                   REPOMAP_EMBED='1',REPOMAP_CACHE_DIR=str(Path(tmp)/'shared'),RAYON_NUM_THREADS='3')
        try:
            search, plans = compare.session(binary,root,env,query,ids,net)
        except Exception as exc:
            search = plans = dict(error=type(exc).__name__)
        row['search'] = search
        row['plans'] = plans if 'error' in plans else {k:plans[k] for k in ('trials','client_ms')}
    return row


def run(root, binary, cache, rebuilt=None):
    seal, panel = checked(root)
    modeldir = cache / 'sylphx/models/potion-code-16M-v2'
    for f,k in [('model.q8','model_q8_sha256'), ('vocab.txt','vocab_sha256')]:
        require(digest((modeldir/f).read_bytes())==seal[k])
    expected = ENGINE
    if rebuilt is not None:
        require((HERE/'RETIRED.md').is_file())
        expected = rebuilt.read_text().strip()
    require(expected == digest(binary.read_bytes()))
    with (root/'executable.sha256').open('x') as stamp:
        stamp.write(expected+'\n')
    jobs = []
    for i, item in enumerate(panel):
        for task in item['pin']['tasks']:
            jobs.append((len(jobs),root/f'r{i+1:02}',task,binary,cache))
    require(len(jobs)==5*N)
    rows = []
    with (root/'results.jsonl').open('xb') as f, cf.ProcessPoolExecutor(4, initializer=init) as pool:
        for row in pool.map(measure,jobs):
            f.write(encode(row))
            f.flush()
            rows.append(row)
            if len(rows)%40==0:
                print('triplets recorded',len(rows),flush=True)
    with (root/'aggregate.json').open('xb') as f:
        f.write(encode(score(rows)))
    print('complete',digest((root/'results.jsonl').read_bytes()),flush=True)


if __name__ == '__main__':
    os.umask(0o077)
    try:
        require(len(sys.argv) in (4,5))
        run(*(Path(x).resolve() for x in sys.argv[1:]))
    except Exception as exc:
        print('stopped:',type(exc).__name__)
        sys.exit(1)
