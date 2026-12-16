use std::env;

fn git(args: &[&str]) -> Option<String> {
    let output = std::process::Command::new("git").args(args).output().ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

fn revision() -> Option<String> {
    println!("cargo:rerun-if-env-changed=KTK_BUILD_REVISION");
    if let Ok(hash) = env::var("KTK_BUILD_REVISION") {
        return Some(hash);
    }

    // HEAD changes on checkout, the branch ref changes on commit.
    let head = git(&["rev-parse", "--git-path", "HEAD"])?;
    println!("cargo:rerun-if-changed={head}");
    if let Some(branch) = git(&["symbolic-ref", "-q", "HEAD"])
        && let Some(path) = git(&["rev-parse", "--git-path", &branch])
    {
        println!("cargo:rerun-if-changed={path}");
    }
    git(&["rev-parse", "--short=7", "HEAD"])
}

fn main() {
    if let Some(hash) = revision() {
        println!("cargo:rustc-env=KTK_REVISION={hash}");
    }
}
