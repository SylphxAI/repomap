"""Frozen passage cross encoder (CPU, explicit architecture and verified weights)."""
from hashlib import sha256
from pathlib import Path
import re


HASHES = {
    'model.safetensors':'821d1aa69520101d6e0737f78a042ae25b19e5cb9160701909d10434f4aeb0ae',
    'tokenizer.json':'d241a60d5e8f04cc1b2b3e9ef7a4921b27bf526d9f6050ab90f9267a1f9e5c66',
    'config.json':'380e02c93f431831be65d99a4e7e5f67c133985bf2e77d9d4eba46847190bacc',
}


def words(text):
    text = re.sub(r'([A-Z]+)([A-Z][a-z])',r'\1 \2',text)
    text = re.sub(r'([a-z0-9])([A-Z])',r'\1 \2',text)
    return ' '.join(re.findall(r'[^\W_]+',text))


class Cross:
    def __init__(self,path):
        import torch
        from safetensors.torch import load_file
        from tokenizers import Tokenizer
        from transformers import BertConfig, BertForSequenceClassification
        root = Path(path)
        for f,h in HASHES.items():
            if sha256((root/f).read_bytes()).hexdigest()!=h:
                raise ValueError(f)
        self.tok = Tokenizer.from_file(str(root/'tokenizer.json'))
        self.tok.enable_truncation(max_length=192)
        self.tok.enable_padding(pad_id=0,pad_token='[PAD]')
        config = BertConfig.from_json_file(root/'config.json')
        self.model = BertForSequenceClassification(config)
        state = load_file(root/'model.safetensors', device='cpu')
        if not torch.equal(state.pop('bert.embeddings.position_ids'),torch.arange(512).reshape(1,-1)):
            raise ValueError('position ids')
        self.model.load_state_dict(state,strict=True)
        self.model.eval()
        self.score = torch.inference_mode()(self.score)
        self.tokens = 0

    def score(self,texts):
        import torch
        if len(texts)<2:
            return []
        q = words(texts[0]) or '?'
        seq = self.tok.encode_batch([(q,words(t) or '?') for t in texts[1:]])
        self.tokens += sum(sum(t.attention_mask) for t in seq)
        scores = self.model(input_ids=torch.tensor([t.ids for t in seq]),
                            token_type_ids=torch.tensor([t.type_ids for t in seq]),
                            attention_mask=torch.tensor([t.attention_mask for t in seq])).logits
        if not torch.isfinite(scores).all() or scores.shape!=(len(seq),1):
            raise ValueError('scores')
        return scores[:,0].tolist()
