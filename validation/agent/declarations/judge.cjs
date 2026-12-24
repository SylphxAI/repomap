'use strict';

const readline = require('node:readline');
const ts = require('typescript');
const { compile } = require('./controls.cjs');

const invalid = { valid: false, exact: false, clean: false, solved: false };
const record = x => x !== null && typeof x === 'object' && !Array.isArray(x);
const relative = x => typeof x === 'string' && !/[\\:\x00-\x1f\x7f]/.test(x) &&
    x.split('/').every(part => part && part !== '.' && part !== '..');
const declaration = x => relative(x) && x.endsWith('.d.ts');

function legal(request) {
    if (!record(request) || Object.keys(request).length !== 5) return false;
    const { c, file, line, action, text } = request;
    if (!record(c) || !record(c.before) || !relative(c.pkg) || !relative(c.test) ||
        declaration(c.test) || !declaration(c.decl) || !Object.hasOwn(c.before, c.decl) ||
        !Object.hasOwn(c.before, 'index.d.ts') || typeof c.new !== 'string' ||
        typeof c.example !== 'string' || (c.before[c.test] != null && typeof c.before[c.test] !== 'string')) return false;

    return declaration(file) && Object.hasOwn(c.before, file) &&
        Number.isSafeInteger(line) && line >= 1 && ['before', 'after', 'replace'].includes(action) &&
        typeof text === 'string' && text.length <= 400 && /[^\s;]/.test(text) &&
        !/[\x00-\x08\x0a-\x1f\x7f-\x9f\u2028\u2029]/.test(text) &&
        !/\/\/|\/\*|\*\/|#!|@ts-/i.test(text);
}

const parse = (file, text) => ts.createSourceFile(file, text, ts.ScriptTarget.ES2022, true, ts.ScriptKind.TS);

function edit(source, { line, action, text }) {
    const offsets = source.getLineStarts();
    let start = offsets[line - 1];
    // The offset after a final newline is not an editable line.
    if (start === undefined || start === source.text.length) return;
    if (start === 0 && source.text.startsWith('\ufeff')) start++;
    const next = offsets[line] ?? source.text.length;
    const eol = source.text.slice(start, next).match(/(?:\r\n|[\r\n\u2028\u2029])$/)?.[0] ?? '';
    const end = next - eol.length;
    const prefix = source.text.slice(0, action === 'after' ? end : start) + (action === 'after' ? eol || '\n' : '');
    const suffix = (action === 'before' ? eol || '\n' : '') + source.text.slice(action === 'before' ? start : end);
    return {
        source: parse(source.fileName, prefix + text + suffix),
        start: prefix.length + text.length - text.trimStart().length,
        end: prefix.length + text.trimEnd().length,
    };
}

// Rebuild only string literals, not template literals or identifiers. The printer then
// quotes their decoded values consistently without rewriting whitespace inside them.
function print(source, original, replacement) {
    return ts.createPrinter({ removeComments: true, newLine: ts.NewLineKind.LineFeed }, {
        substituteNode(_hint, node) {
            if (node === original) return replacement;
            return ts.isStringLiteral(node) ? ts.factory.createStringLiteral(node.text) : node;
        },
    }).printFile(source);
}

function children(node) {
    const result = [];
    ts.forEachChild(node, child => { result.push(child); });
    return result;
}

// Follow the same AST path, not just an interface name (which can recur or merge).
function counterpart(node, reference) {
    if (ts.isSourceFile(node)) return reference;
    const parent = counterpart(node.parent, reference);
    if (!parent || parent.kind !== node.parent.kind) return;
    return children(parent)[children(node.parent).indexOf(node)];
}

function matchesMovedMember({ source, start, end }, reference, expected) {
    let member = ts.getTokenAtPosition(source, start);
    while (member && !ts.isPropertySignature(member) && !ts.isMethodSignature(member)) member = member.parent;
    if (!member || member.getStart(source) !== start || member.end !== end ||
        !(ts.isIdentifier(member.name) || ts.isStringLiteral(member.name))) return false;
    const group = member.parent;
    if (!ts.isInterfaceDeclaration(group) && !ts.isTypeLiteralNode(group)) return false;
    const target = counterpart(group, reference);
    if (!target || target.kind !== group.kind) return false;

    // Only the inserted member may move. Never sort overloads or the surrounding file.
    const sameName = m => m.name?.text === member.name.text;
    if (group.members.some(m => m.name && ts.isComputedPropertyName(m.name)) ||
        group.members.filter(sameName).length !== 1) return false;
    const index = target.members.findIndex(sameName);
    if (index < 0) return false;
    const members = group.members.filter(m => m !== member);
    members.splice(index, 0, member);
    const moved = ts.isInterfaceDeclaration(group)
        ? ts.factory.updateInterfaceDeclaration(group, group.modifiers, group.name, group.typeParameters, group.heritageClauses, members)
        : ts.factory.updateTypeLiteralNode(group, members);
    return print(source, group, moved) === expected;
}

function score(request) {
    if (!legal(request)) return invalid;
    const { c, file, action } = request;
    const declarations = Object.fromEntries(Object.entries(c.before).filter(([name]) => name.endsWith('.d.ts')));
    if (Object.entries(declarations).some(([name, text]) => !relative(name) || typeof text !== 'string')) return invalid;
    const original = parse(file, declarations[file]);
    const edited = edit(original, request);
    if (!edited || edited.source.parseDiagnostics.length) return invalid;
    const actual = print(edited.source);
    if (actual === print(original)) return invalid;

    let exact = false;
    if (file === c.decl) {
        const reference = parse(file, c.new);
        if (reference.parseDiagnostics.length) return invalid;
        const expected = print(reference);
        exact = actual === expected || (action !== 'replace' && matchesMovedMember(edited, reference, expected));
    }

    // The reference is never a compiler input. Both controls see only the candidate.
    declarations[file] = edited.source.text;
    const passes = test => compile(c.pkg, declarations, c.test, test).length === 0;
    const clean = passes(c.before[c.test] ?? null) && passes(c.example);
    return { valid: true, exact, clean, solved: exact && clean };
}

if (require.main === module) {
    const input = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
    input.on('line', line => {
        let result;
        try { result = score(JSON.parse(line)); } catch { result = invalid; }
        process.stdout.write(JSON.stringify(result) + '\n');
    });
}
