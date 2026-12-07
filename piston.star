# Checks for Piston, Motor's CI. They mirror ci/ubuntu.yml: Linux only,
# Rust 1.83.0 as pinned in rust-toolchain.toml.

RUST = image("rust:1.83.0-bookworm")

def rust_task(name, script):
    return task(
        name = name,
        image = RUST,
        cpu = 4,
        caches = {"/workspace/target": "target_" + name},
        steps = [
            sh("rustup component add rustfmt clippy", name = "components"),
            sh(script, name = name),
        ],
        timeout = "20m",
    )

fmt = rust_task("fmt", "cargo fmt --check")
clippy = rust_task("clippy", "cargo clippy --locked --all-targets -- -D warnings")
test = rust_task("test", "cargo test --locked")
build = rust_task("build", """
    cargo build --release --locked
    cargo run --locked -- receipt check fixtures/receipt.v1.example.json
""")

group(name = "check", needs = [fmt, clippy, test, build])
