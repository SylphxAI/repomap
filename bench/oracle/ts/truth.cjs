// Run separately from the binary under test. Only TypeScript reads the source.
const path = require('node:path');
const ts = require(path.join(process.env.NODE_PATH, 'typescript'));
if (ts.version !== '5.9.3') throw Error('expected TypeScript 5.9.3');

const [directory, repo, revision] = process.argv.slice(2);
if (!directory || !repo || !revision) {
  throw Error('usage: node truth.cjs SOURCE_ROOT REPO REVISION');
}
const root = path.resolve(directory);
const paths = ts.sys.readDirectory(root, ['.ts', '.tsx', '.mts', '.cts'], ['**/node_modules/**']);
if (!paths.length) throw Error(`no TypeScript sources in ${root}`);
const program = ts.createProgram(paths, {
  target: ts.ScriptTarget.ESNext,
  module: ts.ModuleKind.Preserve,
  moduleResolution: ts.ModuleResolutionKind.Bundler,
  strict: true,
  noEmit: true,
  types: [],
});
const checker = program.getTypeChecker();
const files = paths.map(p => program.getSourceFile(p)).filter(f => !f.isDeclarationFile);
const targets = [];
const definitions = new Map(); // declaration node -> ID
const incoming = new Map();   // ID -> set of direct caller IDs
const enclosing = new Map();  // lexical parent, for test reachability only
const tests = new Map();      // ID -> test file

function unwrap(node) {
  while (ts.isParenthesizedExpression(node) || ts.isAsExpression(node) ||
         ts.isSatisfiesExpression(node) || ts.isNonNullExpression(node) ||
         ts.isTypeAssertionExpression(node)) node = node.expression;
  return node;
}

// Return the declaration that supplies the function's name, not an overload
// signature, an inferred function-valued reference, or a call to a factory.
function binding(fn) {
  if (!ts.isFunctionLike(fn) || !fn.body) return;
  if (ts.isArrowFunction(fn) || ts.isFunctionExpression(fn)) {
    let p = fn.parent;
    while (ts.isExpression(p) && unwrap(p) === fn) p = p.parent;
    if (ts.isVariableDeclaration(p) || ts.isPropertyAssignment(p) ||
        ts.isPropertyDeclaration(p)) return p;
  }
  if (fn.name) return fn;
}

function index(file) {
  const name = path.relative(root, file.fileName).split(path.sep).join('/');
  const test = /(^|\/)(tests?|__tests__)(\/|\.)|(_test|\.test|\.spec)\./.test(name);
  const module = `${name}:1#<module>`;
  if (test) tests.set(module, name);
  definitions.set(file, module);

  function visit(node, parent) {
    const decl = binding(node);
    if (decl && (ts.isIdentifier(decl.name) || ts.isStringLiteral(decl.name) ||
                 ts.isPrivateIdentifier(decl.name))) {
      const line = file.getLineAndCharacterOfPosition(decl.getStart(file)).line + 1;
      const id = `${name}:${line}#${decl.name.text}`;
      definitions.set(decl, id);
      definitions.set(node, id);
      if (test) tests.set(id, name);
      if (parent !== module) enclosing.set(id, parent);
      if ((ts.isFunctionDeclaration(decl) && decl.parent === file) ||
          (ts.isVariableDeclaration(decl) && ts.isVariableStatement(decl.parent.parent) &&
           decl.parent.parent.parent === file)) targets.push(id);
      parent = id;
    }
    ts.forEachChild(node, child => visit(child, parent));
  }
  visit(file, module);
}

function implementation(symbol) {
  if (symbol?.flags & ts.SymbolFlags.Alias) symbol = checker.getAliasedSymbol(symbol);
  for (const decl of symbol?.declarations ?? []) {
    const id = definitions.get(decl);
    if (id) return id;
  }
}

function resolve(call) {
  const decl = checker.getResolvedSignature(call)?.declaration;
  if (decl) {
    const id = definitions.get(decl) || (decl.name && implementation(checker.getSymbolAtLocation(decl.name)));
    if (id) return id;
  }
  // An annotated arrow's resolved signature may be a type rather than a body.
  const expr = unwrap(call.expression);
  return implementation(checker.getSymbolAtLocation(expr));
}

function link(node, caller) {
  caller = definitions.get(node) ?? caller;
  if (ts.isCallExpression(node)) {
    const callee = resolve(node);
    if (callee) {
      if (!incoming.has(callee)) incoming.set(callee, new Set());
      incoming.get(callee).add(caller);
    }
  }
  ts.forEachChild(node, child => link(child, caller));
}

function query(target) {
  const reached = new Set([target]);
  const found = new Set();
  for (const id of reached) {
    if (tests.has(id)) found.add(tests.get(id));
    if (enclosing.has(id)) reached.add(enclosing.get(id));
    for (const caller of incoming.get(id) ?? []) reached.add(caller);
  }
  return { target, callers: [...(incoming.get(target) ?? [])].sort(), tests: [...found].sort() };
}

files.forEach(index);
for (const file of files) link(file);
if (!targets.length || new Set(targets).size !== targets.length) throw Error('empty or ambiguous target set');
const queries = targets.sort().map(query);
console.log(JSON.stringify({ repo, revision, queries }));
