use super::*;

#[test]
fn symbol_queries() {
    for q in ["parseConfig", "Sinatra::Base", "_private", "user_id", "Router", "a.b.c"] {
        assert!(looks_like_symbol(q), "{q}");
    }
    for q in ["session", "session handling", "how are routes registered", "", "a+b"] {
        assert!(!looks_like_symbol(q), "{q}");
    }
}

#[test]
fn file_names_that_answer_the_query() {
    let w = query_words("how are routes registered in the router");
    assert_eq!(w, vec!["routes", "registered", "router"]);
    // "session management" -> sessions.py (plural), and the folder counts.
    assert_eq!(path_match("src/flask/sessions.py", &query_words("session management")), 0.5);
    assert_eq!(path_match("pkg/router/table.go", &query_words("route table")), 1.0);
    assert_eq!(path_match("src/app.py", &query_words("session management")), 0.0);
}

#[test]
fn shared_and_independent_searches_match_serial_results() {
    let dir = tempfile::tempdir().unwrap();
    for i in 0..12 {
        let source = format!("def reserve_slot_{i}(token): return token\ndef cancel_slot_{i}(reservation): return reservation\n");
        std::fs::write(dir.path().join(format!("module_{i}.py")), source).unwrap();
    }
    let indexes: Vec<_> =
        (0..8).map(|_| Index::build(dir.path(), &crate::BuildOptions { use_cache: false, ..Default::default() }).unwrap()).collect();
    let search = |index: &Index, i: usize| {
        let query =
            if i.is_multiple_of(2) { format!("reserve_slot_{i}") } else { format!("cancel reservation token\nsee module_{i}.py:2") };
        let result = index.search(&query, &SearchOptions { snippet_lines: 0, ..Default::default() });
        assert!(result.hits.iter().any(|h| !h.matched.is_empty()));
        serde_json::to_value(result).unwrap()
    };
    for shared in [true, false] {
        let start = std::sync::Barrier::new(indexes.len());
        let cases: Vec<_> = indexes
            .iter()
            .enumerate()
            .map(|(i, index)| {
                let index = if shared { &indexes[0] } else { index };
                (index, search(index, i))
            })
            .collect();
        std::thread::scope(|scope| {
            for (i, (index, expected)) in cases.into_iter().enumerate() {
                let start = &start;
                scope.spawn(move || {
                    start.wait();
                    assert_eq!(search(index, i), expected);
                });
            }
        });
    }
}
