// Shared by `tools/build_scripts.rs` and the game's tests through
// `include!`: a hash of everything a compiled script is built from.

/// The scripts in `scripts/`, which `build_scripts` compiles.
pub const SCRIPTS: [&str; 1] = ["beacon"];

/// FNV-1a over the engine's WIT file and the script's sources, with line
/// endings normalized so that checkouts on Windows hash the same.
pub fn source_hash(demo_dir: &std::path::Path, script: &str) -> u64 {
    let mut files = vec![
        demo_dir.join("../../crates/tessaly_script/wit/tessaly.wit"),
        demo_dir.join("scripts/Cargo.toml"),
        demo_dir.join("scripts").join(script).join("Cargo.toml"),
    ];
    let src = demo_dir.join("scripts").join(script).join("src");
    let mut sources: Vec<_> = std::fs::read_dir(&src)
        .unwrap_or_else(|e| panic!("{}: {e}", src.display()))
        .map(|entry| entry.expect("a directory entry").path())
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
