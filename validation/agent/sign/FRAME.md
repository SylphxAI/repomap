# Disjoint Go roots: eligibility probe only

This convenience sample is not blind or representative. All 35 pinned module paths are absent from `../extend/pins.json`. Enrollment used source constraints and the unchanged `extend` compiler controls, not retrieval or model outcomes. No arms were run. These are **rename-probe counts**, not eligibility or grades under a new signature action. Recompute the latter independently. Tasks within a root may share sites.

## Replay from `sign/`

`fetch.py` and the regenerated `probe.go` differ from `../extend/` only in the store name (`sign-fetch`). Use this working directory for both the pins and the relative cache path. Go 1.27.4 linux/amd64, Python 3; all downloaded contents are untrusted data. `fetch.py` uses a private HOME and GOPATH, explicit versions, proxy.golang.org only, sum.golang.org, no VCS, and verifies both h1 pins. The offline probe verifies extracted trees and imports only toolchain standard-library exports. No third-party builds, tests, generators or dependency traversal. See `../extend/FRAME.md` for source filters, controls and digest definitions.

```sh
python3 -B fetch.py
sed s/extend-fetch/sign-fetch/g ../extend/corpus.go > probe.go
python3 -B - <<'PY'
import json, subprocess, tempfile
from pathlib import Path
import fetch
out = Path(tempfile.mkdtemp(dir=fetch.HOME))
work = out / 'work'
work.mkdir(mode=0o700)
frame = out / 'frame.jsonl'
with frame.open('wb') as f:
    subprocess.run(['go', 'run', 'probe.go', str(work)], check=True,
                   env=dict(fetch.ENV, GOPROXY='off'), stdin=subprocess.DEVNULL, stdout=f)
rows = list(map(json.loads, frame.read_bytes().splitlines()))
assert rows.pop() is None
print(out)
for group in [rows, [t for t in rows if len(t['Sites']) > len(t['Hits'])]]:
    print(len(group), len({t['Package'] for t in group}))
PY
```

## Reference counts and SHA-256

- `pins.json`: `000845ec0ce5cde50c36353b2913468fff2875d43d882223987311a09acc0140`
- Raw JSONL through `null` and newline: `a4358161060b06cf69172184145e85f72d23650dc8fd7c5cee7cdf1569d8d77b`
- 765 eligible tasks, 35 roots: `eb34aaa7f67705ac6429229dfd355775c13ecee912dfd5d688d8468f8ce6b2d2`
- 221 ambiguous tasks (`len(Sites) > len(Hits)`), 24 roots: `fdd49dfa50351ab6b09f2d98a2b2c8e3d77f6a4e624309ea2fbc331913de0c99`
- 449 files (112 tests): `486e315a87b36179388811cdbd0a4e1e2221944a8344c6e5b0916372d2791504`

Of the ambiguous tasks, 79 are from `tidwall/btree`, 36 from `go.uber.org/atomic` and 24 from `govalues/decimal`. Report root-level counts as well as task totals.

## Enrollment

62 verified candidate snapshots; 27 not retained. Paths below omit `github.com/` except `go.uber.org`.

- Source filter (11): BurntSushi/toml@v1.4.0, allegro/bigcache/v3@v3.1.0, andybalholm/brotli@v1.1.0, benbjohnson/immutable@v0.4.0, emicklei/go-restful/v3@v3.12.1, golang-module/carbon/v2@v2.3.12, jarcoal/httpmock@v1.3.1, jmoiron/sqlx@v1.4.0, rs/cors@v1.11.0, urfave/cli@v1.22.15, valyala/fastjson@v1.6.4.
- Initial type check failed (3): go-ini/ini@v1.67.0, natefinch/lumberjack@v2.0.0+incompatible, go.uber.org/multierr@v1.11.0.
- No eligible tasks (12): NYTimes/gziphandler@v1.1.1, buger/jsonparser@v1.1.1, caarlos0/env/v11@v11.2.2, felixge/httpsnoop@v1.0.4, gorilla/context@v1.1.2, gorilla/securecookie@v1.1.2, imdario/mergo@v0.3.16, kelseyhightower/envconfig@v1.4.0, mattn/go-shellwords@v1.0.12, mitchellh/mapstructure@v1.5.0, oklog/ulid/v2@v2.1.0, sony/gobreaker@v1.0.0.
- Assembly in root (1): bits-and-blooms/bitset@v1.14.2.
