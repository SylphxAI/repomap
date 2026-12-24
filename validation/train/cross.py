"""Frozen passage cross-encoder evidence. Offline CPU, no external code."""

from functools import lru_cache
import hashlib
from pathlib import Path
import re
import os
import time

import numpy as np
import onnxruntime as rt
from tokenizers import Tokenizer

PINS = {
    'tokenizer.json': 'd241a60d5e8f04cc1b2b3e9ef7a4921b27bf526d9f6050ab90f9267a1f9e5c66',
    'model_quint8_avx2.onnx': 'c80a8b34256ea453093d612e3ac48d3d965a0c0a48c7906709af8b8e28461bf9',
}
KEYS = ('relevance', 'margin', 'percentile')
STATS = []


def check(root):
    for name, digest in PINS.items():
        if hashlib.sha256((root / name).read_bytes()).hexdigest() != digest:
            raise ValueError('bad cross-encoder input')


@lru_cache(maxsize=1)
def load():
    root = Path(os.environ['ENCODER_DIR'])
    check(root)
    t = Tokenizer.from_file(str(root / 'tokenizer.json'))
    t.no_padding()
    t.no_truncation()
    opt = rt.SessionOptions()
    opt.inter_op_num_threads = 1
    opt.intra_op_num_threads = 2
    opt.add_session_config_entry('session.intra_op.allow_spinning', '0')
    net = rt.InferenceSession(str(root / 'model_quint8_avx2.onnx'), opt,
                              providers=['CPUExecutionProvider'])
    return t, net


def prose(text):
    # Split compound identifiers and compress punctuation. Preserve order.
    text = re.sub(r'([a-z0-9])([A-Z])', r'\1 \2', text)
    return ' '.join(re.findall(r'[^\W_]+', text))


def encode(t, text, n):
    return t.encode(prose(text), add_special_tokens=False).ids[:n]


def passage(t, question, hit):
    path = encode(t, hit['path'], 20)
    doc = path + encode(t, hit['excerpt'], 128-len(path))
    a = [101, *question, 102]
    ids = a + doc + [102]
    return ids, [0]*len(a) + [1]*(len(doc)+1)


def predict(net, batch):
    n = max(len(ids) for ids, _ in batch)
    def padded(seq):
        return seq + [0]*(n-len(seq))
    inputs = {
        'input_ids': np.array([padded(ids) for ids, _ in batch], dtype=np.int64),
        'attention_mask': np.array([padded([1]*len(ids)) for ids, _ in batch], dtype=np.int64),
        'token_type_ids': np.array([padded(types) for _, types in batch], dtype=np.int64),
    }
    y = net.run(['logits'], inputs)[0]
    if y.shape != (len(batch), 1) or not np.isfinite(y).all():
        raise ValueError('invalid encoder output')
    return y[:, 0].tolist()


def augment(text, hits):
    if not hits:
        return
    t, net = load()
    start = time.monotonic_ns()
    q = encode(t, text[:2048], 64)
    inputs = [passage(t, q, hit) for hit in hits]
    values = []
    for i in range(0, len(inputs), 8):
        values.extend(predict(net, inputs[i:i+8]))
    elapsed = (time.monotonic_ns()-start)/1e6
    STATS.append((len(hits), elapsed))
    best = max(values)
    for h,v in zip(hits, values):
        h['x']['relevance'] = 1/(1+np.exp(-.4*v))
        h['x']['margin'] = np.exp(.5*(v-best))
        h['x']['percentile'] = sum(z <= v for z in values)/len(values)


def stats():
    a = np.array(STATS)
    return dict(pairs=int(a[:,0].sum()), calls=len(STATS),
                elapsed_ms=a[:,1].sum(), median_ms=np.median(a[:,1]),
                p95_ms=np.quantile(a[:,1], .95))
