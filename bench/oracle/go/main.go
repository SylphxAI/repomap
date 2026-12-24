// Build package-local call and implementation ground truth for the Go stdlib.
package main

import (
	"encoding/json"
	"flag"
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

var defaults = []string{
	"strings", "bytes", "strconv", "encoding/csv", "encoding/hex", "container/heap", "sort",
	"container/list", "container/ring", "encoding/base64", "encoding/xml", "regexp", "go/scanner",
	"go/ast", "go/parser", "go/token", "text/template/parse", "slices", "maps",
}

var roots = flag.String("roots", "/tmp/go-packages", "directory for package roots")
var out = flag.String("out", "/tmp/go-truth", "directory for JSON truth files")

type metadata struct {
	ImportPath, Dir                string
	Standard                       bool
	GoFiles, CgoFiles, TestGoFiles []string
}

type result struct {
	Repo     string `json:"repo"`
	Revision string `json:"revision"`
	Queries  []any  `json:"queries"`
}

type calls struct {
	Target  string   `json:"target"`
	Callers []string `json:"callers"`
	Tests   []string `json:"tests"`
}

type implementations struct {
	Target       string   `json:"target"`
	Implementors []string `json:"implementors"`
}

func check(err error) {
	if err != nil {
		log.Fatal(err)
	}
}

func main() {
	flag.Parse()
	packages := flag.Args()
	if len(packages) == 0 {
		packages = defaults
	}
	for _, path := range packages {
		for _, other := range packages {
			if strings.HasPrefix(other, path+"/") {
				log.Fatalf("nested roots %s and %s require separate runs and directories", path, other)
			}
		}
	}
	check(os.MkdirAll(*out, 0755))
	fset := token.NewFileSet()
	cfg := types.Config{Importer: importer.ForCompiler(fset, "gc", nil), Sizes: types.SizesFor("gc", runtime.GOARCH)}
	for _, path := range packages {
		cmd := exec.Command("go", "list", "-json", "--", path)
		cmd.Stderr = os.Stderr
		data, err := cmd.Output()
		check(err)
		var p metadata
		check(json.Unmarshal(data, &p))
		if !p.Standard || p.ImportPath != path || len(p.CgoFiles) != 0 {
			log.Fatalf("expected a canonical non-cgo stdlib package: %q", path)
		}
		root := filepath.Join(*roots, path)
		check(os.MkdirAll(root, 0755))
		names := append(p.GoFiles, p.TestGoFiles...)
		expected := set{}
		for _, name := range names {
			expected[name] = true
		}
		entries, err := os.ReadDir(root)
		check(err)
		for _, entry := range entries {
			if !expected[entry.Name()] || !entry.Type().IsRegular() {
				log.Fatalf("unexpected entry %s in %s; rerun with fresh -roots", entry.Name(), root)
			}
		}
		var files []*ast.File
		for _, name := range names {
			src, err := os.ReadFile(filepath.Join(p.Dir, name))
			check(err)
			file, err := parser.ParseFile(fset, name, src, parser.SkipObjectResolution)
			check(err)
			files = append(files, file)
			check(os.WriteFile(filepath.Join(root, name), src, 0644))
		}
		info := types.Info{Defs: map[*ast.Ident]types.Object{}, Uses: map[*ast.Ident]types.Object{}}
		_, err = cfg.Check(path, fset, files, &info)
		check(err)
		truth := result{Repo: path, Revision: runtime.Version(), Queries: queries(fset, files, &info)}
		raw, err := json.MarshalIndent(truth, "", "  ")
		check(err)
		dest := filepath.Join(*out, strings.ReplaceAll(path, "/", "_")+".json")
		check(os.WriteFile(dest, append(raw, '\n'), 0644))
		fmt.Printf("%s\t%s\t%d files\t%d queries\n", root, dest, len(files), len(truth.Queries))
	}
}

type set map[string]bool

func (s set) sorted() []string {
	a := make([]string, 0, len(s))
	for k := range s {
		a = append(a, k)
	}
	sort.Strings(a)
	return a
}

// Resolve only direct calls. A variable of function type is not a declaration
// of its runtime callee. Indexed generic instantiations refer to their origin.
func callee(info *types.Info, expr ast.Expr) *types.Func {
	var id *ast.Ident
	switch e := ast.Unparen(expr).(type) {
	case *ast.Ident:
		id = e
	case *ast.SelectorExpr:
		id = e.Sel
	case *ast.IndexExpr:
		return callee(info, e.X)
	case *ast.IndexListExpr:
		return callee(info, e.X)
	}
	if fn, ok := info.Uses[id].(*types.Func); ok {
		return fn.Origin()
	}
	return nil
}

func queries(fset *token.FileSet, files []*ast.File, info *types.Info) []any {
	id := func(n ast.Node, name string) string {
		p := fset.PositionFor(n.Pos(), false)
		return fmt.Sprintf("%s:%d#%s", p.Filename, p.Line, name)
	}
	incoming := map[string]set{}
	functions := map[*types.Func]string{}
	concrete := map[string]*types.Named{}
	interfaces := map[string]*types.Interface{}
	var targets []string
	for _, file := range files {
		for _, decl := range file.Decls {
			switch d := decl.(type) {
			case *ast.FuncDecl:
				fn := info.Defs[d.Name].(*types.Func)
				key := id(d, fn.Name())
				functions[fn] = key
				incoming[key] = set{}
				targets = append(targets, key)
			case *ast.GenDecl:
				for _, spec := range d.Specs {
					ts, ok := spec.(*ast.TypeSpec)
					if !ok || ts.Assign.IsValid() {
						continue
					}
					obj := info.Defs[ts.Name].(*types.TypeName)
					named := obj.Type().(*types.Named)
					key := id(ts, obj.Name())
					if iface, ok := named.Underlying().(*types.Interface); ok {
						interfaces[key] = iface
					} else {
						concrete[key] = named
					}
				}
			}
		}
	}
	for _, file := range files {
		module := fset.PositionFor(file.Pos(), false).Filename + ":1#<module>"
		for _, decl := range file.Decls {
			caller := module
			if d, ok := decl.(*ast.FuncDecl); ok {
				caller = functions[info.Defs[d.Name].(*types.Func)]
			}
			// Anonymous functions inherit their nearest named function or module.
			ast.Inspect(decl, func(n ast.Node) bool {
				if call, ok := n.(*ast.CallExpr); ok {
					if target, ok := functions[callee(info, call.Fun)]; ok {
						incoming[target][caller] = true
					}
				}
				return true
			})
		}
	}
	for name := range interfaces {
		targets = append(targets, name)
	}
	sort.Strings(targets)
	rows := make([]any, 0, len(targets))
	for _, target := range targets {
		if iface, ok := interfaces[target]; ok {
			impl := set{}
			for key, named := range concrete {
				if types.Implements(named, iface) || types.Implements(types.NewPointer(named), iface) {
					impl[key] = true
				}
			}
			rows = append(rows, implementations{target, impl.sorted()})
		} else {
			rows = append(rows, calls{target, incoming[target].sorted(), tests(incoming, target)})
		}
	}
	return rows
}

func tests(incoming map[string]set, target string) []string {
	result, seen := set{}, set{target: true}
	queue := []string{target}
	for len(queue) > 0 {
		v := queue[0]
		queue = queue[1:]
		path, _, _ := strings.Cut(v, ":")
		if strings.HasSuffix(path, "_test.go") {
			result[path] = true
		}
		for caller := range incoming[v] {
			if !seen[caller] {
				seen[caller] = true
				queue = append(queue, caller)
			}
		}
	}
	return result.sorted()
}
