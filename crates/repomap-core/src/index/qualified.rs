use super::Symbol;

impl Symbol {
    pub fn qualified(&self) -> String {
        match &self.owner {
            Some(o) => format!("{o}.{}", self.name),
            None => self.name.clone(),
        }
    }
}

impl Symbol {
    pub(crate) fn from_fact(s: crate::parse::SymbolFact, file: u32, base: u32) -> Self {
        Symbol {
            arity: s.arity,
            bytes: s.bytes,
            name: s.name,
            kind: s.kind,
            file,
            start: s.start,
            end: s.end,
            owner: s.owner,
            parent: s.parent.map(|p| p + base),
            signature: s.signature,
        }
    }
}
