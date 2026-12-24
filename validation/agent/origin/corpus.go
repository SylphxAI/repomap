// Enumerate and grade package-local caller-name migrations. Compiler facts
// are reserved for sample construction and grading, not candidate retrieval.
package main

import (
	"bytes"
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
	"maps"
	"os"
	"os/exec"
	"path/filepath"
	"regexp"
	"runtime"
	"slices"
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
	Package, Target, Name string
	Def                   Site
	Sites                 []Site
	Hits                  []int
	param                 insertion
	args                  []insertion
}
type Job struct {
	Package, Target string
	Edits           []int
	Arguments       []string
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

func goList(args ...string) []byte {
	cmd := exec.Command(filepath.Join(runtime.GOROOT(), "bin/go"), append([]string{"list"}, args...)...)
	cmd.Dir = filepath.Join(runtime.GOROOT(), "src")
	cmd.Env = append(os.Environ(), "GOENV=off", "GOWORK=off", "GOFLAGS=")
	cmd.Stderr = os.Stderr
	out, err := cmd.Output()
	must(err)
	return out
}

// Obtain export files only for the trusted toolchain. Never ask go list or
// importer to resolve an import supplied by a module.
func standard() map[string]string {
	out := goList("-export", "-f", "{{.ImportPath}} {{.Export}}", "std")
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
var distribution bool

func lookup(path string) (io.ReadCloser, error) {
	file, ok := std[path]
	if !ok {
		return nil, fmt.Errorf("not standard: %q", path)
	}
	return os.Open(file)
}

// Verify the actual extracted module tree against the pinned Go h1, not just
// the cache's .ziphash. Go escapes uppercase letters in module cache paths.
func verified(study string, p Pin) string {
	id := p.Path + "@" + p.Version
	escaped := regexp.MustCompile(`[A-Z]`).ReplaceAllStringFunc(id, func(s string) string { return "!" + strings.ToLower(s) })
	if !fs.ValidPath(p.Path) || p.Path == "." || strings.Contains(p.Version, "/") {
		log.Fatal("invalid module pin")
	}
	dir := filepath.Join("../.local", study+"-fetch", "gopath/pkg/mod", escaped)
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

// The CLI selects a manifest, never an arbitrary path or package pattern.
func load(study string, visit func(string, Source)) {
	switch study {
	case "sign", "extend":
		distribution = false
		raw, err := os.ReadFile(filepath.Join("..", study, "pins.json"))
		must(err)
		var pins []Pin
		must(json.Unmarshal(raw, &pins))
		std = standard()
		for _, p := range pins {
			visit(p.Path, sourcesFor(verified(study, p)))
		}
		return
	case "gochange", "revise", "residual":
		distribution = true // only these trusted toolchain sources can import internal packages
	default:
		log.Fatal("unknown study")
	}
	raw, err := os.ReadFile(filepath.Join("..", study, "packages.txt"))
	must(err)
	paths := strings.Fields(string(raw))
	valid := regexp.MustCompile(`^[a-zA-Z0-9_]+(/[a-zA-Z0-9_]+)*$`)
	for _, path := range paths {
		if !valid.MatchString(path) {
			log.Fatal("invalid toolchain package")
		}
	}
	data := goList(append([]string{"-find", "-json=ImportPath,Dir,Standard,GoFiles,TestGoFiles", "--"}, paths...)...)
	dec := json.NewDecoder(bytes.NewReader(data))
	for _, path := range paths {
		var p struct {
			ImportPath, Dir      string
			Standard             bool
			GoFiles, TestGoFiles []string
		}
		must(dec.Decode(&p))
		if p.ImportPath != path || !p.Standard || p.Dir != filepath.Join(runtime.GOROOT(), "src", path) {
			log.Fatal("unexpected toolchain package: ", path)
		}
		src := Source{}
		for _, name := range append(p.GoFiles, p.TestGoFiles...) {
			b, err := os.ReadFile(filepath.Join(p.Dir, name))
			must(err)
			src[name] = string(b)
		}
		visit(path, src)
	}
}

// Byte offsets into original files; never expose patch plans to retrieval.
type insertion struct {
	file          string
	offset        int
	before, after string
}

// Keep indexed selectors too, including indexing a function field; the
// candidate list must not use compiler facts to distinguish instantiations.
func selector(fun ast.Expr) *ast.SelectorExpr {
	switch x := ast.Unparen(fun).(type) {
	case *ast.SelectorExpr:
		return x
	case *ast.IndexExpr:
		fun = x.X
	case *ast.IndexListExpr:
		fun = x.X
	default:
		return nil
	}
	s, _ := ast.Unparen(fun).(*ast.SelectorExpr)
	return s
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
	for _, name := range slices.Sorted(maps.Keys(src)) {
		f, err := parser.ParseFile(fset, name, src[name], parser.SkipObjectResolution)
		if err != nil {
			return nil, Check{File: name, Msg: err.Error()}
		}
		files = append(files, f)
	}
	cfg := types.Config{Sizes: types.SizesFor("gc", runtime.GOARCH)}
	if distribution {
		cfg.Importer = importer.Default()
	} else {
		cfg.Importer = importer.ForCompiler(fset, "gc", lookup)
	}
	var info types.Info
	if collect {
		info.Defs = map[*ast.Ident]types.Object{}
		info.Uses = map[*ast.Ident]types.Object{}
		info.Selections = map[*ast.SelectorExpr]*types.Selection{}
		info.Scopes = map[ast.Node]*types.Scope{}
	}
	_, err := cfg.Check(path, fset, files, &info)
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
	targets := map[string]int{}
	for _, file := range files {
		for _, d := range file.Decls {
			caller := pos(file).Filename + ":1#<module>"
			if f, ok := d.(*ast.FuncDecl); ok {
				caller = key(f)
				targets[caller]++
			}
			// A function literal does not change the outermost named caller.
			for c := range ast.Preorder(d) {
				call, ok := c.(*ast.CallExpr)
				if !ok {
					continue
				}
				if s := selector(call.Fun); s != nil {
					id := s.Sel
					loc := site(id, caller)
					calls[id.Name] = append(calls[id.Name], loc)
					objects[loc.Key] = fn(info.Uses[id])
					direct[id] = true
					insertions[loc.Key] = argumentAt(fset, call, info.Selections[s])
				}
			}
		}
	}
	for id, o := range info.Uses {
		if !direct[id] {
			bad[fn(o)] = true
		}
	}
	var tasks []Task
	for _, file := range files {
		for _, d := range file.Decls {
			f, ok := d.(*ast.FuncDecl)
			if !ok || f.Recv == nil || f.Body == nil || strings.HasSuffix(pos(f).Filename, "_test.go") {
				continue
			}
			name := f.Name.Name
			obj := fn(info.Defs[f.Name])
			if obj == nil || bad[obj] || targets[key(f)] != 1 || len(calls[name]) > 24 {
				continue
			}
			// Look up the type at the insertion point, including receiver type
			// parameters but not body locals or named value parameters.
			params := f.Type.Params
			_, typ := info.Scopes[f.Type].LookupParent("string", params.Opening)
			if typ != types.Universe.Lookup("string") {
				continue
			}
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
			t := Task{Package: path, Target: key(f), Name: name, Def: site(f.Name, key(f)), Sites: calls[name], param: param}
			cross := false
			for i, s := range t.Sites {
				t.args = append(t.args, insertions[s.Key])
				if objects[s.Key] == obj {
					t.Hits = append(t.Hits, i)
					cross = cross || s.File != t.Def.File
				}
			}
			if cross && len(t.Hits) <= 8 {
				tasks = append(tasks, t)
			}
		}
	}
	return tasks, ok
}

func (s Site) argument() string {
	return s.Caller[strings.LastIndexByte(s.Caller, '#')+1:]
}

// Keep each argument paired with its site while applying edits back to front.
func patched(t Task, src Source, edits []int, arguments []string) Source {
	type change struct {
		insertion
		value string
	}
	rows := []change{{t.param, "string"}}
	for k, i := range edits {
		rows = append(rows, change{t.args[i], strconv.Quote(arguments[k])})
	}
	sort.Slice(rows, func(i, j int) bool { return rows[i].offset > rows[j].offset })
	next := maps.Clone(src)
	for _, row := range rows {
		text := next[row.file]
		next[row.file] = text[:row.offset] + row.before + row.value + row.after + text[row.offset:]
	}
	return next
}

// Keep compiler-only controls independent of the exact-set requirement.
func compilePatch(t Task, src Source, edits []int, arguments []string) Check {
	_, c := analyze(t.Package, patched(t, src, edits, arguments), false)
	return c
}

func check(t Task, src Source, edits []int, arguments []string) Check {
	return grade(t, src, edits, arguments, false)
}

// Route tasks use a uniform tag. The client grades the requested value
// separately; this part checks shape, applies it, then checks sites and types.
var routeTag = regexp.MustCompile(`^(DEBUG|INFO|WARN|ERROR):(net|fs|db|ui)$`)

func grade(t Task, src Source, edits []int, arguments []string, route bool) Check {
	if len(arguments) != len(edits) {
		return Check{Msg: "expected one string per edit"}
	}
	seen := map[int]bool{}
	for k, i := range edits {
		if i < 0 || i >= len(t.Sites) || seen[i] {
			return Check{Msg: "invalid or duplicate site"}
		}
		if route {
			if arguments[k] != arguments[0] || !routeTag.MatchString(arguments[k]) {
				return Check{Msg: "invalid tag"}
			}
		} else if arguments[k] != t.Sites[i].argument() {
			return Check{Msg: "incorrect caller name"}
		}
		seen[i] = true
	}
	if c := compilePatch(t, src, edits, arguments); !c.Pass {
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

// Only offer tasks that a complete migration fixes and a declaration change
// alone breaks. Both controls start from the original, unmodified package.
func eligible(t Task, src Source) bool {
	var reference []string
	for _, i := range t.Hits {
		reference = append(reference, t.Sites[i].argument())
	}
	return check(t, src, t.Hits, reference).Pass && !compilePatch(t, src, nil, nil).Pass
}

func main() {
	if runtime.Version() != "go1.27.4" || runtime.GOARCH != "amd64" || runtime.GOOS != "linux" || os.Getenv("CGO_ENABLED") != "0" || os.Getenv("GOPROXY") != "off" {
		log.Fatal("expected Go 1.27.4 linux/amd64, CGO_ENABLED=0 GOPROXY=off")
	}
	if os.Getenv("GOTOOLCHAIN") != "local" || (len(os.Args) != 3 && len(os.Args) != 4) || !filepath.IsAbs(os.Args[1]) {
		log.Fatal("expected GOTOOLCHAIN=local, absolute empty work directory and study")
	}
	route := len(os.Args) == 4 && os.Args[3] == "route"
	if len(os.Args) == 4 && !route && os.Args[3] != "origin" {
		log.Fatal("invalid mode")
	}
	work, err := os.OpenRoot(os.Args[1])
	must(err)
	defer work.Close()
	entries, err := fs.ReadDir(work.FS(), ".")
	must(err)
	if len(entries) > 0 {
		log.Fatal("work not empty")
	}
	out := json.NewEncoder(os.Stdout)
	tasks := map[[2]string]Task{}
	sources := map[string]Source{}
	load(os.Args[2], func(path string, src Source) {
		if len(src) == 0 {
			fmt.Fprintln(os.Stderr, path, "excluded")
			return
		}
		panel, status := analyze(path, src, true)
		if !status.Pass {
			fmt.Fprintln(os.Stderr, path, "failed initial check")
			return
		}
		for _, t := range panel {
			if !eligible(t, src) {
				continue
			}
			tasks[[2]string{path, t.Target}] = t
			sources[path] = src
			must(out.Encode(t))
		}
		if sources[path] != nil {
			dir := strings.ReplaceAll(path, "/", "_")
			must(work.Mkdir(dir, 0700))
			for name, text := range src {
				must(work.WriteFile(filepath.Join(dir, name), []byte(text), 0600))
			}
		}
	})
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
		t, ok := tasks[[2]string{job.Package, job.Target}]
		if !ok {
			log.Fatal("unknown task")
		}
		must(out.Encode(grade(t, sources[t.Package], job.Edits, job.Arguments, route)))
	}
}
