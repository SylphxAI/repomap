const ts = require('typescript');
const readline = require('node:readline');

function request({example, errors}) {
    const {file, pos, text} = errors[0];
    const kind = file?.endsWith('.tsx') ? ts.ScriptKind.TSX : ts.ScriptKind.TS;
    const source = ts.createSourceFile('example.ts', example, ts.ScriptTarget.Latest, false, kind);
    const lines = source.getLineStarts();
    const point = lines[pos.line] + pos.character;
    const end = lines[pos.line + 2] ?? example.length;
    const start = Math.max(lines[Math.max(0, pos.line - 1)], Math.min(point - 200, end - 400));
    const stop = Math.min(end, start + 400);

    // Slice in original UTF-16 coordinates. Keep parsed tokens (including strings,
    // regexes and template text), replacing comment-bearing gaps with a separator.
    let code = '', last = start;
    function visit(node) {
        if (node.end <= start || node.pos >= stop || ts.isJSDoc(node)) return;
        if (!ts.isToken(node)) return node.getChildren(source).forEach(visit);
        const from = Math.max(start, node.getStart(source));
        const to = Math.min(stop, node.end);
        if (from >= to) return;
        const gap = example.slice(last, from);
        code += (/\S/.test(gap) ? (/[\r\n\u2028\u2029]/.test(gap) ? '\n' : ' ') : gap)
            + example.slice(from, to);
        last = to;
    }
    visit(source);
    const diagnostic = text.split(/[\r\n]/, 1)[0]
        .replace(/(['"`])[^'"`]*\1|[^\s'"`()<>,;]+/g, part => /[\\/]/.test(part) ? '…' : part)
        .trim().slice(0, 300);
    return {code:code.trim(), diagnostic};
}

readline.createInterface({input:process.stdin, crlfDelay:Infinity}).on('line', line => {
    console.log(JSON.stringify(request(JSON.parse(line))));
});
