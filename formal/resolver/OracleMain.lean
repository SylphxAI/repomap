import ResolverSpec

-- Compact NDJSON: one flat array of Unicode scalar values. A zero terminates
-- each path (NUL is illegal in paths); each file path is followed by its ID.
def parse (line : String) : Option (String × Snapshot) := do
  let s := line.trimAscii.toString
  guard (s.startsWith "[" && s.endsWith "]")
  let ns ← (((s.drop 1).dropEnd 1).toString.splitOn ",").mapM String.toNat?
  let mut base : Option String := none
  let mut path := ""
  let mut needId := false
  let mut files := []
  for n in ns do
    if needId then
      files := (path, n) :: files
      path := ""
      needId := false
    else if n == 0 then
      if base.isNone then
        base := some path
        path := ""
      else needId := true
    else path := path.push (Char.ofNat n)
  guard (!needId && path.isEmpty)
  return (← base, files.reverse)

def main : IO Unit := do
  let input ← IO.getStdin
  let output ← IO.getStdout
  repeat
    let line ← input.getLine
    if line.isEmpty then break
    let some (base, files) := parse line | throw (IO.userError "invalid snapshot")
    output.putStrLn ((choose files (candidates base)).map toString |>.getD "null")
    output.flush
