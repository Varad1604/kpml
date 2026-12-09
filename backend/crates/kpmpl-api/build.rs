use chrono::{SecondsFormat, Utc};
use std::env;
use std::process::Command;

fn output(args: &[&str], root: &str) -> String {
    let result = Command::new("git")
        .args(args)
        .current_dir(root)
        .output()
        .expect("git is required to inject the KPMPL build identity");
    assert!(
        result.status.success(),
        "git could not determine the KPMPL build identity"
    );
    String::from_utf8(result.stdout)
        .expect("git returned a non-UTF-8 build identity")
        .trim()
        .to_owned()
}

fn main() {
    println!("cargo:rerun-if-env-changed=KPMPL_BUILD_SHA");
    println!("cargo:rerun-if-env-changed=KPMPL_BUILD_TIME");

    let manifest_dir = env!("CARGO_MANIFEST_DIR");
    let root = output(&["rev-parse", "--show-toplevel"], manifest_dir);
    let sha = env::var("KPMPL_BUILD_SHA")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| output(&["rev-parse", "--short=12", "HEAD"], &root));
    let built_at = env::var("KPMPL_BUILD_TIME")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true));

    let head_path = output(&["rev-parse", "--git-path", "HEAD"], &root);
    println!("cargo:rerun-if-changed={root}\\{head_path}");
    if let Ok(reference) = Command::new("git")
        .args(["symbolic-ref", "-q", "HEAD"])
        .current_dir(&root)
        .output()
    {
        if reference.status.success() {
            if let Ok(reference) = String::from_utf8(reference.stdout) {
                let path = output(&["rev-parse", "--git-path", reference.trim()], &root);
                println!("cargo:rerun-if-changed={root}\\{path}");
            }
        }
    }

    println!("cargo:rustc-env=KPMPL_BUILD_SHA={sha}");
    println!("cargo:rustc-env=KPMPL_BUILD_TIME={built_at}");
}
