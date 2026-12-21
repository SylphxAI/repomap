import Std

-- A snapshot lists only eligible (code) paths and their original file IDs.
abbrev Snapshot := List (String × Nat)

def candidates (base : String) : List String :=
  let direct := ["", ".ts", ".tsx", ".js", ".jsx", ".mjs", ".cjs", ".mts", ".d.ts"].map (base ++ ·)
  let esm := if base.endsWith ".js" then
      let stem := (base.dropEnd 3).toString
      [stem ++ ".ts", stem ++ ".tsx"]
    else if base.endsWith ".jsx" then [(base.dropEnd 4).toString ++ ".tsx"]
    else if base.endsWith ".mjs" then [(base.dropEnd 4).toString ++ ".mts"]
    else []
  let dir := if base.isEmpty then "" else base ++ "/"
  direct ++ esm ++ ["index.ts", "index.tsx", "index.js", "index.jsx", "index.mjs"].map (dir ++ ·)

def choose (files : Snapshot) : List String → Option Nat
  | [] => none
  | p :: ps => match files.lookup p with
    | some i => some i
    | none => choose files ps

theorem priority (f : Snapshot) (p : String) (ps : List String) (i : Nat)
    (hit : f.lookup p = some i) : choose f (p :: ps) = some i := by
  simp [choose, hit]

theorem miss (f : Snapshot) (ps : List String) :
    choose f ps = none ↔ ∀ p ∈ ps, f.lookup p = none := by
  induction ps with
  | nil => simp [choose]
  | cons p ps ih =>
    simp only [List.forall_mem_cons]
    cases h : f.lookup p <;> simp [choose, h, ih]

theorem soundChoice (f : Snapshot) (ps : List String) (i : Nat)
    (h : choose f ps = some i) : ∃ p ∈ ps, f.lookup p = some i := by
  induction ps with
  | nil => simp [choose] at h
  | cons p ps ih =>
    cases e : f.lookup p with
    | none =>
      obtain ⟨q, mem, hit⟩ := ih (by simpa [choose, e] using h)
      exact ⟨q, by simp [mem], hit⟩
    | some j =>
      exact ⟨p, by simp, by simpa [choose, e] using h⟩

#print axioms priority
#print axioms miss
#print axioms soundChoice
