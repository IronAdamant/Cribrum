# One check on Piston, Motor's CI: the tests and the receipt checker,
# on Rust 1.83.0 as pinned in rust-toolchain.toml.

task(
    name = "test",
    image = image("rust:1.83.0-bookworm"),
    cpu = 4,
    caches = {"/workspace/target": "target_test"},
    steps = [
        sh("cargo test --locked", name = "cargo test"),
        sh(
            "cargo run --locked -- receipt check fixtures/receipt.v1.example.json",
            name = "receipt check",
        ),
    ],
    timeout = "20m",
)
