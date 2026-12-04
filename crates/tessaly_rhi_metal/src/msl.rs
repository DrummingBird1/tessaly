//! Facts the device reads from Metal Shading Language source.
//!
//! Slang writes each entry point as one line, such as
//! `[[kernel]] void cs_main(uint3 id [[thread_position_in_grid]], Push_0
//! constant* pc [[buffer(1)]], Bindless_default_0 constant* g_bindless
//! [[buffer(0)]])`. The device needs the buffer index of the push constants,
//! which is 0 in shaders without bindless resources and 1 otherwise, and,
//! for compute shaders, the threads per threadgroup, which
//! `tessaly-shaderc` records in a `// tessaly:threads` comment.

/// The comment that records a compute entry point's threadgroup size; it
/// matches `tessaly_shader::manifest::MSL_THREADS_PREFIX`.
const THREADS_PREFIX: &str = "// tessaly:threads ";

/// The parameters of `entry`'s signature, if the source defines it.
fn parameters<'a>(source: &'a str, entry: &str) -> Option<Vec<&'a str>> {
    let needle = format!(" {entry}(");
    let line = source
        .lines()
        .find(|line| line.starts_with("[[") && line.contains(&needle))?;
    let start = line.find(&needle)? + needle.len();
    let end = line.rfind(')')?;
    Some(line.get(start..end)?.split(", ").collect())
}

/// The value of an attribute such as `[[buffer(1)]]` in a parameter.
fn buffer_index(parameter: &str) -> Option<u32> {
    let start = parameter.find("[[buffer(")? + "[[buffer(".len();
    let rest = &parameter[start..];
    rest[..rest.find(')')?].parse().ok()
}

/// The buffer index at which `entry` reads its push constants, or `None`
/// if it has none.
pub(crate) fn push_constant_index(source: &str, entry: &str) -> Option<u32> {
    parameters(source, entry)?
        .into_iter()
        .filter(|parameter| parameter.contains(" constant* "))
        .filter(|parameter| !parameter.starts_with("Bindless"))
        .find_map(buffer_index)
}

/// The threads per threadgroup of compute entry point `entry`.
pub(crate) fn thread_group_size(source: &str, entry: &str) -> Option<[u32; 3]> {
    source
        .lines()
        .take_while(|line| line.starts_with("//"))
        .filter_map(|line| line.strip_prefix(THREADS_PREFIX))
        .find_map(|line| {
            let mut words = line.split_whitespace();
            if words.next()? != entry {
                return None;
            }
            let mut size = [1; 3];
            for slot in &mut size {
                *slot = words.next()?.parse().ok()?;
            }
            Some(size)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_push_constant_indices() {
        let pbr = include_str!("../../tessaly_render/shaders/msl/pbr.metal");
        assert_eq!(push_constant_index(pbr, "vs_main"), Some(1));
        assert_eq!(push_constant_index(pbr, "fs_main"), Some(1));
        // The triangle uses no bindless resources, so its push constants
        // come first.
        let triangle = include_str!("../../tessaly_render/shaders/msl/triangle.metal");
        assert_eq!(push_constant_index(triangle, "vs_main"), Some(0));
        assert_eq!(push_constant_index(triangle, "missing"), None);
    }

    #[test]
    fn reads_thread_group_sizes() {
        let culling = include_str!("../../tessaly_render/shaders/msl/light_culling.metal");
        assert_eq!(thread_group_size(culling, "cs_main"), Some([64, 1, 1]));
        let bc = include_str!("../../tessaly_render/shaders/msl/bc_encode.metal");
        assert_eq!(thread_group_size(bc, "cs_bc5"), Some([8, 8, 1]));
        assert_eq!(thread_group_size(bc, "cs_none"), None);
    }
}
