//! Index methods by signature, then check every requirement against the
//! smallest posting list. Methods may be split across package files.
use super::*;

type Receiver<'a> = (&'a str, &'a str, &'a str);
type Method<'a> = (&'a str, &'a str);

pub(super) fn implementors(files: &[Unit], names: &Names<'_>, rows: &mut [Vec<usize>]) {
    let mut sets: HashMap<Receiver<'_>, HashSet<Method<'_>>> = HashMap::new();
    let mut by_method: HashMap<Method<'_>, Vec<Receiver<'_>>> = HashMap::new();
    for u in files {
        let Some(go) = &u.facts.go else { continue };
        let dir = parent_dir(&u.path);
        for (ty, method, sig) in &go.methods {
            let receiver = (dir, go.package.as_str(), ty.as_str());
            let key = (method.as_str(), sig.as_str());
            if sets.entry(receiver).or_default().insert(key) {
                by_method.entry(key).or_default().push(receiver);
            }
        }
    }
    for (i, u) in files.iter().enumerate() {
        let Some(go) = &u.facts.go else { continue };
        for (name, required) in &go.requirements {
            let Some(id) = names.get(File(i), TYPE, name, None).filter(|&id| id != MANY) else { continue };
            let keys = required.iter().map(|(n, s)| (n.as_str(), s.as_str()));
            let lists = keys.clone().map(|k| by_method.get(&k).map_or(&[][..], Vec::as_slice));
            let Some(shortest) = lists.min_by_key(|v| v.len()) else { continue };
            for &(dir, pkg, ty) in shortest {
                let same = dir == parent_dir(&u.path) && pkg == go.package;
                let methods = &sets[&(dir, pkg, ty)];
                if keys.clone().all(|k| (same || k.0.starts_with(char::is_uppercase)) && methods.contains(&k)) {
                    if let Some(target) = names.get(Package("go", dir), TYPE, ty, None).filter(|&x| x != MANY) {
                        rows[id].push(target);
                    }
                }
            }
        }
    }
}
