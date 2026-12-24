# Whole-file query views (validation only)

Call `views.augment(query, files, hits)` once on the distinct-file candidate list,
before constructing a feature matrix. It returns `None`, preserves order and
all unrelated fields, and writes the 22 floats listed in `views.KEYS` into each
`hit['x']`. Every value is in `[0, 1]`; an absent view is zero. No ranks,
pre-existing features, labels, learned vocabulary or external state are read.
Only `files.get(hit['path'], b'')` supplies source bytes. Missing files still
have path evidence; invalid UTF-8 is decoded with replacement.

## What distinguishes a file?

A file can contain all the query terms without ever using them together. For
example, `renderColourMap` and three far-apart mentions of `render`, `colour`
and `map` cover the same short subject. The former supplies two ordered edges
and a joint passage. Neither edge helps distinguish candidates if every file
that has the rarer endpoint also has that edge. This is measured *within the
current candidate list*, not against a background repository.

Tokens include whole identifiers and underscore/camel/acronym components,
with lowercasing, light plural normalization and stop-word filtering. For each
term occurring in at least one candidate body or path, weight is
`(.35 + ln((N+1)/(df+1))) * (1 + .3 ln(min(5, query frequency)))`.
Here `df` counts distinct candidates, not snippets. Ignoring terms absent from
all candidates prevents a long unrelated log from suppressing every view.

Feature names below omit `v_`:

* `title`, `marked`, `code`, `trace`, `prose`, `repeat`: fraction of each
  query group's weight found in source. The first 240 characters of the first
  nonblank line supply the title. Quoted and repeated terms can overlap other
  groups. Stack-frame lines take precedence over fenced/indented code and
  technical identifiers; remaining tokens supply prose. A one-line subject
  uses the same logic without needing a separate report.
* `whole`, `density`: weighted body coverage and saturated frequency, the
  latter replacing each presence bit with `tf/(tf+.4+1.2*length/mean_length)`.
* `declared`, `owner`: coverage of keyword-introduced names and strongest
  declaration asymmetry `1 - declaring_files/(df+1)` among them. This separates
  a provider from callers. It is lexical, not a parser: comments can match and
  declarations without a recognized keyword can be missed.
* `named`, `path`, `frames`: path token coverage, literal path substring in
  the query, and path substring in stack lines (half credit for leaf only).
* `ordered`, `phrase`: per-line query pairs, including split identifiers,
  matched against consecutive query-bearing source components. Keep the best
  proximity per pair within a 96-character gap; score 1 through gap 3, then
  decay reciprocally. Report weighted coverage and the best individual score.
  The denominator uses only observed query pairs, weighted by the geometric
  mean of endpoint weights.
* `pair_lift`, `pair_cover`: peak and weighted coverage of pair specificity
  `1 - df(ordered pair)/min(df(left), df(right))`. Thus a ubiquitous endpoint
  alone cannot make an edge distinctive. Multiple occurrences in one source
  never increase document frequency.
* `passage`, `focus`, `echo`: best unique-term mass in two adjacent 384-character
  blocks divided by total query mass, that same mass divided by file-covered
  mass, and best disjoint window's fraction of total query mass. The stride
  of one block softens boundary effects. `joint` removes each window's largest
  term before maximizing, discounting single-term explanations. `bridge` is
  the maximum geometric mean of title and non-title coverage **in the same
  window**; a term repeated from the title cannot satisfy both sides.

The scanner caches up to 32,768 word lookups per call and retains sparse
query matches, not a whole-source index. The test command from this directory
is `python3.11 -B -m unittest -v test_views`. To reproduce a synthetic timing
check (no corpus or model required):

```python
import timeit, views
files = {f'lib/{i}.py': ((f'def parseHeader{i}(source, cache):\n'
                          '    return read_cache(source, cache) # missing headers\n')
                         * 200).encode()[:15000] for i in range(100)}
hits = [{'path': p, 'x': {}} for p in files]
for q in ['Invalidate missing headers',
          'Fault in parseHeader\n`read_cache` missing headers in source cache\n'
          + '    parseHeader(source, cache)\n' * 200]:
    print(timeit.repeat(lambda: views.augment(q, files, hits), number=1, repeat=3))
```
