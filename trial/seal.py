"""Seal before inference; no source in the published manifest. Encrypted input escrow for CI only."""
from pathlib import Path
import base64
import json
import os
import sys
import zlib
from cryptography.fernet import Fernet
from panel import sha, encoded, reconstruct
from workload import schedule

HERE = Path(__file__).resolve().parent


def seal(cache):
    data = json.loads((cache/'draw.json').read_bytes())
    sources = reconstruct(data,cache)
    data.update(schedule(data,sources))
    data['pages'] = {k:[{key:x[key] for key in ('full_name','created_at','id','stargazers_count')} for x in page]
                     for k,page in data['pages'].items()}
    plain = encoded(data)
    escrow = [[{k:v.decode() for k,v in fs.items()} for fs in s] for s in sources]
    key = Fernet((cache/'key').read_bytes())
    cipher = base64.urlsafe_b64decode(key.encrypt(zlib.compress(encoded([data,escrow]),9)))
    (HERE/'panel.enc').write_bytes(cipher)
    (HERE/'seal.json').write_bytes(encoded(dict(manifest=sha(plain), escrow=sha(cipher),
                                               n=len(data['localization']),projects=len(data['projects']))))
    assert plain == encoded(unseal(key)[0])


def unseal(key=None):
    tag = json.loads((HERE/'seal.json').read_text())
    cipher = (HERE/'panel.enc').read_bytes()
    assert sha(cipher)==tag['escrow']
    key = key or Fernet(os.environ.pop('T4107_PANEL'))
    data, escrow = json.loads(zlib.decompress(key.decrypt(base64.urlsafe_b64encode(cipher))))
    assert sha(encoded(data))==tag['manifest']
    sources = [[{k:v.encode() for k,v in fs.items()} for fs in s] for s in escrow]
    for k,v in schedule(data,sources).items():
        assert data[k]==v
    return data,sources


if __name__=='__main__':
    seal(Path(sys.argv[1]))
