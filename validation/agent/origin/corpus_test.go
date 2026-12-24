package main

import (
	"encoding/json"
	"maps"
	"slices"
	"strings"
	"testing"
)

func candidates(t *testing.T, src Source) []Task {
	t.Helper()
	panel, c := analyze("sample", src, true)
	if !c.Pass {
		t.Fatalf("invalid fixture: %+v", c)
	}
	return panel
}

func TestWire(t *testing.T) {
	for value, keys := range map[any]string{
		new(Task): "Def Hits Name Package Sites Target",
		new(Job):  "Arguments Edits Package Target",
		new(Site): "Caller File Key Line Offset",
	} {
		b, err := json.Marshal(value)
		var fields map[string]json.RawMessage
		if err != nil || json.Unmarshal(b, &fields) != nil || strings.Join(slices.Sorted(maps.Keys(fields)), " ") != keys {
			t.Fatalf("unexpected %T schema: %s (%v)", value, b, err)
		}
	}
}

func TestCallerAndPatch(t *testing.T) {
	src := Source{
		"api.go": `package sample; type X int; func (X) Do() int { return 1 }`,
		"c.go": `package sample
var x X
var _ = x.Do()
var _ = func() int { return x.Do() }()
func init() { x.Do() }
func (X) TestThing() { func() { x.Do() }() }
func Σ() { X.Do(x) }`,
	}
	task := candidates(t, src)[0]
	if len(task.Hits) != 5 || task.Sites[0].Caller != "c.go:1#<module>" || task.Sites[3].Caller != "c.go:6#TestThing" {
		t.Fatalf("bad callers: %+v", task.Sites)
	}
	edits := []int{4, 1, 3, 2, 0}
	args := []string{"Σ", "<module>", "TestThing", "init", "<module>"}
	original := maps.Clone(src)
	if c := check(task, src, edits, args); !c.Pass || !eligible(task, src) {
		t.Fatalf("reference failed: %+v", c)
	}
	next := patched(task, src, edits, args)
	if !maps.Equal(src, original) || !strings.Contains(next["api.go"], "Do(string)") || next["c.go"] != `package sample
var x X
var _ = x.Do("<module>")
var _ = func() int { return x.Do("<module>") }()
func init() { x.Do("init") }
func (X) TestThing() { func() { x.Do("TestThing") }() }
func Σ() { X.Do(x, "Σ") }` {
		t.Fatalf("incorrect rewrite: %+v", next)
	}
	for _, wrong := range []string{"testThing", "X.TestThing", "x.TestThing", "c.go:6#TestThing", `"TestThing"`, "TestThing\"); panic(1) //\n", ""} {
		args[2] = wrong
		if check(task, src, edits, args).Pass {
			t.Errorf("accepted %q", wrong)
		}
	}
}

func TestExactSet(t *testing.T) {
	src := Source{
		"api.go": `package sample
    type store[T any] struct{}
    func (s *store[T]) Put(x T, rest ...T) T { return x }
    type Other struct{}
    func (Other) Put(...any) {}`,
		"client.go": `package sample
    func use(s *store[int], o Other, xs []int) {
        (s.Put)(s.Put(1), xs...)
        (*store[int]).Put(s, 1)
        o.Put(1)
    }`,
	}
	panel := candidates(t, src)
	if len(panel) != 2 || len(panel[0].Sites) != 4 || !slices.Equal(panel[0].Hits, []int{0, 1, 2}) {
		t.Fatalf("bad tasks: %+v", panel)
	}
	task := panel[0]
	all := []int{0, 1, 2, 3}
	args := []string{"use", "use", "use", "use"}
	if !eligible(task, src) || !compilePatch(task, src, all, args).Pass {
		t.Fatal("expected valid reference and type-correct distractor")
	}
	for _, ids := range [][]int{nil, {1, 2}, all, {0, 1, 2, 2}, {-1}, {4}} {
		if check(task, src, ids, args[:len(ids)]).Pass {
			t.Errorf("accepted %v", ids)
		}
	}
	for _, bad := range [][]string{nil, args[:2], args} {
		if check(task, src, task.Hits, bad).Pass {
			t.Errorf("accepted wrong argument count: %v", bad)
		}
	}
}

func TestSignatureForms(t *testing.T) {
	for _, pair := range [][2]string{
		{"()", "x.Do(); X.Do(x,\n)"},
		{"(\n)", "x.Do(\n)"},
		{"(int, string)", `x.Do(1,"x")`},
		{"(n, m int)", "x.Do(1,2)"},
		{"(args ...int)", "x.Do(); x.Do([]int{1}...)"},
		{"(string int)", "string := 0; x.Do(string)"},
	} {
		src := Source{"x.go": "package sample; type X int; func (X) Do" + pair[0] + " {}", "other_test.go": "package sample; func use(x X){" + pair[1] + "}"}
		tasks := candidates(t, src)
		if len(tasks) != 1 || !eligible(tasks[0], src) {
			t.Errorf("bad panel for %v", pair)
		}
	}
}

func TestGenericMethods(t *testing.T) {
	src := Source{
		"api.go": `package sample; type X int; func (X) Do[A, B any](a A, b B) {}`,
		"c.go": `package sample; func use(x X, y struct{Do []func()}) {
            x.Do(1,2); x.Do[int](1,2); X.Do[int,int](x,1,2); y.Do[0]()
        }`,
	}
	tasks := candidates(t, src)
	if len(tasks) != 1 || len(tasks[0].Sites) != 4 || len(tasks[0].Hits) != 3 || !eligible(tasks[0], src) {
		t.Fatalf("bad generic method calls: %+v", tasks)
	}
}

func TestExclusions(t *testing.T) {
	for _, pair := range [][2]string{
		{"type X int; func (X) Do() {}", "type string = int; func client(x X){x.Do()}"},
		{"type X[T any] int; func (X[string]) Do() {}", "func client(x X[int]){x.Do()}"},
		{"type X int; func (X) Do[string any]() {}", "func client(x X){x.Do[int]()}"},
		{"type X int; func (X) Do() {}", "var f = X.Do; func client(x X){x.Do()}"},
		{"type X int; func (X) Do() {}; func client(x X){x.Do()}", ""},
		{"type X int; type Y int; func (X) Do() {}; func (Y) Do() {}", "func use(x X, y Y){x.Do(); y.Do()}"},
	} {
		if len(candidates(t, Source{"x.go": "package sample; " + pair[0], "c.go": "package sample; " + pair[1]})) != 0 {
			t.Errorf("accepted %v", pair)
		}
	}
}

func TestSizeLimits(t *testing.T) {
	for _, n := range [][3]int{{8, 16, 1}, {9, 0, 0}, {1, 24, 0}} {
		src := Source{
			"x.go": "package sample; type X int; func (X) Do() {}",
			"c.go": `package sample; func use(x X, y interface{Do()}) {` + strings.Repeat("x.Do();", n[0]) + strings.Repeat("y.Do();", n[1]) + "}",
		}
		if len(candidates(t, src)) != n[2] {
			t.Errorf("bad panel for %v", n)
		}
	}
}

func TestEqualCountWrongSites(t *testing.T) {
	src := Source{
		"x.go": `package sample; type X int; func (X) Do(...any) {}`,
		"c.go": `package sample; func use(x X, y interface{Do(...any)}) { x.Do(); x.Do("old"); y.Do() }`,
	}
	task := candidates(t, src)[0]
	edits, args := []int{0, 2}, []string{"use", "use"}
	if !eligible(task, src) || !compilePatch(task, src, edits, args).Pass || check(task, src, edits, args).Pass {
		t.Fatal("type-correct substitution must fail the exact-set check")
	}
}

func TestControls(t *testing.T) {
	for _, pair := range [][2]string{
		{"()", "func client(x X){x.Do()}; var _ interface { Do() } = X(1)"}, // reference breaks interface
		{"(...any)", `func client(x X){x.Do("already a string")}`},          // declaration alone compiles
	} {
		src := Source{"x.go": "package sample; type X int; func (X) Do" + pair[0] + " {}", "c.go": "package sample; " + pair[1]}
		if eligible(candidates(t, src)[0], src) {
			t.Errorf("accepted %v", pair)
		}
	}
}

func TestRouteGrade(t *testing.T) {
	src := Source{"a.go": "package sample; type X int;func(X) Log(){}", "b.go": "package sample;func g(x X){ x.Log(); x.Log() }"}
	panel, c := analyze("sample", src, true)
	if !c.Pass || len(panel) != 1 {
		t.Fatal(c)
	}
	task := panel[0]
	args := []string{"INFO:net", "INFO:net"}
	if !grade(task, src, task.Hits, args, true).Pass || check(task, src, task.Hits, args).Pass {
		t.Fatal("mode")
	}
	if strings.Count(patched(task, src, task.Hits, args)["b.go"], `x.Log("INFO:net")`) != 2 {
		t.Fatal("wrong patch")
	}
	for _, bad := range [][]string{{"INFO:net", "WARN:net"}, {"hello", "hello"}, {"g", "g"}, nil} {
		if grade(task, src, task.Hits, bad, true).Pass {
			t.Fatal(bad)
		}
	}
}
