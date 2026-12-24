"""Open short-subject development data. Never print or execute external content."""

import ast
import hashlib
import json
from pathlib import Path
import re
import tempfile

import training
from python_dev.panel import SENSITIVE


# Public GitHub repository, peeled tag commit, source extensions (see SUBJECT_DEV.md).
PINS = (
    ('libuv/libuv', 'e1095c7a4373ce00cd8874d8e820de5afb25776e', 'c,h'),
    ('ccache/ccache', 'cc653c59b715833f452cb9d696b35975fbc5952d', 'c,h,cc,cpp,cxx,hpp,hh,hxx,ipp,inl'),
    ('go-task/task', 'd8e176311d323f79fbf4de1557614c9d70f5b5f0', 'go'),
    ('quartznet/quartznet', 'f3ec5fa7476070c1aa20add02ced82499c9e8d4b', 'cs'),
    ('sqldelight/sqldelight', 'a82c18430fd2cdb7543a0740f1a833f58858adb7', 'kt,kts,java'),
    ('josdejong/mathjs', 'aca6fd17352aa5cb9782a127e5415d4e88a9623f', 'js,mjs,cjs,jsx,ts,mts,cts,tsx'),
    ('fullcalendar/fullcalendar', '4bc50ac7e907a4ba4737e8d5dc13f6144152466d', 'js,mjs,cjs,jsx,ts,mts,cts,tsx'),
    ('PHP-CS-Fixer/PHP-CS-Fixer', '58dd9c931c785a79739310aef5178928305ffa67', 'php'),
    ('jeremyevans/sequel', '865d985d3096c4b39340099139d39e6760c0e5a1', 'rb,rake'),
    ('selenide/selenide', '80864a598ae32db3928e0ae423efea39b3ac0cd9', 'java'),
    ('JSQLParser/JSqlParser', '4b246f1ca18b88d5f2da686da13eda8c89db5e65', 'java'),
    ('coil-kt/coil', 'dc39584d82bce1888ef48b8e32a72cf00feaad7f', 'kt,kts,java'),
    ('videojs/video.js', 'c4007dbea3e632fedc8b227815861248cc8bbd40', 'js,mjs,cjs,jsx,ts,mts,cts,tsx'),
)

EXPECTED_SHA256 = '6fab281cb39fa403444dc114e55a6995fb6f3c11f31c8f2c98f3fbb3f5e3cc6d'

GENERIC = set('''the and for when with from this that which into does not only all some new more
    are have has its now can use using used make makes change changes fix fixes fixed bug bugs add
    adds added update updates updated remove removes removed improve improved support implementation
    implement issue issues pull request test tests testing code file files misc minor small other
    single also should will was out without after before what than but how while about they their'''.split())
SKIP = re.compile(
    r'@|://|www\.|\b[0-9a-f]{12,}\b|\b(?:merge|revert|fixup|squash|wip|release|bump|'
    r'changelog|dependabot|renovate|dependencies|deps|typos?|whitespace|backport|security|'
    r'holdout|swe[-_ ]?bench)\b|\bpull request\b|^(?:chore|ci|build|docs)(?:\(|:)|'
    r'\.(?:c|h|cc|cpp|cxx|hpp|hh|hxx|ipp|inl|go|cs|java|kt|kts|js|mjs|cjs|jsx|ts|mts|cts|'
    r'tsx|php|rb|rake|rs)\b', re.I)


def check_pins():
    """Check only public owner names, without loading any DEV tasks."""
    here = Path(__file__).resolve().parent
    script = here.parents[1] / 'scripts/dev_localization.py'
    scopes, = (ast.literal_eval(node.value) for node in ast.parse(script.read_text()).body
               if isinstance(node, ast.Assign) and isinstance(node.targets[0], ast.Name)
               and node.targets[0].id == 'SCOPES')
    excluded = set(scopes) | {repo for repo, *_ in training.PINS}
    for folder in ('issue', 'python_dev'):
        with (here / folder / 'manifest.jsonl').open() as manifest:
            excluded.update(json.loads(row)['repo'] for row in manifest)
    owners = {repo.split('/')[0].casefold() for repo in excluded}
    for repo, pin, _ in PINS:
        owner = repo.split('/')[0].casefold()
        if (owner in owners or not re.fullmatch(r'[\w-]+/[\w.-]+', repo, re.ASCII)
                or not re.fullmatch('[a-f0-9]{40}', pin)):
            raise ValueError('invalid or overlapping subject development pin')
        owners.add(owner)


def meaningful(subject):
    if (not 20 <= len(subject) <= 100 or not subject.isprintable()
            or subject.lstrip().startswith('-') or training.EXCLUDED.search(subject)
            or SENSITIVE.search(subject) or SKIP.search(subject)):
        return False
    words = re.findall('[a-z]{2,}', subject.lower())
    return len(words) >= 4 and len({w for w in words if len(w) >= 3} - GENERIC) >= 2


def groups(directory, pin, suffixes):
    seen = set()
    for base, files, cases in training.groups(directory, pin, suffixes):
        if len(files) < 80:
            continue
        for path in files:
            if '\\' in path or any(p in ('', '.', '..', '.git') for p in path.lower().split('/')):
                raise ValueError('unsafe path')
        selected = []
        for subject, gold in cases:
            if not meaningful(subject):
                continue
            key = ' '.join(re.sub(r'\(?#\d+\)?', '', subject.casefold()).split())
            if key not in seen:
                seen.add(key)
                selected.append((subject, gold))
                if len(seen) == 40:
                    break
        if selected:
            yield base, files, selected
        if len(seen) == 40:
            return


def samples(scratch: Path):
    """Stream the same (repo, base, files, cases) as training.samples."""
    check_pins()
    scratch.mkdir(parents=True, exist_ok=True)
    for repo, pin, extensions in PINS:
        with tempfile.TemporaryDirectory(dir=scratch) as directory:
            training.git(directory, 'init', '-q', '--bare', '--template=')
            training.git(directory, 'fetch', '-q', '--depth=800', '--no-tags',
                         '--no-recurse-submodules', '--no-auto-maintenance',
                         f'https://github.com/{repo}.git', pin)
            suffixes = tuple('.' + ext for ext in extensions.split(','))
            for base, files, cases in groups(directory, pin, suffixes):
                yield repo, base, files, cases


def verify(scratch):
    """Check collection only; return aggregate statistics, never raw samples."""
    digest = hashlib.sha256()
    snapshots = count = multi = max_files = max_bytes = 0
    for repo, base, files, cases in samples(scratch):
        snapshots += 1
        max_files = max(max_files, len(files))
        max_bytes = max(max_bytes, sum(map(len, files.values())))
        if not 1 <= len(cases) <= 16:
            raise ValueError('bad window size')
        for subject, gold in cases:
            if not meaningful(subject) or not gold or not gold.keys() <= files.keys():
                raise ValueError('invalid case')
            count += 1
            multi += len(gold) > 1
        digest.update(json.dumps([repo, base, cases], sort_keys=True).encode())
    if digest.hexdigest() != EXPECTED_SHA256:
        raise ValueError('subject development digest mismatch')
    return snapshots, count, multi, max_files, max_bytes, digest.hexdigest()


if __name__ == '__main__':
    try:
        with tempfile.TemporaryDirectory() as tmp:
            result = verify(Path(tmp))
    except Exception:
        raise SystemExit('subject development replay failed; discard partial outputs') from None
    print(*result)
