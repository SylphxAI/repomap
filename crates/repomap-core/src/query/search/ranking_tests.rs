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
