// Shared by `examples/build_scripts.rs` and `tests/scripts.rs` through
// `include!`: a hash of everything a compiled script is built from.

/// The scripts in `scripts/`, which `build_scripts` compiles.
pub const SCRIPTS: [&str; 3] = ["bouncer", "spinner", "test_script"];

/// FNV-1a over the WIT files and the script's sources, with line endings
/// normalized so that checkouts on Windows hash the same.
pub fn source_hash(crate_dir: &std::path::Path, script: &str) -> u64 {
    let mut files = vec![
        crate_dir.join("wit/tessaly.wit"),
        crate_dir.join("scripts/Cargo.toml"),
        crate_dir.join("scripts").join(script).join("Cargo.toml"),
    ];
    let src = crate_dir.join("scripts").join(script).join("src");
    let mut sources: Vec<_> = std::fs::read_dir(&src)
        .unwrap_or_else(|e| panic!("{}: {e}", src.display()))
        .map(|entry| entry.unwrap().path())
        .collect();
    sources.sort();
    files.extend(sources);
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for file in files {
        let text = std::fs::read_to_string(&file)
            .unwrap_or_else(|e| panic!("{}: {e}", file.display()))
            .replace("\r\n", "\n");
        for byte in text.bytes().chain([0]) {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    hash
}
