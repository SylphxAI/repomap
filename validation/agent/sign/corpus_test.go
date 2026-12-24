package main

import (
	"encoding/json"
	"strings"
	"testing"
)

func TestLiteral(t *testing.T) {
	for _, s := range []string{"X{Trace:true,Attempts:3}", " X { Attempts: 0b11, Trace:true, } ", "X{Trace: true, Attempts: 0x03}"} {
		if !validArgument("X", s) {
			t.Errorf("rejected %q", s)
		}
	}
	for _, s := range []string{
		"Y{Trace:true,Attempts:3}", "X{true,3}", "X{Trace:true}", "X{Trace:true,Trace:true}",
		"X{Trace:false,Attempts:3}", "X{Trace:true,Attempts:2}", "X{Trace:true,Attempts:three}",
		"X{Attempts:3,trace:true}", "X{Trace:true,Attempts:3,Extra:1}", "X{Trace:true,Attempts:1+2}",
		"X{Trace:evil(),Attempts:3}", "X{Trace:true,Attempts:3} //", "X{Trace:true,Attempts:3}; evil()",
		"X{Trace:true,Attempts:3}\n//line foo:1", "X{Trace:true,Attempts:3} " + strings.Repeat(" ", 512),
	} {
		if validArgument("X", s) {
			t.Errorf("accepted %q", s)
		}
	}
}

func candidates(t *testing.T, src Source) []Task {
	t.Helper()
	panel, c := analyze("sample", src, true)
	if !c.Pass {
		t.Fatalf("invalid fixture: %+v", c)
	}
	return panel
}

func TestExactSetAndControls(t *testing.T) {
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
	if len(panel) != 2 {
		t.Fatalf("got %d tasks", len(panel))
	}
	task := panel[0]
	if task.OptionType != "StorePutOptions" || len(task.Sites) != 4 || len(task.Hits) != 3 {
		t.Fatalf("%+v", task)
	}
	data, err := json.Marshal(task)
	if err != nil || strings.Contains(string(data), "Want") || strings.Contains(string(data), "Trace") || strings.Contains(string(data), "before") {
		t.Fatal("unexpected wire schema")
	}
	arg := "StorePutOptions{ Attempts: 0x3, Trace: true }"
	if c := check(task, src, arg, []int{2, 1, 0}); !c.Pass {
		t.Errorf("exact patch failed: %+v", c)
	}
	if compilePatch(task, src, arg, nil).Pass {
		t.Error("definition alone passed")
	}
	// The unrelated variadic method still compiles with an extra options argument.
	all := []int{0, 1, 2, 3}
	if !compilePatch(task, src, arg, all).Pass {
		t.Error("expected type-correct distractor")
	}
	for _, ids := range [][]int{nil, {1, 2}, all, {0, 1, 2, 2}, {-1}, {4}} {
		if check(task, src, arg, ids).Pass {
			t.Errorf("accepted %v", ids)
		}
	}
	if check(task, src, "StorePutOptions{Trace:false,Attempts:3}", task.Hits).Pass {
		t.Error("incorrect behavior passed")
	}
}

func TestSignatureForms(t *testing.T) {
	for _, pair := range [][2]string{
		{"()", "x.Do(); X.Do(x)"},
		{"(\n)", "x.Do(\n)"},
		{"(int, string)", `x.Do(1,"x")`},
		{"(n, m int)", "x.Do(1,2)"},
		{"(args ...int)", "x.Do(); x.Do([]int{1}...)"},
	} {
		src := Source{"x.go": "package sample; type X int; func (X) Do" + pair[0] + " {}", "other_test.go": "package sample; func use(x X){" + pair[1] + "}"}
		tasks := candidates(t, src)
		if len(tasks) != 1 || len(tasks[0].Sites) != len(tasks[0].Hits) {
			t.Fatalf("bad panel for %v", pair)
		}
		if c := check(tasks[0], src, "XDoOptions{Trace:true, Attempts:3}", tasks[0].Hits); !c.Pass {
			t.Errorf("%v: %+v", pair, c)
		}
	}
}

func TestExclusions(t *testing.T) {
	for _, extra := range []string{"type XDoOptions struct{}", "type int = string", "const true = false", "var f = X.Do", "func use(x X) {type XDoOptions struct{}; x.Do()}", "func use(x X) { const true = false; x.Do() }"} {
		src := Source{"x.go": "package sample; type X struct{}; func (X) Do() {}", "c.go": "package sample; func client(x X){x.Do()}; " + extra}
		if len(candidates(t, src)) != 0 {
			t.Errorf("accepted %q", extra)
		}
	}
}

func TestInterfaceBreakRejected(t *testing.T) {
	src := Source{"x.go": "package sample; type X int; func (X) Do() {}", "c.go": "package sample; func client(x X){x.Do()}; var _ interface { Do() } = X(1)"}
	task := candidates(t, src)[0]
	if c := check(task, src, "XDoOptions{Trace:true, Attempts:3}", task.Hits); c.Pass || c.File != "c.go" {
		t.Fatalf("expected type error: %+v", c)
	}
}

func TestTargetCollisions(t *testing.T) {
	for _, pair := range [][2]string{
		{"func (X) Do() {}\nfunc (X) do() {}", "x.do()"}, // same generated name
		{"func (X) Do() {}; func (Y) Do() {}", "y.Do()"}, // same wire key
	} {
		src := Source{
			"x.go":     "package sample; type X int; type Y int; " + pair[0],
			"calls.go": "package sample; func use(x X, y Y){ x.Do(); " + pair[1] + " }",
		}
		if len(candidates(t, src)) != 0 {
			t.Error("accepted duplicate target or options name")
		}
	}
}
