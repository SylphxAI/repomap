// Syntax only. No package load, type checking, execution or disk writes.
package main

import (
	"bytes"
	"encoding/json"
	"fmt"
	"go/ast"
	"go/format"
	"go/parser"
	"go/token"
	"os"
	"strings"
)

type Query struct {
	Files       map[string]string
	Names       []string
	Expressions []string
}
type Node struct {
	File, Name, Type, Caller, Body, Base, Key string
	Line, Offset, End                         int
	Definition                                bool
}
type Result struct {
	Invalid bool
	Nodes   []Node
	Normal  []string
}

func printNode(f *token.FileSet, n any) string {
	var b bytes.Buffer
	if err := format.Node(&b, f, n); err != nil {
		panic(err)
	}
	return b.String()
}
func normal(expr string) string {
	fs := token.NewFileSet()
	node, err := parser.ParseExprFrom(fs, "", "f"+expr, 0)
	if err != nil {
		return ""
	}
	c, ok := node.(*ast.CallExpr)
	if !ok {
		return ""
	}
	if v, ok := c.Fun.(*ast.Ident); !ok || v.Name != "f" {
		return ""
	}
	a := []string{}
	for _, arg := range c.Args {
		a = append(a, printNode(token.NewFileSet(), arg))
	}
	s := strings.Join(a, ", ")
	if c.Ellipsis.IsValid() {
		s += "..."
	}
	return "(" + s + ")"
}
func parse(q Query) Result {
	r := Result{Nodes: []Node{}}
	names := map[string]bool{}
	for _, n := range q.Names {
		names[n] = true
	}
	for _, s := range q.Expressions {
		r.Normal = append(r.Normal, normal(s))
	}
	for file, source := range q.Files {
		fs := token.NewFileSet()
		fileNode, err := parser.ParseFile(fs, file, source, parser.SkipObjectResolution)
		if err != nil {
			return Result{Invalid: true}
		}
		pos := func(p token.Pos) token.Position { return fs.PositionFor(p, false) }
		for _, decl := range fileNode.Decls {
			fn, ok := decl.(*ast.FuncDecl)
			if !ok {
				continue
			}
			receiver := ""
			if fn.Recv != nil {
				receiver = strings.TrimPrefix(printNode(fs, fn.Recv.List[0].Type), "*")
			}
			begin := pos(fn.Pos())
			caller := fmt.Sprintf("%s:%d#%s", file, begin.Line, fn.Name.Name)
			key := file + ":" + receiver + "." + fn.Name.Name
			if names[fn.Name.Name] && fn.Body != nil {
				id := pos(fn.Name.Pos())
				end := pos(fn.Body.Lbrace).Offset
				r.Nodes = append(r.Nodes, Node{file, fn.Name.Name, receiver, caller, strings.TrimSpace(source[begin.Offset:end]), "", key, id.Line, id.Offset, end, true})
			}
			if fn.Body == nil {
				continue
			}
			ast.Inspect(fn.Body, func(node ast.Node) bool {
				c, ok := node.(*ast.CallExpr)
				if !ok {
					return true
				}
				s, ok := c.Fun.(*ast.SelectorExpr)
				if !ok || !names[s.Sel.Name] {
					return true
				}
				id := pos(s.Sel.Pos())
				end := pos(c.End()).Offset
				body := normal(source[pos(c.Lparen).Offset:end])
				if body == "" {
					r.Invalid = true
					return false
				}
				r.Nodes = append(r.Nodes, Node{file, s.Sel.Name, receiver, caller, body, printNode(fs, s.X), key, id.Line, id.Offset, end, false})
				return true
			})
		}
	}
	return r
}
func main() {
	d := json.NewDecoder(os.Stdin)
	e := json.NewEncoder(os.Stdout)
	for {
		var q Query
		if d.Decode(&q) != nil {
			return
		}
		if err := e.Encode(parse(q)); err != nil {
			panic(err)
		}
	}
}
