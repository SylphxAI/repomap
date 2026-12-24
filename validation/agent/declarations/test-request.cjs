const assert = require('node:assert/strict');
const {spawnSync} = require('node:child_process');

function sample(example, needle, text) {
    const prefix = example.slice(0, example.indexOf(needle)).split('\n');
    const pos = {line:prefix.length - 1, character:prefix.at(-1).length};
    const file = '/src/synthetic.ts';
    return {example, errors:[
        {file, code:2339, text, pos},
        {file, code:9999, text:'ignored', pos:{line:0, character:0}},
    ]};
}
const cases = [
    sample([
        'throw Error("never run");',
        '/** hidden */ const url = "https://example.test"; // hidden',
        'url./* hidden */missing(); // hidden',
        'const re = /[//]/;',
        'outside();',
    ].join('\r\n'), 'missing', "Property 'missing' does not exist on type 'string'.\nMore details"),
    sample('/* start\nhidden\nhidden */ const x = `// text ${1 /* hidden */}`;\nx.bad();', 'bad',
        `Type 'import("/src/hidden dir/item").A' differs from 'C:\\hidden\\item.ts' at /src/hidden.ts.`),
    sample('x'.repeat(650) + '.problem(' + 'y'.repeat(800) + ');', 'problem', 'a'.repeat(500)),
    sample('const a = 1; /*' + 'hidden'.repeat(100) + '*/ a.fail();', 'fail', 'No such method.'),
];
const run = spawnSync(process.execPath, [require.resolve('./request.cjs')], {
    input:cases.map(c => JSON.stringify(c)).join('\n'), encoding:'utf8',
});
assert.equal(run.status, 0, run.stderr);
assert.equal(run.stderr, '');
const rows = run.stdout.trimEnd().split('\n').map(line => JSON.parse(line));
assert.equal(rows.length, cases.length);
assert.deepEqual(rows[0], {
    code:'const url = "https://example.test";\nurl. missing();\nconst re = /[//]/;',
    diagnostic:"Property 'missing' does not exist on type 'string'.",
});
assert.equal(rows[1].code, 'const x = `// text ${1 }`;\nx.bad();');
assert.match(rows[1].diagnostic, /differs from/);
assert.doesNotMatch(rows[1].diagnostic, /hidden|[\\/]/);
assert.equal(rows[2].code.length, 400);
assert.equal(rows[2].code.indexOf('problem'), 200);
assert.equal(rows[2].diagnostic, 'a'.repeat(300));
assert.equal(rows[3].code, 'a.fail();');
