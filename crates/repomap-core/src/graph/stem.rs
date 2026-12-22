pub(crate) fn strip_ext(path: &str) -> &str {
    let name_start = path.as_bytes().iter().rposition(|&b| b == b'/').map_or(0, |i| i + 1);
    match path.as_bytes()[name_start..].iter().position(|&b| b == b'.') {
        Some(i) => &path[..name_start + i],
        None => path,
    }
}
