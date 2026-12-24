"""Download only the pinned public module archives. No dependency resolution."""

import json
from pathlib import Path
import subprocess


HERE = Path(__file__).resolve().parent
HOME = HERE.parent / '.local' / 'extend-fetch'
ENV = dict(HOME=str(HOME), PATH='/usr/local/go/bin:/usr/bin:/bin',
           GOPATH=str(HOME / 'gopath'), GOTOOLCHAIN='local', GOENV='off',
           GOWORK='off', GOVCS='*:off', GOPROXY='https://proxy.golang.org',
           GOSUMDB='sum.golang.org', CGO_ENABLED='0')


def go(*args):
    return subprocess.check_output(['go', *args], cwd=HOME, env=ENV, timeout=120)


def main():
    HOME.mkdir(mode=0o700, parents=True, exist_ok=True)
    if go('version').strip() != b'go version go1.27.4 linux/amd64':
        raise SystemExit('expected Go 1.27.4 linux/amd64')
    pins = json.loads((HERE / 'pins.json').read_bytes())
    for pin in pins:
        spec = pin['Path'] + '@' + pin['Version']
        result = json.loads(go('mod', 'download', '-json', spec))
        for field in ('Path', 'Version', 'Sum', 'GoModSum'):
            if result.get(field) != pin[field]:
                raise SystemExit(f'{spec}: {field} mismatch')
    print(f'{len(pins)} module and go.mod sums matched; corpus.go verifies extracted trees')


if __name__ == '__main__':
    main()
