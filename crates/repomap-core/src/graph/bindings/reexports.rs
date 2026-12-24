//! Follow only explicit ES module forwarding paths, without adding transitive
//! import edges. Competing wildcard exports must agree on the same origin.
use super::Imports;
use crate::{lang::Lang, parse::ExportFact};

type Module<'a> = (Option<Lang>, &'a [ExportFact], &'a Imports);

type Target<'a> = (&'a str, &'a [u32]);

pub(in crate::graph) fn resolve_reexport<'a>(lookup: &impl Fn(usize) -> Option<Module<'a>>, files: &'a [u32], name: &'a str) -> Target<'a> {
    let [id] = files else { return (name, files) };
    if lookup(*id as usize).is_none_or(|(_, exports, _)| exports.is_empty()) {
        return (name, files);
    }
    // The budget bounds both recursion and total work on cycles and broad
    // wildcard graphs. Never commit a partial result if it runs out.
    match follow(lookup, files, name, &mut 64) {
        Ok(Some(target)) => target,
        Ok(None) => (name, files),
        Err(()) => (name, &[]),
    }
}

fn follow<'a>(
    lookup: &impl Fn(usize) -> Option<Module<'a>>,
    files: &'a [u32],
    name: &'a str,
    budget: &mut u8,
) -> Result<Option<Target<'a>>, ()> {
    *budget = budget.checked_sub(1).ok_or(())?;
    let [id] = files else { return Ok(None) };
    let Some((lang, exports, module)) = lookup(*id as usize) else { return Ok(None) };
    let pos = exports.partition_point(|e| e.name.as_ref() < name);
    if let Some(entry) = exports.get(pos).filter(|e| e.name.as_ref() == name) {
        if exports.get(pos + 1).is_some_and(|e| e.name.as_ref() == name) {
            return Err(());
        }
        let original = entry.original.as_deref().unwrap_or(name);
        let Some(slot) = entry.import else { return Ok(Some((original, files))) };
        let next = module.files_for(slot);
        let result = follow(lookup, next, original, budget)?;
        if matches!(lang, Some(crate::lang::Lang::Python | crate::lang::Lang::Rust)) {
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
        if let Some(target) = follow(lookup, module.files_for(slot), name, budget)? {
            if found.is_some_and(|prev| prev != target) {
                return Err(());
            }
            found = Some(target);
        }
    }
    Ok(found)
}
