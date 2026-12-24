'use strict';

// Synthetic end-to-end checks; only the real JSONL entry point and offline compiler.
const assert = require('node:assert/strict');
const { spawnSync } = require('node:child_process');

const invalid = { valid: false, exact: false, clean: false, solved: false };
const dirty = { valid: true, exact: false, clean: false, solved: false };
const alternative = { ...dirty, clean: true };
const regression = { ...dirty, exact: true };
const solved = { valid: true, exact: true, clean: true, solved: true };

const decl = 'index.d.ts';
const test = 'widget-tests.ts';
const src = 'export interface Widget {\n    id: number;\n    name?: string;\n}\n';
const member = '    mode?: "auto";';
const importWidget = 'import { Widget } from "widget"; ';
const c = {
    pkg: 'widget', decl, test,
    before: { [decl]: src, [test]: importWidget + 'const old: Widget = { id: 1 };' },
    new: src.replace('}', member + '\n}'),
    example: importWidget + 'const example: Widget = { id: 1, mode: "auto" }; throw new Error();',
};
const request = { c, file: decl, line: 4, action: 'before', text: member };
const cases = [];
function add(label, changes, expected) {
    cases.push({ label, input: JSON.stringify({ ...request, ...changes }), expected });
}

for (const input of ['', '{', '[]', 'null', 'true', '"foo"', '{}']) {
    cases.push({ label: `invalid JSON or request: ${input}`, input, expected: invalid });
}
for (const changes of [
    { extra: 'extra' }, { c: null }, { c: { ...c, before: {} } }, { action: 'delete' },
    { file: test }, { file: 'missing.d.ts' }, { file: '../index.d.ts' }, { file: '/index.d.ts' },
    { file: 'constructor' }, { file: `${decl}\0` }, { file: [decl] }, { file: null },
    ...[0, -1, 1.5, '2', 5, null, 2 ** 54].map(line => ({ line })),
    ...[null, 33, [], '', '  ', ' ; ', member.padEnd(401), 'x: number; // comment', '/* comment */',
        '/// <reference path="other.d.ts" />', '*/', '#!foo', '"@TS-IGNORE": number;',
        ...['\r', '\n', '\x00', '\u0085', '\u2028', '\u2029'].map(ch => `a: number;${ch}b: string;`),
        'broken: [;', 'mode?: "auto',
    ].map(text => ({ text })),
    { action: 'replace', line: 2, text: '    id: number;' },
    { action: 'replace', line: 2, text: 'id :number' },
]) add('reject ' + JSON.stringify(changes), changes, invalid);

add('before', {}, solved);
add('after, quotes, whitespace and separator', { line: 3, action: 'after', text: "mode ? : 'auto'," }, solved);
add('one inserted property moved', { line: 1, action: 'after', text: "\tmode?:'auto'" }, solved);
add('400 characters', { text: member.padEnd(400) }, solved);
add('missing old test', { c: { ...c, before: { [decl]: src } } }, solved);
add('weaker type passes but is not exact', { text: 'mode?: any;' }, alternative);
add('different value fails new example', { text: 'mode?: "manual";' }, dirty);
add('type error is not a syntax error', { text: 'mode?: NotDeclared;' }, dirty);
add('wrong structure', { text: 'mode?: "auto"; extra?: string;' }, alternative);
add('only prior test fails', { c: { ...c, new: c.new.replace('mode?', 'mode') }, text: 'mode: "auto";' }, regression);
add('only new example fails', { c: { ...c, example: c.example.replace('auto', 'manual') } }, regression);
add('do not reorder unrelated properties', {
    line: 2,
    c: { ...c, new: c.new.replace('id: number;\n    name?: string;', 'name?: string;\n    id: number;') },
}, alternative);
add('reject misplaced overload as exact', {
    line: 2, text: 'f(x: string): number;',
    c: {
        ...c, before: { [decl]: 'export interface Widget {\n f(x: string): string;\n}' },
        new: 'export interface Widget {\n f(x: string): string;\n f(x: string): number;\n}',
        example: importWidget + 'declare const w: Widget; w.f("test");',
    },
}, alternative);
add('do not move across a computed overload', {
    line: 2, text: 'f(x: string): number;',
    c: {
        ...c, before: { [decl]: 'export interface Widget {\n ["f"](x: string): string;\n}' },
        new: 'export interface Widget {\n ["f"](x: string): string;\n f(x: string): number;\n}',
        example: importWidget + 'declare const w: Widget; w.f("test");',
    },
}, alternative);
add('unique moved method within a type literal', {
    line: 2, text: 'start(): void;',
    c: {
        ...c, before: { [decl]: 'export type Widget = {\n id: number;\n}' },
        new: 'export type Widget = { id: number; start(): void; };',
        example: importWidget + 'declare const w: Widget; w.start();',
    },
}, solved);
add('replace in nested declaration, BOM, CRLF and no trailing newline', {
    c: {
        ...c, decl: 'lib/item.d.ts',
        before: { [decl]: 'export * from "./lib/item";', 'lib/item.d.ts': '\ufeff// synthetic\r\nexport type Kind = "manual";' },
        new: '// reference\nexport type Kind = "manual" | "auto";\n',
        example: 'import {Kind} from "widget"; const k: Kind = "auto";',
    },
    file: 'lib/item.d.ts', line: 2, action: 'replace', text: "export type Kind='manual'|'auto'",
}, solved);
add('wrong declaration can compile via merging, never exact', {
    file: 'other.d.ts', line: 1, action: 'after',
    c: {
        ...c,
        before: {
            [decl]: '/// <reference path="other.d.ts" />\ninterface JudgeWidget {\n id: number;\n}',
            'other.d.ts': 'interface JudgeWidget {\n}',
        },
        new: '/// <reference path="other.d.ts" />\ninterface JudgeWidget {\n id: number;\n mode?: "auto";\n}',
        example: 'const w: JudgeWidget = { id: 1, mode: "auto" };',
    },
}, alternative);
add('after final unterminated line', {
    c: {
        ...c, before: { [decl]: 'export type Id = number;' },
        new: 'export type Id = number;\nexport type Kind = string;',
        example: 'import {Kind} from "widget"; const k: Kind = "auto";',
    },
    line: 1, action: 'after', text: 'export type Kind = string;',
}, solved);

const result = spawnSync(process.execPath, [require.resolve('./judge.cjs')], {
    input: cases.map(x => x.input).join('\n'), encoding: 'utf8',
});
assert.ifError(result.error);
assert.equal(result.status, 0, result.stderr);
assert.equal(result.stderr, '');
const lines = result.stdout.split('\n');
assert.equal(lines.pop(), '');
assert.equal(lines.length, cases.length);
cases.forEach(({ label, expected }, i) => assert.deepEqual(JSON.parse(lines[i]), expected, label));
console.log(`Passed ${cases.length} synthetic judge checks.`);
