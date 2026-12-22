import ResolverSpec

-- Check the exported theorem types independently of their proofs and axiom lists.
example : ∀ (f : Snapshot) (p : String) (ps : List String) (i : Nat),
    f.lookup p = some i → choose f (p :: ps) = some i := priority

example : ∀ (f : Snapshot) (ps : List String),
    choose f ps = none ↔ ∀ p ∈ ps, f.lookup p = none := miss

example : ∀ (f : Snapshot) (ps : List String) (i : Nat),
    choose f ps = some i → ∃ p ∈ ps, f.lookup p = some i := soundChoice
