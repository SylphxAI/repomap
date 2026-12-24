// Enumerate package-local signature migrations from the pinned module roots. Compiler
// facts are reserved for sample construction and grading, not candidate retrieval.
package main

import (
	"crypto/sha256"
	"encoding/base64"
	"encoding/json"
	"fmt"
	"go/ast"
	"go/build"
	"go/importer"
	"go/parser"
	"go/token"
	"go/types"
	"io"
	"io/fs"
	"log"
	"os"
	"os/exec"
	"path/filepath"
	"regexp"
	"runtime"
	"sort"
	"strconv"
	"strings"
)

type Pin struct{ Path, Version, Sum string }

type Site struct {
	Key, Caller, File string
	Line, Offset      int
}
type Task struct {
	Package, Target, Name, OptionType string
	Def                               Site
	Sites                             []Site
	Hits                              []int
	param                             insertion
	args                              []insertion
}
type Job struct {
	Package, Target, Argument string
	Edits                     []int
}
type Check struct {
	Pass bool
	File string
	Line int
	Msg  string
}

type Source map[string]string

func must(err error) {
	if err != nil {
		log.Fatal(err)
	}
}

// Obtain export files only for the trusted toolchain. Never ask go list or
// importer to resolve an import supplied by a module.
func standard() map[string]string {
	cmd := exec.Command(filepath.Join(runtime.GOROOT(), "bin/go"), "list", "-export", "-f", "{{.ImportPath}} {{.Export}}", "std")
	cmd.Dir = filepath.Join(runtime.GOROOT(), "src")
	cmd.Env = append(os.Environ(), "GOENV=off", "GOWORK=off", "GOFLAGS=")
	cmd.Stderr = os.Stderr
	out, err := cmd.Output()
	must(err)
	files := map[string]string{"unsafe": ""}
	for _, line := range strings.Split(string(out), "\n") {
		path, file, _ := strings.Cut(line, " ")
		if file != "" && !strings.Contains("/"+path+"/", "/internal/") && !strings.HasPrefix(path, "vendor/") {
			files[path] = file
		}
	}
	return files
}

var std map[string]string

func lookup(path string) (io.ReadCloser, error) {
	file, ok := std[path]
	if !ok {
		return nil, fmt.Errorf("not standard: %q", path)
	}
	return os.Open(file)
}

// Verify the actual extracted module tree against the pinned Go h1, not just
// the cache's .ziphash. Go escapes uppercase letters in module cache paths.
func verified(p Pin) string {
	id := p.Path + "@" + p.Version
	escaped := regexp.MustCompile(`[A-Z]`).ReplaceAllStringFunc(id, func(s string) string { return "!" + strings.ToLower(s) })
	dir := filepath.Join("../.local/sign-fetch/gopath/pkg/mod", escaped)
	var names []string
	must(filepath.WalkDir(dir, func(path string, d fs.DirEntry, err error) error {
		if err != nil {
			return err
		}
		if d.IsDir() {
			return nil
		}
		if !d.Type().IsRegular() {
			return fmt.Errorf("unexpected entry %s", path)
		}
		name, err := filepath.Rel(dir, path)
		if err != nil {
			return err
		}
		names = append(names, name)
		return nil
	}))
	sort.Strings(names)
	h := sha256.New()
	for _, name := range names {
		data, err := os.ReadFile(filepath.Join(dir, name))
		must(err)
		fmt.Fprintf(h, "%x  %s/%s\n", sha256.Sum256(data), id, name)
	}
	if "h1:"+base64.StdEncoding.EncodeToString(h.Sum(nil)) != p.Sum {
		log.Fatal("bad extracted sum: ", id)
	}
	return dir
}

func sourcesFor(dir string) Source {
	entries, err := os.ReadDir(dir)
	must(err)
	src := Source{}
	pkg := ""
	for _, test := range []bool{false, true} {
		for _, e := range entries {
			n := e.Name()
			if e.IsDir() || !strings.HasSuffix(n, ".go") || strings.HasSuffix(n, "_test.go") != test {
				continue
			}
			match, err := build.Default.MatchFile(dir, n)
			must(err)
			if !match {
				continue
			}
			b, err := os.ReadFile(filepath.Join(dir, n))
			must(err)
			f, err := parser.ParseFile(token.NewFileSet(), n, b, parser.ImportsOnly|parser.SkipObjectResolution)
			must(err)
			if test && f.Name.Name != pkg {
				continue
			}
			if !test {
				pkg = f.Name.Name
			}
			valid := true
			for _, imp := range f.Imports {
				path, err := strconv.Unquote(imp.Path.Value)
				must(err)
				if _, ok := std[path]; !ok {
					valid = false
					break
				}
			}
			if valid {
				src[n] = string(b)
			} else if !test {
				return nil
			}
		}
	}
	return src
}

var ident = regexp.MustCompile(`^[A-Za-z_][A-Za-z_0-9]*$`)

func optionsType(obj *types.Func) string {
	typ := obj.Signature().Recv().Type()
	if ptr, ok := typ.(*types.Pointer); ok {
		typ = ptr.Elem()
	}
	base, ok := typ.(*types.Named)
	if !ok {
		return ""
	}
	name := base.Obj().Name()
	if !ident.MatchString(name) || !ident.MatchString(obj.Name()) {
		return ""
	}
	export := func(n string) string { return strings.ToUpper(n[:1]) + n[1:] }
	result := export(name) + export(obj.Name()) + "Options"
	if !token.IsExported(result) {
		return ""
	}
	return result
}

// Only a single, bounded, keyed literal. No comments, operators, selectors,
// strings, calls, directives, or trailing statements reach the source rewriter.
var literalChars = regexp.MustCompile(`^[A-Za-z0-9_{},: \t]+$`)

func validArgument(typ, argument string) bool {
	if len(argument) > 512 || !literalChars.MatchString(argument) {
		return false
	}
	expr, err := parser.ParseExpr(argument)
	lit, ok := expr.(*ast.CompositeLit)
	if err != nil || !ok || len(lit.Elts) != 2 {
		return false
	}
	id, ok := lit.Type.(*ast.Ident)
	if !ok || id.Name != typ {
		return false
	}
	trace, attempts := false, false
	for _, field := range lit.Elts {
		kv, ok := field.(*ast.KeyValueExpr)
		if !ok {
			return false
		}
		key, ok := kv.Key.(*ast.Ident)
		if !ok {
			return false
		}
		switch key.Name {
		case "Trace":
			v, ok := kv.Value.(*ast.Ident)
			trace = ok && v.Name == "true"
		case "Attempts":
			v, ok := kv.Value.(*ast.BasicLit)
			if !ok || v.Kind != token.INT {
				return false
			}
			n, err := strconv.ParseUint(v.Value, 0, 64)
			attempts = err == nil && n == 3
		default:
			return false
		}
	}
	return trace && attempts
}

// Byte offsets into original files; never expose patch plans to retrieval.
type insertion struct {
	file          string
	offset        int
	before, after string
}

func argumentAt(fset *token.FileSet, call *ast.CallExpr, sel *types.Selection) insertion {
	at, before, after := call.Lparen+1, "", ""
	if len(call.Args) > 0 {
		after = ", "
	} else {
		at = call.Rparen
	}
	// T.M(t, x) has an explicit receiver, before the first method parameter.
	if sel != nil && sel.Kind() == types.MethodExpr {
		if len(call.Args) > 1 {
			at = call.Args[1].Pos()
		} else {
			at, before, after = call.Args[0].End(), ", ", ""
		}
	}
	p := fset.PositionFor(at, false)
	return insertion{p.Filename, p.Offset, before, after}
}

func analyze(path string, src Source, collect bool) ([]Task, Check) {
	fset := token.NewFileSet()
	var files []*ast.File
	var names []string
	for name := range src {
		names = append(names, name)
	}
	sort.Strings(names)
	for _, name := range names {
		f, err := parser.ParseFile(fset, name, src[name], parser.SkipObjectResolution)
		if err != nil {
			return nil, Check{File: name, Msg: err.Error()}
		}
		files = append(files, f)
	}
	cfg := types.Config{Importer: importer.ForCompiler(fset, "gc", lookup), Sizes: types.SizesFor("gc", runtime.GOARCH)}
	info := types.Info{Defs: map[*ast.Ident]types.Object{}, Uses: map[*ast.Ident]types.Object{}}
	if collect {
		info.Selections = map[*ast.SelectorExpr]*types.Selection{}
		info.Scopes = map[ast.Node]*types.Scope{}
	}
	pkg, err := cfg.Check(path, fset, files, &info)
	if err != nil {
		if e, ok := err.(types.Error); ok {
			pos := fset.PositionFor(e.Pos, false)
			return nil, Check{false, pos.Filename, pos.Line, e.Msg}
		}
		must(err)
	}
	ok := Check{Pass: true}
	if !collect {
		return nil, ok
	}
	pos := func(n ast.Node) token.Position { return fset.PositionFor(n.Pos(), false) }
	key := func(d *ast.FuncDecl) string {
		p := pos(d)
		return fmt.Sprintf("%s:%d#%s", p.Filename, p.Line, d.Name.Name)
	}
	site := func(n *ast.Ident, caller string) Site {
		p := pos(n)
		return Site{fmt.Sprintf("%s:%d", p.Filename, p.Offset), caller, p.Filename, p.Line, p.Offset}
	}
	fn := func(o types.Object) *types.Func {
		if x, ok := o.(*types.Func); ok {
			return x.Origin()
		}
		return nil
	}
	// Only selector calls to a method; any other usage disqualifies its
	// declaration. Neither arity nor argument spelling nor caller identity filters
	// which same-name selector calls are exposed to retrieval.
	calls := map[string][]Site{}
	objects := map[string]*types.Func{}
	direct := map[*ast.Ident]bool{}
	insertions := map[string]insertion{}
	bad := map[*types.Func]bool{}
	// Conservatively reserve all existing identifiers, even locals, so a
	// shadowing alias cannot silently change the type of the new argument.
	reserved := map[string]bool{}
	for id := range info.Defs {
		reserved[id.Name] = true
	}
	for id := range info.Uses {
		reserved[id.Name] = true
	}
	builtin := func(scope *types.Scope, name string, p token.Pos) bool {
		if scope == nil {
			return false
		}
		_, obj := scope.LookupParent(name, p)
		return obj == types.Universe.Lookup(name)
	}
	for _, file := range files {
		for _, d := range file.Decls {
			caller := pos(file).Filename + ":1#<module>"
			if f, ok := d.(*ast.FuncDecl); ok {
				caller = key(f)
			}
			ast.Inspect(d, func(n ast.Node) bool {
				if c, ok := n.(*ast.CallExpr); ok {
					if s, ok := ast.Unparen(c.Fun).(*ast.SelectorExpr); ok {
						id := s.Sel
						loc := site(id, caller)
						calls[id.Name] = append(calls[id.Name], loc)
						objects[loc.Key] = fn(info.Uses[id])
						direct[id] = true
						insertions[loc.Key] = argumentAt(fset, c, info.Selections[s])
						if !builtin(pkg.Scope().Innermost(c.Lparen), "true", c.Lparen) {
							bad[objects[loc.Key]] = true
						}
					}
				}
				return true
			})
		}
	}
	for id, o := range info.Uses {
		if !direct[id] {
			bad[fn(o)] = true
		}
	}
	// Fail closed if two targets have the same wire key or if case folding
	// and concatenation would assign them the same exported options name.
	optionCount, targetCount := map[string]int{}, map[string]int{}
	var candidates []Task
	for _, file := range files {
		if !builtin(info.Scopes[file], "bool", file.Pos()) || !builtin(info.Scopes[file], "int", file.Pos()) {
			continue
		}
		for _, d := range file.Decls {
			f, ok := d.(*ast.FuncDecl)
			if !ok || f.Recv == nil || f.Body == nil || strings.HasSuffix(pos(f).Filename, "_test.go") {
				continue
			}
			name := f.Name.Name
			obj := fn(info.Defs[f.Name])
			if obj == nil || bad[obj] {
				continue
			}
			typ := optionsType(obj)
			if typ == "" || reserved[typ] || len(calls[name]) > 24 {
				continue
			}
			params := f.Type.Params
			at := params.Opening + 1
			if len(params.List) == 0 {
				at = params.Closing
			}
			p := fset.PositionFor(at, false)
			param := insertion{file: p.Filename, offset: p.Offset}
			if len(params.List) > 0 {
				param.after = ", "
				if len(params.List[0].Names) > 0 {
					param.before = "_ "
				}
			}
			t := Task{Package: path, Target: key(f), Name: name, OptionType: typ, Def: site(f.Name, key(f)), Sites: calls[name], param: param}
			cross := false
			for i, s := range t.Sites {
				t.args = append(t.args, insertions[s.Key])
				if objects[s.Key] == obj {
					t.Hits = append(t.Hits, i)
					cross = cross || s.File != t.Def.File
				}
			}
			if cross && len(t.Hits) <= 8 {
				candidates = append(candidates, t)
				optionCount[typ]++
				targetCount[t.Target]++
			}
		}
	}
	var tasks []Task
	for _, t := range candidates {
		if optionCount[t.OptionType] == 1 && targetCount[t.Target] == 1 {
			tasks = append(tasks, t)
		}
	}
	return tasks, ok
}

// Keep compiler-only controls independent of the exact-set requirement.
func compilePatch(t Task, src Source, argument string, edits []int) Check {
	rows := []insertion{t.param}
	for _, i := range edits {
		rows = append(rows, t.args[i])
	}
	sort.Slice(rows, func(i, j int) bool { return rows[i].offset > rows[j].offset })
	next := Source{}
	for file, text := range src {
		next[file] = text
	}
	next[t.Def.File] += "\n\ntype " + t.OptionType + " struct { Trace bool; Attempts int }\n"
	for _, row := range rows {
		text := next[row.file]
		value := argument
		if row == t.param {
			value = t.OptionType
		}
		next[row.file] = text[:row.offset] + row.before + value + row.after + text[row.offset:]
	}
	_, c := analyze(t.Package, next, false)
	return c
}

func check(t Task, src Source, argument string, edits []int) Check {
	if !validArgument(t.OptionType, argument) {
		return Check{Msg: "expected a keyed options literal matching the requested behavior"}
	}
	seen := map[int]bool{}
	for _, i := range edits {
		if i < 0 || i >= len(t.Sites) || seen[i] {
			return Check{Msg: "invalid or duplicate site"}
		}
		seen[i] = true
	}
	if c := compilePatch(t, src, argument, edits); !c.Pass {
		return c
	}
	mismatch := Check{Msg: "client set does not match target"}
	if len(edits) != len(t.Hits) {
		return mismatch
	}
	for _, i := range t.Hits {
		if !seen[i] {
			return mismatch
		}
	}
	return Check{Pass: true}
}

func main() {
	if runtime.Version() != "go1.27.4" || runtime.GOARCH != "amd64" || runtime.GOOS != "linux" || os.Getenv("CGO_ENABLED") != "0" || os.Getenv("GOPROXY") != "off" {
		log.Fatal("expected Go 1.27.4 linux/amd64, CGO_ENABLED=0 GOPROXY=off")
	}
	if os.Getenv("GOTOOLCHAIN") != "local" || len(os.Args) != 2 || !filepath.IsAbs(os.Args[1]) {
		log.Fatal("expected GOTOOLCHAIN=local and absolute empty work directory")
	}
	entries, err := os.ReadDir(os.Args[1])
	must(err)
	if len(entries) > 0 {
		log.Fatal("work not empty")
	}
	raw, err := os.ReadFile("pins.json")
	must(err)
	var pins []Pin
	must(json.Unmarshal(raw, &pins))
	std = standard()
	out := json.NewEncoder(os.Stdout)
	tasks := map[string]Task{}
	sources := map[string]Source{}
	for _, p := range pins {
		path := p.Path
		src := sourcesFor(verified(p))
		if len(src) == 0 {
			fmt.Fprintln(os.Stderr, path, "excluded")
			continue
		}
		panel, status := analyze(path, src, true)
		if !status.Pass {
			fmt.Fprintln(os.Stderr, path, "failed initial check")
			continue
		}
		for _, t := range panel {
			reference := t.OptionType + "{Trace:true, Attempts:3}"
			if !check(t, src, reference, t.Hits).Pass || compilePatch(t, src, reference, nil).Pass {
				continue
			}
			tasks[path+"/"+t.Target] = t
			sources[path] = src
			must(out.Encode(t))
		}
		if sources[path] != nil {
			dir := filepath.Join(os.Args[1], strings.ReplaceAll(path, "/", "_"))
			must(os.Mkdir(dir, 0700))
			for name, text := range src {
				must(os.WriteFile(filepath.Join(dir, name), []byte(text), 0600))
			}
		}
	}
	must(out.Encode(nil))
	in := json.NewDecoder(os.Stdin)
	for {
		var job Job
		if err := in.Decode(&job); err != nil {
			if err == io.EOF {
				return
			}
			must(err)
		}
		t, ok := tasks[job.Package+"/"+job.Target]
		if !ok {
			log.Fatal("unknown task")
		}
		must(out.Encode(check(t, sources[t.Package], job.Argument, job.Edits)))
	}
}
