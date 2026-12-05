//! Reflection data reported by the Slang compiler.

use serde_json::Value;

use crate::{Error, Result};

/// A shader stage.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Stage {
    /// Vertex shader.
    Vertex,
    /// Fragment (pixel) shader.
    Fragment,
    /// Compute shader.
    Compute,
    /// Any other stage, by its Slang name.
    Other(String),
}

impl Stage {
    fn from_slang(name: &str) -> Self {
        match name {
            "vertex" => Self::Vertex,
            "fragment" | "pixel" => Self::Fragment,
            "compute" => Self::Compute,
            other => Self::Other(other.to_owned()),
        }
    }
}

/// An entry point of a compiled module.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EntryPoint {
    /// Name of the entry point, as passed to pipeline creation.
    pub name: String,
    /// The stage it runs in.
    pub stage: Stage,
    /// Threads per workgroup of a compute shader, from `[numthreads]`.
    pub thread_group_size: Option<[u32; 3]>,
}

/// A descriptor binding used by a module.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Binding {
    /// Name of the shader parameter.
    pub name: String,
    /// Descriptor set (Slang "space").
    pub set: u32,
    /// Binding index within the set.
    pub binding: u32,
    /// Slang's description of the resource, such as `texture2D`,
    /// `samplerState` or `byteAddressBuffer`.
    pub kind: String,
    /// Whether the parameter is an array; unbounded (bindless) arrays have
    /// `array_len == Some(0)`.
    pub array_len: Option<u32>,
}

/// Reflection data of a compiled module.
#[derive(Clone, Debug)]
pub struct Reflection {
    /// The entry points, in source order.
    pub entry_points: Vec<EntryPoint>,
    /// Descriptor bindings.
    pub bindings: Vec<Binding>,
    /// Size in bytes of the push constants, if the module uses any.
    pub push_constant_size: Option<u32>,
    /// The full JSON that `slangc` produced, for data not exposed above.
    pub json: Value,
}

fn thread_group_size(entry: &Value) -> Option<[u32; 3]> {
    let size = entry.get("threadGroupSize")?.as_array()?;
    let mut out = [1; 3];
    for (slot, value) in out.iter_mut().zip(size) {
        *slot = as_u32(Some(value))?;
    }
    Some(out)
}

impl Reflection {
    /// Parses the output of `slangc -reflection-json`.
    pub fn from_json(text: &str) -> Result<Self> {
        let json: Value =
            serde_json::from_str(text).map_err(|err| Error::Reflection(err.to_string()))?;

        let entry_points = json
            .get("entryPoints")
            .and_then(Value::as_array)
            .map(|entries| {
                entries
                    .iter()
                    .filter_map(|entry| {
                        Some(EntryPoint {
                            name: entry.get("name")?.as_str()?.to_owned(),
                            stage: Stage::from_slang(entry.get("stage")?.as_str()?),
                            thread_group_size: thread_group_size(entry),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();

        let mut bindings = Vec::new();
        let mut push_constant_size = None;
        for parameter in json
            .get("parameters")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let name = parameter
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let Some(binding) = parameter.get("binding") else {
                continue;
            };
            let ty = parameter.get("type");
            match binding.get("kind").and_then(Value::as_str) {
                Some("descriptorTableSlot") => {
                    let index = as_u32(binding.get("index")).unwrap_or(0);
                    let set = as_u32(binding.get("space")).unwrap_or(0);
                    let (kind, array_len) = resource_kind(ty);
                    bindings.push(Binding {
                        name,
                        set,
                        binding: index,
                        kind,
                        array_len,
                    });
                }
                Some("pushConstantBuffer") => {
                    push_constant_size = ty
                        .and_then(|ty| ty.get("elementVarLayout"))
                        .and_then(|layout| layout.get("binding"))
                        .and_then(|binding| as_u32(binding.get("size")));
                }
                _ => {}
            }
        }

        Ok(Self {
            entry_points,
            bindings,
            push_constant_size,
            json,
        })
    }

    /// The entry point with `name`, if the module has one.
    pub fn entry_point(&self, name: &str) -> Option<&EntryPoint> {
        self.entry_points.iter().find(|entry| entry.name == name)
    }
}

fn as_u32(value: Option<&Value>) -> Option<u32> {
    value
        .and_then(Value::as_u64)
        .and_then(|v| u32::try_from(v).ok())
}

fn resource_kind(ty: Option<&Value>) -> (String, Option<u32>) {
    let Some(ty) = ty else {
        return (String::new(), None);
    };
    let (element, array_len) = if ty.get("kind").and_then(Value::as_str) == Some("array") {
        (
            ty.get("elementType").unwrap_or(ty),
            as_u32(ty.get("elementCount")),
        )
    } else {
        (ty, None)
    };
    let kind = element
        .get("baseShape")
        .or_else(|| element.get("kind"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    (kind, array_len)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"{
        "parameters": [
            {
                "name": "g_textures",
                "binding": {"kind": "descriptorTableSlot", "index": 0},
                "type": {"kind": "array", "elementCount": 0,
                         "elementType": {"kind": "resource", "baseShape": "texture2D"}}
            },
            {
                "name": "g_samplers",
                "binding": {"kind": "descriptorTableSlot", "index": 1, "space": 0},
                "type": {"kind": "array", "elementCount": 0,
                         "elementType": {"kind": "samplerState"}}
            },
            {
                "name": "pc",
                "binding": {"kind": "pushConstantBuffer", "index": 0},
                "type": {"kind": "constantBuffer",
                         "elementVarLayout": {"binding": {"kind": "uniform", "offset": 0, "size": 80}}}
            }
        ],
        "entryPoints": [
            {"name": "vs_main", "stage": "vertex"},
            {"name": "fs_main", "stage": "fragment"},
            {"name": "cs_main", "stage": "compute", "threadGroupSize": [8, 4, 1]}
        ]
    }"#;

    #[test]
    fn parses_slang_reflection() {
        let reflection = Reflection::from_json(SAMPLE).unwrap();
        assert_eq!(
            reflection.entry_points,
            vec![
                EntryPoint {
                    name: "vs_main".into(),
                    stage: Stage::Vertex,
                    thread_group_size: None,
                },
                EntryPoint {
                    name: "fs_main".into(),
                    stage: Stage::Fragment,
                    thread_group_size: None,
                },
                EntryPoint {
                    name: "cs_main".into(),
                    stage: Stage::Compute,
                    thread_group_size: Some([8, 4, 1]),
                },
            ]
        );
        assert_eq!(reflection.push_constant_size, Some(80));
        assert_eq!(reflection.bindings.len(), 2);
        assert_eq!(reflection.bindings[0].kind, "texture2D");
        assert_eq!(reflection.bindings[0].array_len, Some(0));
        assert_eq!(reflection.bindings[1].binding, 1);
        assert_eq!(reflection.bindings[1].kind, "samplerState");
        assert!(reflection.entry_point("fs_main").is_some());
    }

    #[test]
    fn rejects_invalid_json() {
        assert!(Reflection::from_json("not json").is_err());
    }
}
