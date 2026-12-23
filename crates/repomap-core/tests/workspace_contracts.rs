use repomap_core::query::{ContextOptions, Direction, ImpactOptions, MapOptions, SearchOptions, TraceOptions};
use repomap_core::workspace_graph::{join_roots, JoinOptions, WorkspaceGraph};
use std::path::{Path, PathBuf};

fn write(root: &Path, name: &str, content: &str) {
    let path = root.join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, content).unwrap();
}

fn join(roots: &[PathBuf]) -> WorkspaceGraph {
    join_roots(roots, &JoinOptions { no_cache: true, ..JoinOptions::default() }).unwrap()
}

const TRACE: TraceOptions = TraceOptions { direction: Direction::Callees, depth: 3 };

#[test]
fn proto_imports_and_generated_go_packages_follow_exact_file_sets() {
    let tmp = tempfile::tempdir().unwrap();
    let roots = ["api", "events", "worker"].map(|n| tmp.path().join(n));
    write(&roots[0], "orders/v1/base.proto", "syntax = \"proto3\"; message BaseContract {}");
    write(&roots[0], "orders/v1/other.proto", "message Other {}");
    write(&roots[0], "shared/key.proto", "message Key {}");
    write(
        &roots[1],
        "event.proto",
        r#"
            syntax = "proto3";
            import public /* newline */
            "orders/v1/base.proto";
            import weak 'shared/key.proto';
            option go_package = "company.test/api/gen/events;events";
            message Placed {}
        "#,
    );
    write(&roots[1], "status.proto", r#"option go_package = "company.test/api/gen/events"; message Status {}"#);
    write(&roots[1], "unrelated.proto", "message Unrelated {}");
    write(&roots[2], "worker.go", "package worker\nimport pb \"company.test/api/gen/events\"\nfunc New() *pb.Placed { return nil }\n");
    let g = join(&roots);
    let trace = g.trace("worker:worker.go", Some("api:orders/v1/base.proto"), &TRACE).unwrap();
    assert_eq!(trace.hops.len(), 2, "{trace:?}");
    assert_eq!(trace.hops[0].via, "cross-repo go_package");
    assert_eq!(trace.hops[0].to, "events:event.proto");
    assert_eq!(trace.hops[1].via, "cross-repo proto import");
    assert!(g.trace("worker:worker.go", Some("events:status.proto"), &TRACE).unwrap().found);
    assert!(g.trace("events:event.proto", Some("api:shared/key.proto"), &TRACE).unwrap().found);
    for target in ["api:orders/v1/other.proto", "events:unrelated.proto"] {
        assert!(!g.trace("worker:worker.go", Some(target), &TRACE).unwrap().found);
        assert!(g.impact(&[target.into()], &ImpactOptions::default()).unwrap().repos.is_empty());
    }

    let target = "api:orders/v1/base.proto";
    let impact = g.impact(&[target.into()], &ImpactOptions::default()).unwrap();
    assert_eq!(impact.repos["events"].direct[0].via, "proto:orders/v1/base.proto");
    assert_eq!(impact.repos["worker"].direct[0].hop, 2);
    let context = g.context(target, &ContextOptions::default()).unwrap();
    assert_eq!(context.found_in[0].used_by, ["events:event.proto"]);
    let hits = g.search("BaseContract", &SearchOptions::default()).hits;
    assert!(hits.iter().any(|h| h.hit.file == "orders/v1/base.proto" && h.used_by == ["events"]));
    let map = g.map(&MapOptions { focus: None, limit: 10 }, None);
    assert!(map.links.iter().any(|l| l.package == "proto:go:company.test/api/gen/events" && l.files == 1));
}

#[test]
fn ambiguous_ownership_is_not_order_dependent_and_refresh_rejoins() {
    let tmp = tempfile::tempdir().unwrap();
    let roots = ["one", "two", "app"].map(|n| tmp.path().join(n));
    for root in &roots[..2] {
        write(root, "api/data.proto", r#"option go_package = "company.test/api/gen"; message Data {}"#);
    }
    write(&roots[2], "request.proto", "import \"api/data.proto\";");
    write(&roots[2], "app.go", "package app\nimport \"company.test/api/gen\"\n");
    let mut g = join(&roots);
    assert!(g.edges.is_empty());
    assert!(join(&[roots[1].clone(), roots[0].clone(), roots[2].clone()]).edges.is_empty());

    std::fs::remove_file(roots[1].join("api/data.proto")).unwrap();
    write(&roots[1], "placeholder.proto", "message Placeholder {}");
    assert_eq!(g.refresh().unwrap(), 1);
    assert_eq!(g.edges.len(), 2);
    assert_eq!(g.refresh().unwrap(), 0);
    write(&roots[0], "api/data.proto", "message Data {}");
    assert_eq!(g.refresh().unwrap(), 1);
    assert_eq!(g.edges.len(), 1);
    assert_eq!(g.packages[g.edges[0].package].key, "api/data.proto");
}

#[test]
fn comments_options_partial_paths_and_escaped_strings_are_not_imports() {
    let tmp = tempfile::tempdir().unwrap();
    let roots = ["api", "app"].map(|n| tmp.path().join(n));
    write(&roots[0], "v1/foo.proto", "message Foo {}");
    write(
        &roots[1],
        "request.proto",
        r#"
            // import "v1/foo.proto";
            /* import 'v1/foo.proto'; */
            option java_package = "x;\" import 'v1/foo.proto';";
            message Bar { option (example) = { message: "import 'v1/foo.proto';" }; }
            import "foo.proto"; import "../v1/foo.proto";
            import "/v1/foo.proto"; import "v1\x2ffoo.proto";
        "#,
    );
    assert!(join(&roots).edges.is_empty());
}
