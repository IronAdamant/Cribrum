//! The crate stays std-only, matching Sigillum and Relatum.

fn section_is_empty(toml: &str, name: &str) -> bool {
    let header = format!("[{name}]");
    let Some(start) = toml.find(&header) else {
        return true;
    };
    let rest = &toml[start + header.len()..];
    let end = rest.find("\n[").unwrap_or(rest.len());
    rest[..end].lines().all(|line| {
        let line = line.trim();
        line.is_empty() || line.starts_with('#')
    })
}

#[test]
fn cargo_toml_has_no_crate_dependencies() {
    let toml = include_str!("../Cargo.toml");
    assert!(
        section_is_empty(toml, "dependencies"),
        "[dependencies] must stay empty"
    );
    assert!(
        section_is_empty(toml, "dev-dependencies"),
        "[dev-dependencies] must stay empty"
    );
    assert!(
        section_is_empty(toml, "build-dependencies"),
        "[build-dependencies] must stay empty"
    );
}
