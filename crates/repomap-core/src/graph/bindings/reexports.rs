//! Follow only explicit ES module forwarding paths, without adding transitive
//! import edges. Competing wildcard exports must agree on the same origin.
use super::{FileFacts, Imports};

type Target<'a> = (&'a str, &'a [u32]);

pub(in crate::graph) fn resolve_reexport<'a>(
    facts: &'a [&FileFacts],
    imports: &'a [Imports],
    files: &'a [u32],
    name: &'a str,
) -> Target<'a> {
    let [id] = files else { return (name, files) };
    if facts[*id as usize].reexports.is_empty() {
        return (name, files);
    }
    // The budget bounds both recursion and total work on cycles and broad
    // wildcard graphs. Never commit a partial result if it runs out.
    match follow(facts, imports, files, name, &mut 64) {
        Ok(Some(target)) => target,
        Ok(None) => (name, files),
        Err(()) => (name, &[]),
    }
}

fn follow<'a>(
    facts: &'a [&FileFacts],
    imports: &'a [Imports],
    files: &'a [u32],
    name: &'a str,
    budget: &mut u8,
) -> Result<Option<Target<'a>>, ()> {
    *budget = budget.checked_sub(1).ok_or(())?;
    let [id] = files else { return Ok(None) };
    let exports = &facts[*id as usize].reexports;
    let module = &imports[*id as usize];
    let pos = exports.partition_point(|e| e.name.as_ref() < name);
    if let Some(entry) = exports.get(pos).filter(|e| e.name.as_ref() == name) {
        if exports.get(pos + 1).is_some_and(|e| e.name.as_ref() == name) {
            return Err(());
        }
        let original = entry.original.as_deref().unwrap_or(name);
        let Some(slot) = entry.import else { return Ok(Some((original, files))) };
        let next = module.files_for(slot);
        let result = follow(facts, imports, next, original, budget)?;
        if matches!(facts[*id as usize].lang, Some(crate::lang::Lang::Python | crate::lang::Lang::Rust)) {
            return Ok(result.or(Some((original, next))));
        }
        return Ok(result);
    }
    if name == "default" {
        return Ok(None);
    }
    let mut found = None;
    let stars = exports.partition_point(|e| e.name.as_ref() < "*");
    for entry in exports[stars..].iter().take_while(|e| e.name.as_ref() == "*") {
        let Some(slot) = entry.import else { continue };
        if let Some(target) = follow(facts, imports, module.files_for(slot), name, budget)? {
            if found.is_some_and(|prev| prev != target) {
                return Err(());
            }
            found = Some(target);
        }
    }
    Ok(found)
}
