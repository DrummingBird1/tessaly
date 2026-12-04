//! Reading a DXIL container's input signature.
//!
//! The RHI describes vertex attributes by location, as Vulkan does, while
//! Direct3D 12 matches them to shader inputs by semantic name and index.
//! Slang numbers a vertex shader's inputs in declaration order for both
//! targets, so the `n`-th input of the signature (by register, leaving out
//! system values such as `SV_VertexID`) is location `n`. An input whose
//! location differs from its position, set with `[[vk::location(n)]]`,
//! must have the semantic `LOCATIONn`.

/// One element of an input signature.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SignatureElement {
    pub name: String,
    pub index: u32,
    pub register: u32,
}

fn u32_at(bytes: &[u8], offset: usize) -> Option<u32> {
    let slice = bytes.get(offset..offset + 4)?;
    Some(u32::from_le_bytes(slice.try_into().ok()?))
}

fn c_string_at(bytes: &[u8], offset: usize) -> Option<String> {
    let rest = bytes.get(offset..)?;
    let end = rest.iter().position(|&byte| byte == 0)?;
    Some(String::from_utf8_lossy(&rest[..end]).into_owned())
}

/// The user-defined inputs of a DXIL container's input signature, ordered
/// by register. `None` if the container is malformed or has no signature.
pub(crate) fn input_signature(container: &[u8]) -> Option<Vec<SignatureElement>> {
    if container.get(..4)? != b"DXBC" {
        return None;
    }
    // Header: magic, 16-byte digest, version (2 x u16), total size, part
    // count, then one offset per part.
    let part_count = u32_at(container, 28)? as usize;
    for i in 0..part_count {
        let offset = u32_at(container, 32 + 4 * i)? as usize;
        let fourcc = container.get(offset..offset + 4)?;
        let size = u32_at(container, offset + 4)? as usize;
        let data = container.get(offset + 8..offset + 8 + size)?;
        let element_size = match fourcc {
            b"ISG1" => 32,
            b"ISGN" => 24,
            _ => continue,
        };
        let count = u32_at(data, 0)? as usize;
        let first = u32_at(data, 4)? as usize;
        let mut elements = Vec::with_capacity(count);
        for e in 0..count {
            let base = first + e * element_size;
            // ISG1 starts each element with a stream index.
            let base = if element_size == 32 { base + 4 } else { base };
            let name_offset = u32_at(data, base)? as usize;
            let index = u32_at(data, base + 4)?;
            let system_value = u32_at(data, base + 8)?;
            let register = u32_at(data, base + 16)?;
            if system_value != 0 {
                continue;
            }
            elements.push(SignatureElement {
                name: c_string_at(data, name_offset)?,
                index,
                register,
            });
        }
        elements.sort_by_key(|element| element.register);
        return Some(elements);
    }
    None
}

/// The input of `signature` that location `location` feeds.
pub(crate) fn input_for_location(
    signature: &[SignatureElement],
    location: u32,
) -> Option<&SignatureElement> {
    signature
        .iter()
        .find(|element| element.name.eq_ignore_ascii_case("LOCATION") && element.index == location)
        .or_else(|| signature.get(location as usize))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_vertex_inputs_of_compiled_shaders() {
        let pbr = include_bytes!("../../tessaly_render/shaders/dxil/pbr.vs_main.dxil");
        let names: Vec<_> = input_signature(pbr)
            .unwrap()
            .into_iter()
            .map(|element| (element.name, element.index))
            .collect();
        assert_eq!(
            names,
            [
                ("POSITION".to_owned(), 0),
                ("NORMAL".to_owned(), 0),
                ("TANGENT".to_owned(), 0),
                ("TEXCOORD".to_owned(), 0),
            ]
        );
        // The full-screen triangle reads only SV_VertexID, a system value.
        let tonemap = include_bytes!("../../tessaly_render/shaders/dxil/tonemap.vs_main.dxil");
        assert_eq!(input_signature(tonemap), Some(Vec::new()));
        assert_eq!(input_signature(b"not dxil"), None);

        // The shadow pass reads location 0 and location 3.
        let shadow = include_bytes!("../../tessaly_render/shaders/dxil/shadow.vs_main.dxil");
        let shadow = input_signature(shadow).unwrap();
        assert_eq!(input_for_location(&shadow, 0).unwrap().name, "POSITION");
        let uv = input_for_location(&shadow, 3).unwrap();
        assert_eq!((uv.name.as_str(), uv.index), ("LOCATION", 3));
    }
}
