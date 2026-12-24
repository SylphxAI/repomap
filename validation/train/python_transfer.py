"""One fixed pair of models; aggregate outputs only, including per-project summaries."""
import hashlib
import json
from pathlib import Path
import sys
from tempfile import TemporaryDirectory
import traceback

from python_dev import panel
import run


def main():
    binary = Path(sys.argv[1]).resolve(strict=True)
    raw = Path('results/51542324247/model.json').read_bytes()
    panel.require(hashlib.sha256(raw).hexdigest() == '37507901928a5d9dada8261595951afbf81be6eb26259ca5adc23836757ee647')
    model = json.loads(raw)
    total = run.totals()
    groups = {}
    with TemporaryDirectory() as tmp:
        for repo, base, files, cases, _ in panel.samples(Path(tmp)):
            rows = run.capture(binary, files, cases)
            run.score(rows, model, total)
            run.score(rows, model, groups.setdefault(repo, run.totals()))
    panel.require(total['paths']['queries'] == 182 and total['paths']['multi'] == 40)
    summary = dict(total=run.summary(total), groups={k:run.summary(v) for k,v in groups.items()})
    (Path(sys.argv[2]) / 'summary.json').write_text(json.dumps(summary, indent=2, allow_nan=False)+'\n')


if __name__ == '__main__':
    try:
        main()
    except Exception as e:
        frame = traceback.extract_tb(e.__traceback__)[-1]
        raise SystemExit(f'{type(e).__name__} at {Path(frame.filename).name}:{frame.lineno}') from None
