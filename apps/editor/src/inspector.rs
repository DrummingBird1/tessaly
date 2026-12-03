//! Widgets that edit component values of any type.

use std::collections::HashMap;

use egui::{DragValue, Ui};
use tessaly_ecs::reflect::{EnumAt, Fields, PathStep, Value};
use tessaly_math::{EulerRot, Quat, Transform, Vec3};

/// The variants of the enums in a value, by path.
pub struct Enums(HashMap<Vec<PathStep>, &'static [&'static str]>);

impl Enums {
    /// Enums as [`SceneRegistry::enum_variants`] lists them.
    ///
    /// [`SceneRegistry::enum_variants`]: tessaly_ecs::SceneRegistry::enum_variants
    pub fn new(found: Vec<EnumAt>) -> Self {
        Self(found.into_iter().collect())
    }

    fn get(&self, path: &[PathStep]) -> Option<&'static [&'static str]> {
        self.0.get(path).copied()
    }
}

/// Shows `value` for editing. Returns whether the user changed it.
pub fn edit_value(ui: &mut Ui, value: &mut Value, enums: &Enums) -> bool {
    let mut path = Vec::new();
    edit(ui, value, enums, &mut path)
}

fn number_speed(value: f64) -> f64 {
    (value.abs() * 0.01).clamp(0.001, 1.0)
}

/// Whether a value is a short list of numbers, shown on one line.
fn is_vector(values: &[&Value]) -> bool {
    (2..=4).contains(&values.len()) && values.iter().all(|v| v.as_f64().is_some())
}

fn edit_number(ui: &mut Ui, value: &mut Value) -> bool {
    match value {
        Value::I64(v) => ui.add(DragValue::new(v)).changed(),
        Value::U64(v) => ui.add(DragValue::new(v)).changed(),
        Value::F32(v) => {
            let speed = number_speed(f64::from(*v));
            ui.add(DragValue::new(v).speed(speed).max_decimals(4))
                .changed()
        }
        Value::F64(v) => {
            let speed = number_speed(*v);
            ui.add(DragValue::new(v).speed(speed).max_decimals(6))
                .changed()
        }
        _ => false,
    }
}

fn edit(ui: &mut Ui, value: &mut Value, enums: &Enums, path: &mut Vec<PathStep>) -> bool {
    match value {
        Value::Default | Value::Unit => {
            ui.weak("()");
            false
        }
        Value::Bool(v) => ui.checkbox(v, "").changed(),
        Value::I64(_) | Value::U64(_) | Value::F32(_) | Value::F64(_) => edit_number(ui, value),
        Value::Char(c) => {
            let mut text = c.to_string();
            let changed = ui
                .add(egui::TextEdit::singleline(&mut text).desired_width(24.0))
                .changed();
            if changed && let Some(first) = text.chars().next() {
                *c = first;
            }
            changed
        }
        Value::String(s) => ui.text_edit_singleline(s).changed(),
        Value::Bytes(bytes) => {
            ui.weak(format!("{} bytes", bytes.len()));
            false
        }
        Value::Option(inner) => edit_option(ui, inner, enums, path),
        Value::Seq(items) => edit_list(ui, items, enums, path),
        Value::Map(entries) => {
            let mut changed = false;
            egui::Grid::new(ui.scope_id().with(("map", path.len())))
                .num_columns(2)
                .show(ui, |ui| {
                    for (index, (key, value)) in entries.iter_mut().enumerate() {
                        ui.label(describe(key));
                        path.push(PathStep::Index(index));
                        changed |= edit(ui, value, enums, path);
                        path.pop();
                        ui.end_row();
                    }
                });
            changed
        }
        Value::Struct { fields, .. } => edit_fields(ui, fields, enums, path),
        Value::Enum {
            variant, fields, ..
        } => {
            let mut changed = false;
            match enums.get(path) {
                Some(variants) => {
                    egui::ComboBox::from_id_salt(ui.scope_id().with(("enum", path.clone())))
                        .selected_text(variant.as_str())
                        .show_ui(ui, |ui| {
                            for &name in variants {
                                if ui.selectable_label(variant == name, name).clicked()
                                    && variant != name
                                {
                                    *variant = name.to_owned();
                                    // Filled with zeros when written back.
                                    *fields = Fields::Unit;
                                    changed = true;
                                }
                            }
                        });
                }
                None => {
                    ui.label(variant.as_str());
                }
            }
            if !changed && !matches!(fields, Fields::Unit) {
                changed |= edit_fields(ui, fields, enums, path);
            }
            changed
        }
    }
}

fn edit_option(
    ui: &mut Ui,
    inner: &mut Option<Box<Value>>,
    enums: &Enums,
    path: &mut Vec<PathStep>,
) -> bool {
    let mut some = inner.is_some();
    let mut changed = false;
    ui.horizontal(|ui| {
        if ui.checkbox(&mut some, "").changed() {
            *inner = some.then(|| Box::new(Value::Default));
            changed = true;
        }
        if let Some(value) = inner {
            path.push(PathStep::Some);
            changed |= edit(ui, value, enums, path);
            path.pop();
        }
    });
    changed
}

fn edit_list(ui: &mut Ui, items: &mut Vec<Value>, enums: &Enums, path: &mut Vec<PathStep>) -> bool {
    let mut changed = false;
    if is_vector(&items.iter().collect::<Vec<_>>()) {
        ui.horizontal(|ui| {
            for item in items.iter_mut() {
                changed |= edit_number(ui, item);
            }
        });
        return changed;
    }
    ui.vertical(|ui| {
        let mut remove = None;
        for (index, item) in items.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                ui.weak(format!("{index}"));
                path.push(PathStep::Index(index));
                changed |= edit(ui, item, enums, path);
                path.pop();
                if ui.small_button("-").on_hover_text("Remove").clicked() {
                    remove = Some(index);
                }
            });
        }
        if let Some(index) = remove {
            items.remove(index);
            changed = true;
        }
        if ui
            .small_button("+")
            .on_hover_text("Add an element")
            .clicked()
        {
            let item = items.last().cloned().unwrap_or(Value::Default);
            items.push(item);
            changed = true;
        }
    });
    changed
}

fn edit_fields(ui: &mut Ui, fields: &mut Fields, enums: &Enums, path: &mut Vec<PathStep>) -> bool {
    let mut changed = false;
    match fields {
        Fields::Unit => {}
        Fields::Newtype(value) => {
            path.push(PathStep::Index(0));
            changed = edit(ui, value, enums, path);
            path.pop();
        }
        Fields::Tuple(items) => {
            if is_vector(&items.iter().collect::<Vec<_>>()) {
                ui.horizontal(|ui| {
                    for item in items.iter_mut() {
                        changed |= edit_number(ui, item);
                    }
                });
            } else {
                for (index, item) in items.iter_mut().enumerate() {
                    path.push(PathStep::Index(index));
                    changed |= edit(ui, item, enums, path);
                    path.pop();
                }
            }
        }
        Fields::Named(named) => {
            let values: Vec<&Value> = named.iter().map(|(_, v)| v).collect();
            if is_vector(&values) {
                ui.horizontal(|ui| {
                    for (name, value) in named.iter_mut() {
                        ui.weak(name.as_str());
                        changed |= edit_number(ui, value);
                    }
                });
                return changed;
            }
            egui::Grid::new(ui.scope_id().with(("fields", path.clone())))
                .num_columns(2)
                .striped(false)
                .show(ui, |ui| {
                    for (name, value) in named.iter_mut() {
                        ui.label(name.as_str());
                        path.push(PathStep::Field(name.clone()));
                        changed |= edit(ui, value, enums, path);
                        path.pop();
                        ui.end_row();
                    }
                });
        }
    }
    changed
}

/// A short description of a value, for map keys.
fn describe(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::I64(v) => v.to_string(),
        Value::U64(v) => v.to_string(),
        Value::Bool(v) => v.to_string(),
        Value::Char(v) => v.to_string(),
        Value::Enum { variant, .. } => variant.clone(),
        other => format!("{other:?}"),
    }
}

/// Edits a transform with its rotation as angles in degrees. Returns
/// whether the user changed it.
pub fn edit_transform(ui: &mut Ui, transform: &mut Transform) -> bool {
    let mut changed = false;
    egui::Grid::new(ui.scope_id().with("transform"))
        .num_columns(2)
        .show(ui, |ui| {
            ui.label("Position");
            changed |= edit_vec3(ui, &mut transform.translation, 0.05);
            ui.end_row();

            ui.label("Rotation");
            let (y, x, z) = transform.rotation.to_euler(EulerRot::YXZ);
            // Adding zero turns -0 into 0, which reads better.
            let mut degrees = Vec3::new(x, y, z) * (180.0 / std::f32::consts::PI) + Vec3::ZERO;
            if edit_vec3(ui, &mut degrees, 1.0) {
                let radians = degrees * (std::f32::consts::PI / 180.0);
                transform.rotation =
                    Quat::from_euler(EulerRot::YXZ, radians.y, radians.x, radians.z);
                changed = true;
            }
            ui.end_row();

            ui.label("Scale");
            changed |= edit_vec3(ui, &mut transform.scale, 0.01);
            ui.end_row();
        });
    changed
}

fn edit_vec3(ui: &mut Ui, v: &mut Vec3, speed: f64) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        for (axis, value) in ["x", "y", "z"]
            .into_iter()
            .zip([&mut v.x, &mut v.y, &mut v.z])
        {
            changed |= ui
                .add(
                    DragValue::new(value)
                        .speed(speed)
                        .prefix(format!("{axis} "))
                        .max_decimals(3),
                )
                .changed();
        }
    });
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_number_lists_are_vectors() {
        let numbers = [Value::F32(1.0), Value::F32(2.0), Value::I64(3)];
        assert!(is_vector(&numbers.iter().collect::<Vec<_>>()));
        let mixed = [Value::F32(1.0), Value::Bool(true)];
        assert!(!is_vector(&mixed.iter().collect::<Vec<_>>()));
        let one = [Value::F32(1.0)];
        assert!(!is_vector(&one.iter().collect::<Vec<_>>()));
    }

    #[test]
    fn values_are_shown_without_panicking() {
        // Builds every widget once in a headless egui context.
        #[derive(serde::Serialize)]
        struct Everything {
            flag: bool,
            count: u32,
            name: String,
            maybe: Option<f32>,
            list: Vec<(u8, String)>,
            table: std::collections::BTreeMap<String, i32>,
            letter: char,
        }
        let mut value = tessaly_ecs::reflect::to_value(&Everything {
            flag: true,
            count: 3,
            name: "x".to_owned(),
            maybe: Some(1.0),
            list: vec![(1, "a".to_owned())],
            table: [("k".to_owned(), 1)].into(),
            letter: 'q',
        })
        .unwrap();
        let enums = Enums::new(Vec::new());
        let ctx = egui::Context::default();
        let mut transform = Transform::IDENTITY;
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            assert!(!edit_value(ui, &mut value, &enums));
            assert!(!edit_transform(ui, &mut transform));
        });
        output.textures_delta.clear();
    }
}
