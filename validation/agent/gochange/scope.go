// Enumerate package-local rename tasks from the pinned standard library. Compiler
// facts are reserved for sample construction and grading, not candidate retrieval.
package main

import (
	"encoding/json"
	"fmt"
	"go/ast"
	"go/importer"
	"go/parser"
	"go/token"
	"go/types"
	"log"
	"os"
	"os/exec"
	"path/filepath"
	"runtime"
	"sort"
	"strings"
)

type Package struct {
	ImportPath, Dir      string
	Standard             bool
	GoFiles, TestGoFiles []string
}
type Site struct {
	Key, Caller, File string
	Line, Offset      int
}
type Task struct {
	Package, Target, Name string
	Def                   Site
	Sites                 []Site
	Hits                  []int
}
type Job struct {
	Package, Target string
	Edits           []int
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
		must(err)
		files = append(files, f)
	}
	cfg := types.Config{Importer: importer.ForCompiler(fset, "gc", nil), Sizes: types.SizesFor("gc", runtime.GOARCH)}
	info := types.Info{Defs: map[*ast.Ident]types.Object{}, Uses: map[*ast.Ident]types.Object{}}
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
					}
				}
				return true
			})
		}
	}
	bad := map[*types.Func]bool{}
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
			if obj == nil || bad[obj] || !ast.IsExported(name) {
				continue
			}
			t := Task{path, key(f), name, site(f.Name, key(f)), calls[name], nil}
			cross := false
			for i, s := range t.Sites {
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

func check(t Task, src Source, edits []int) Check {
	rows := []Site{t.Def}
	seen := map[int]bool{}
	for _, i := range edits {
		if i < 0 || i >= len(t.Sites) || seen[i] {
			log.Fatal("invalid offset")
		}
		seen[i] = true
		rows = append(rows, t.Sites[i])
	}
	sort.Slice(rows, func(i, j int) bool { return rows[i].Offset > rows[j].Offset })
	next := Source{}
	for name, bytes := range src {
		next[name] = bytes
	}
	for _, s := range rows {
		text := next[s.File]
		n := s.Offset
		if text[n:n+len(t.Name)] != t.Name {
			log.Fatal("stale source")
		}
		next[s.File] = text[:n] + t.Name + "Updated" + text[n+len(t.Name):]
	}
	_, c := analyze(t.Package, next, false)
	return c
}
func main() {
	if runtime.Version() != "go1.27.4" || runtime.GOARCH != "amd64" || runtime.GOOS != "linux" || os.Getenv("CGO_ENABLED") != "0" || os.Getenv("GOPROXY") != "off" {
		log.Fatal("expected Go 1.27.4 linux/amd64, CGO_ENABLED=0 GOPROXY=off")
	}
	raw, err := os.ReadFile("packages.txt")
	must(err)
	pkgs := strings.Fields(string(raw))
	cmd := exec.Command("go", append([]string{"list", "-json", "--"}, pkgs...)...)
	cmd.Stderr = os.Stderr
	data, err := cmd.Output()
	must(err)
	dec := json.NewDecoder(strings.NewReader(string(data)))
	out := json.NewEncoder(os.Stdout)
	tasks := map[string]Task{}
	sources := map[string]Source{}
	for _, path := range pkgs {
		var p Package
		must(dec.Decode(&p))
		if p.ImportPath != path || !p.Standard {
			log.Fatal(path)
		}
		src := Source{}
		for _, name := range append(p.GoFiles, p.TestGoFiles...) {
			b, err := os.ReadFile(filepath.Join(p.Dir, name))
			must(err)
			src[name] = string(b)
		}
		panel, status := analyze(path, src, true)
		if !status.Pass {
			fmt.Fprintln(os.Stderr, path, "failed initial check")
			continue
		}
		for _, t := range panel {
			if !check(t, src, t.Hits).Pass || check(t, src, nil).Pass {
				continue
			}
			tasks[path+"/"+t.Target] = t
			sources[path] = src
			must(out.Encode(t))
		}
		if len(os.Args) > 1 {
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
			if err.Error() == "EOF" {
				return
			}
			must(err)
		}
		t, ok := tasks[job.Package+"/"+job.Target]
		if !ok {
			log.Fatal("unknown task")
		}
		must(out.Encode(check(t, sources[t.Package], job.Edits)))
	}
}
