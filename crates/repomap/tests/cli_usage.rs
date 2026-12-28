use std::process::Command;

#[test]
fn reject_ambiguous_cli_arguments_before_dispatch() {
    for args in [
        &["version", "--typo"][..],
        &["--version", "extra"],
        &["tools", "--jsno"],
        &["tools", "--json=maybe"],
        &["tools", "--json", "--json=false"],
        &["map", "-C", ".", "--root", "other"],
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_repomap")).args(args).output().unwrap();
        assert!(!output.status.success(), "{args:?}");
        assert!(output.stdout.is_empty());
    }
}
