const ts = require('typescript');
const fs = require('fs');
const readline = require('readline');
const path = require('path');
const { normalize, dirname } = path.posix;
const libdir = path.dirname(require.resolve('typescript'));
const libs = new Map(fs.readdirSync(libdir)
    .filter(name => /^lib\.[\w.]+\.d\.ts$/.test(name))
    .map(name => ['/lib/' + name, fs.readFileSync(path.join(libdir, name), 'utf8')]));
if (ts.version !== '5.9.3' || !libs.has('/lib/lib.es2022.full.d.ts')) throw Error('version');

// No default compiler host: even reference directives can only refer to these strings.
function compile(pkg, declarations, test, example) {
    const sources = new Map([...libs, ...Object.entries(declarations).map(([k,v])=>['/src/'+k,v])]);
    const roots = ['/src/index.d.ts'];
    if (example !== null) {
        roots.push('/src/' + test);
        sources.set(roots[1], example);
    }
    const dirs = new Set(['/']);
    for (let p of sources.keys()) {
        while (p !== '/') {
            p = dirname(p);
            dirs.add(p);
        }
    }
    const host = {
        getSourceFile(name, target) {
            const text = sources.get(normalize(name));
            if (text !== undefined) return ts.createSourceFile(name, text, target, true);
        },
        getDefaultLibFileName: () => '/lib/lib.es2022.full.d.ts',
        getDefaultLibLocation: () => '/lib',
        writeFile: () => { throw Error('write') },
        getCurrentDirectory: () => '/src',
        getDirectories: () => [],
        getCanonicalFileName: x => x,
        useCaseSensitiveFileNames: () => true,
        getNewLine: () => '\n',
        directoryExists: x => dirs.has(normalize(x).replace(/\/$/,'') || '/'),
        fileExists: x => sources.has(normalize(x)),
        readFile: x => sources.get(normalize(x)),
    };
    const name = pkg.includes('__') ? '@' + pkg.replace('__','/') : pkg;
    const program = ts.createProgram(roots, {
        noEmit:true, strict:true, types:[], skipLibCheck:false, skipDefaultLibCheck:true,
        module:ts.ModuleKind.CommonJS, moduleResolution:ts.ModuleResolutionKind.Node10,
        esModuleInterop:true, target:ts.ScriptTarget.ES2022,
        baseUrl:'/src', paths:{ [name]:['index.d.ts'], [name+'/*']:['*'] },
    }, host);
    const errors = ts.getPreEmitDiagnostics(program);
    return errors.map(d => ({
        file:d.file?.fileName, code:d.code,
        text:ts.flattenDiagnosticMessageText(d.messageText, ' '),
        pos:d.file?.getLineAndCharacterOfPosition(d.start),
    }));
}
function qualify(c) {
    const directives = text => (text ?? '').split('\n').filter(l => /@ts-(?:expect-error|ignore|nocheck)/i.test(l));
    if (JSON.stringify(directives(c.example)) !== JSON.stringify(directives(c.before[c.test])) || directives(c.new).length) return 'directive';
    const old = Object.fromEntries(Object.entries(c.before).filter(([k])=> k.endsWith('.d.ts')));
    const fixed = {...old, [c.decl]:c.new};
    const prior = c.before[c.test] ?? null;
    const run = (d,t) => compile(c.pkg,d,c.test,t);
    if (run(old,prior).length) return 'dirty';
    const errors = run(old,c.example);
    if (!errors.length || errors.some(d=>d.code===2578 || d.file !== '/src/'+c.test)) return 'missing';
    if (run(fixed,c.example).length) return 'broken';
    if (run(fixed,prior).length) return 'regression';
    return errors;
}
if (require.main === module) {
    (async () => {
        let i=0;
        for await (const line of readline.createInterface({input:process.stdin})) {
            if (i++ % +process.argv[2] !== +process.argv[3]) continue;
            const c=JSON.parse(line);
            console.log(JSON.stringify({id:c.id, result:qualify(c)}));
        }
    })();
}
module.exports={compile};
