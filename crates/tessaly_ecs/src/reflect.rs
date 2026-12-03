//! A generic form of serializable values, for tools such as the editor's
//! inspector.
//!
//! [`to_value`] turns anything that implements `Serialize` into a [`Value`]
//! tree, and [`from_value`] turns a tree back into a typed value. Unlike
//! `ron::Value` or JSON values, a [`Value`] keeps the names of structs, enum
//! variants and fields, so enums round-trip and a tool can show them.
//!
//! [`Value::Default`] stands for "the zero value of whatever type is
//! expected here": `false`, `0`, an empty string or list, `None`, the first
//! enum variant, and structs with every field zero. A struct that lacks
//! fields is completed the same way. That lets a tool switch an enum to
//! another variant without knowing that variant's fields:
//!
//! ```
//! use serde::{Deserialize, Serialize};
//! use tessaly_ecs::reflect::{Fields, Value, from_value, to_value};
//!
//! #[derive(Debug, PartialEq, Serialize, Deserialize)]
//! enum Shape {
//!     Sphere { radius: f32 },
//!     Box { width: f32, height: f32 },
//! }
//!
//! let mut value = to_value(&Shape::Sphere { radius: 2.0 }).unwrap();
//! if let Value::Enum { variant, fields, .. } = &mut value {
//!     *variant = "Box".to_owned();
//!     *fields = Fields::Unit; // Filled with zeros.
//! }
//! let shape: Shape = from_value(&value).unwrap();
//! assert_eq!(shape, Shape::Box { width: 0.0, height: 0.0 });
//! ```

use std::cell::RefCell;
use std::fmt;

use serde::de::{
    self, DeserializeOwned, DeserializeSeed, EnumAccess, IntoDeserializer, MapAccess, SeqAccess,
    VariantAccess, Visitor,
};
use serde::ser::{self, Serialize};

/// A value in a form that keeps its structure and names.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    /// The zero value of the type that is read from it; see the
    /// [module documentation](self).
    Default,
    /// `()`.
    Unit,
    /// A boolean.
    Bool(bool),
    /// A signed integer.
    I64(i64),
    /// An unsigned integer.
    U64(u64),
    /// A single-precision number.
    F32(f32),
    /// A double-precision number.
    F64(f64),
    /// A character.
    Char(char),
    /// A string.
    String(String),
    /// Bytes.
    Bytes(Vec<u8>),
    /// An `Option`.
    Option(Option<Box<Value>>),
    /// A sequence or a tuple.
    Seq(Vec<Value>),
    /// A map, as key and value pairs in order.
    Map(Vec<(Value, Value)>),
    /// A struct.
    Struct {
        /// The struct's name.
        name: String,
        /// Its fields.
        fields: Fields,
    },
    /// An enum variant.
    Enum {
        /// The enum's name.
        name: String,
        /// The variant's name.
        variant: String,
        /// The variant's fields.
        fields: Fields,
    },
}

/// The fields of a struct or an enum variant.
#[derive(Clone, Debug, PartialEq)]
pub enum Fields {
    /// No fields (`struct A;`, `Variant`). When a reader expects fields,
    /// they are filled with [`Value::Default`].
    Unit,
    /// One unnamed field (`struct A(T);`).
    Newtype(Box<Value>),
    /// Unnamed fields (`struct A(T, U);`).
    Tuple(Vec<Value>),
    /// Named fields, in declaration order.
    Named(Vec<(String, Value)>),
}

impl Value {
    /// The field `name` of a struct or enum variant with named fields.
    pub fn field(&self, name: &str) -> Option<&Value> {
        match self {
            Value::Struct {
                fields: Fields::Named(fields),
                ..
            }
            | Value::Enum {
                fields: Fields::Named(fields),
                ..
            } => fields.iter().find(|(n, _)| n == name).map(|(_, v)| v),
            _ => None,
        }
    }

    /// The number, if this is one, as `f64`.
    pub fn as_f64(&self) -> Option<f64> {
        match *self {
            Value::I64(v) => Some(v as f64),
            Value::U64(v) => Some(v as f64),
            Value::F32(v) => Some(f64::from(v)),
            Value::F64(v) => Some(v),
            _ => None,
        }
    }
}

/// Why a value could not be converted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReflectError(String);

impl fmt::Display for ReflectError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl ReflectError {
    pub(crate) fn new(message: String) -> Self {
        Self(message)
    }
}

impl std::error::Error for ReflectError {}

impl ser::Error for ReflectError {
    fn custom<T: fmt::Display>(msg: T) -> Self {
        Self(msg.to_string())
    }
}

impl de::Error for ReflectError {
    fn custom<T: fmt::Display>(msg: T) -> Self {
        Self(msg.to_string())
    }
}

/// Converts a serializable value to a [`Value`].
pub fn to_value<T: Serialize + ?Sized>(value: &T) -> Result<Value, ReflectError> {
    value.serialize(ValueSerializer)
}

/// Reads a typed value from a [`Value`].
pub fn from_value<T: DeserializeOwned>(value: &Value) -> Result<T, ReflectError> {
    T::deserialize(Owned::new(value, None, Vec::new()))
}

/// Reads a typed value through any `serde` seed, such as an erased one.
pub fn from_value_seed<'de, S: DeserializeSeed<'de>>(
    value: &Value,
    seed: S,
) -> Result<S::Value, ReflectError> {
    seed.deserialize(Owned::new(value, None, Vec::new()))
}

/// A deserializer reading from `value`, recording enums in `found`.
pub(crate) fn deserializer<'v, 'f>(
    value: &'v Value,
    found: Option<&'f RefCell<Vec<EnumAt>>>,
) -> impl for<'de> de::Deserializer<'de, Error = ReflectError> + use<'v, 'f> {
    Owned::new(value, found, Vec::new())
}

/// A step from a value to one inside it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum PathStep {
    /// A named field.
    Field(String),
    /// An element of a sequence or an unnamed field.
    Index(usize),
    /// The value inside `Some`.
    Some,
}

/// An enum inside a value: its path from the root and the names of all its
/// variants.
pub type EnumAt = (Vec<PathStep>, &'static [&'static str]);

/// The enums met while reading a value as `T`, each with its path from the
/// root and the names of all its variants. A tool uses this to offer the
/// other variants of an enum.
pub fn enum_variants<T: DeserializeOwned>(value: &Value) -> Result<Vec<EnumAt>, ReflectError> {
    let found = RefCell::new(Vec::new());
    T::deserialize(Owned::new(value, Some(&found), Vec::new()))?;
    Ok(found.into_inner())
}

/// Like [`enum_variants`], through any `serde` seed.
pub fn enum_variants_seed<'de, S: DeserializeSeed<'de>>(
    value: &Value,
    seed: S,
) -> Result<Vec<EnumAt>, ReflectError> {
    let found = RefCell::new(Vec::new());
    seed.deserialize(Owned::new(value, Some(&found), Vec::new()))?;
    Ok(found.into_inner())
}

// Serializing into a `Value`.

struct ValueSerializer;

/// Collects the elements of sequences, tuples and tuple-like structs.
struct SeqCollector {
    kind: SeqKind,
    items: Vec<Value>,
}

enum SeqKind {
    Seq,
    TupleStruct(&'static str),
    TupleVariant(&'static str, &'static str),
}

struct MapCollector {
    entries: Vec<(Value, Value)>,
    key: Option<Value>,
}

struct StructCollector {
    name: &'static str,
    variant: Option<&'static str>,
    fields: Vec<(String, Value)>,
}

impl ser::Serializer for ValueSerializer {
    type Ok = Value;
    type Error = ReflectError;
    type SerializeSeq = SeqCollector;
    type SerializeTuple = SeqCollector;
    type SerializeTupleStruct = SeqCollector;
    type SerializeTupleVariant = SeqCollector;
    type SerializeMap = MapCollector;
    type SerializeStruct = StructCollector;
    type SerializeStructVariant = StructCollector;

    fn serialize_bool(self, v: bool) -> Result<Value, ReflectError> {
        Ok(Value::Bool(v))
    }
    fn serialize_i8(self, v: i8) -> Result<Value, ReflectError> {
        Ok(Value::I64(v.into()))
    }
    fn serialize_i16(self, v: i16) -> Result<Value, ReflectError> {
        Ok(Value::I64(v.into()))
    }
    fn serialize_i32(self, v: i32) -> Result<Value, ReflectError> {
        Ok(Value::I64(v.into()))
    }
    fn serialize_i64(self, v: i64) -> Result<Value, ReflectError> {
        Ok(Value::I64(v))
    }
    fn serialize_i128(self, v: i128) -> Result<Value, ReflectError> {
        i64::try_from(v)
            .map(Value::I64)
            .map_err(|_| ReflectError(format!("{v} does not fit in 64 bits")))
    }
    fn serialize_u8(self, v: u8) -> Result<Value, ReflectError> {
        Ok(Value::U64(v.into()))
    }
    fn serialize_u16(self, v: u16) -> Result<Value, ReflectError> {
        Ok(Value::U64(v.into()))
    }
    fn serialize_u32(self, v: u32) -> Result<Value, ReflectError> {
        Ok(Value::U64(v.into()))
    }
    fn serialize_u64(self, v: u64) -> Result<Value, ReflectError> {
        Ok(Value::U64(v))
    }
    fn serialize_u128(self, v: u128) -> Result<Value, ReflectError> {
        u64::try_from(v)
            .map(Value::U64)
            .map_err(|_| ReflectError(format!("{v} does not fit in 64 bits")))
    }
    fn serialize_f32(self, v: f32) -> Result<Value, ReflectError> {
        Ok(Value::F32(v))
    }
    fn serialize_f64(self, v: f64) -> Result<Value, ReflectError> {
        Ok(Value::F64(v))
    }
    fn serialize_char(self, v: char) -> Result<Value, ReflectError> {
        Ok(Value::Char(v))
    }
    fn serialize_str(self, v: &str) -> Result<Value, ReflectError> {
        Ok(Value::String(v.to_owned()))
    }
    fn serialize_bytes(self, v: &[u8]) -> Result<Value, ReflectError> {
        Ok(Value::Bytes(v.to_vec()))
    }
    fn serialize_none(self) -> Result<Value, ReflectError> {
        Ok(Value::Option(None))
    }
    fn serialize_some<T: Serialize + ?Sized>(self, value: &T) -> Result<Value, ReflectError> {
        Ok(Value::Option(Some(Box::new(to_value(value)?))))
    }
    fn serialize_unit(self) -> Result<Value, ReflectError> {
        Ok(Value::Unit)
    }
    fn serialize_unit_struct(self, name: &'static str) -> Result<Value, ReflectError> {
        Ok(Value::Struct {
            name: name.to_owned(),
            fields: Fields::Unit,
        })
    }
    fn serialize_unit_variant(
        self,
        name: &'static str,
        _index: u32,
        variant: &'static str,
    ) -> Result<Value, ReflectError> {
        Ok(Value::Enum {
            name: name.to_owned(),
            variant: variant.to_owned(),
            fields: Fields::Unit,
        })
    }
    fn serialize_newtype_struct<T: Serialize + ?Sized>(
        self,
        name: &'static str,
        value: &T,
    ) -> Result<Value, ReflectError> {
        Ok(Value::Struct {
            name: name.to_owned(),
            fields: Fields::Newtype(Box::new(to_value(value)?)),
        })
    }
    fn serialize_newtype_variant<T: Serialize + ?Sized>(
        self,
        name: &'static str,
        _index: u32,
        variant: &'static str,
        value: &T,
    ) -> Result<Value, ReflectError> {
        Ok(Value::Enum {
            name: name.to_owned(),
            variant: variant.to_owned(),
            fields: Fields::Newtype(Box::new(to_value(value)?)),
        })
    }
    fn serialize_seq(self, len: Option<usize>) -> Result<SeqCollector, ReflectError> {
        Ok(SeqCollector {
            kind: SeqKind::Seq,
            items: Vec::with_capacity(len.unwrap_or(0)),
        })
    }
    fn serialize_tuple(self, len: usize) -> Result<SeqCollector, ReflectError> {
        self.serialize_seq(Some(len))
    }
    fn serialize_tuple_struct(
        self,
        name: &'static str,
        len: usize,
    ) -> Result<SeqCollector, ReflectError> {
        Ok(SeqCollector {
            kind: SeqKind::TupleStruct(name),
            items: Vec::with_capacity(len),
        })
    }
    fn serialize_tuple_variant(
        self,
        name: &'static str,
        _index: u32,
        variant: &'static str,
        len: usize,
    ) -> Result<SeqCollector, ReflectError> {
        Ok(SeqCollector {
            kind: SeqKind::TupleVariant(name, variant),
            items: Vec::with_capacity(len),
        })
    }
    fn serialize_map(self, _len: Option<usize>) -> Result<MapCollector, ReflectError> {
        Ok(MapCollector {
            entries: Vec::new(),
            key: None,
        })
    }
    fn serialize_struct(
        self,
        name: &'static str,
        len: usize,
    ) -> Result<StructCollector, ReflectError> {
        Ok(StructCollector {
            name,
            variant: None,
            fields: Vec::with_capacity(len),
        })
    }
    fn serialize_struct_variant(
        self,
        name: &'static str,
        _index: u32,
        variant: &'static str,
        len: usize,
    ) -> Result<StructCollector, ReflectError> {
        Ok(StructCollector {
            name,
            variant: Some(variant),
            fields: Vec::with_capacity(len),
        })
    }
}

impl SeqCollector {
    fn push<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), ReflectError> {
        self.items.push(to_value(value)?);
        Ok(())
    }

    fn finish(self) -> Value {
        match self.kind {
            SeqKind::Seq => Value::Seq(self.items),
            SeqKind::TupleStruct(name) => Value::Struct {
                name: name.to_owned(),
                fields: Fields::Tuple(self.items),
            },
            SeqKind::TupleVariant(name, variant) => Value::Enum {
                name: name.to_owned(),
                variant: variant.to_owned(),
                fields: Fields::Tuple(self.items),
            },
        }
    }
}

impl ser::SerializeSeq for SeqCollector {
    type Ok = Value;
    type Error = ReflectError;
    fn serialize_element<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), ReflectError> {
        self.push(value)
    }
    fn end(self) -> Result<Value, ReflectError> {
        Ok(self.finish())
    }
}

impl ser::SerializeTuple for SeqCollector {
    type Ok = Value;
    type Error = ReflectError;
    fn serialize_element<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), ReflectError> {
        self.push(value)
    }
    fn end(self) -> Result<Value, ReflectError> {
        Ok(self.finish())
    }
}

impl ser::SerializeTupleStruct for SeqCollector {
    type Ok = Value;
    type Error = ReflectError;
    fn serialize_field<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), ReflectError> {
        self.push(value)
    }
    fn end(self) -> Result<Value, ReflectError> {
        Ok(self.finish())
    }
}

impl ser::SerializeTupleVariant for SeqCollector {
    type Ok = Value;
    type Error = ReflectError;
    fn serialize_field<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), ReflectError> {
        self.push(value)
    }
    fn end(self) -> Result<Value, ReflectError> {
        Ok(self.finish())
    }
}

impl ser::SerializeMap for MapCollector {
    type Ok = Value;
    type Error = ReflectError;
    fn serialize_key<T: Serialize + ?Sized>(&mut self, key: &T) -> Result<(), ReflectError> {
        self.key = Some(to_value(key)?);
        Ok(())
    }
    fn serialize_value<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), ReflectError> {
        let key = self
            .key
            .take()
            .ok_or_else(|| ReflectError("a map value without a key".to_owned()))?;
        self.entries.push((key, to_value(value)?));
        Ok(())
    }
    fn end(self) -> Result<Value, ReflectError> {
        Ok(Value::Map(self.entries))
    }
}

impl StructCollector {
    fn finish(self) -> Value {
        let fields = Fields::Named(self.fields);
        match self.variant {
            None => Value::Struct {
                name: self.name.to_owned(),
                fields,
            },
            Some(variant) => Value::Enum {
                name: self.name.to_owned(),
                variant: variant.to_owned(),
                fields,
            },
        }
    }
}

impl ser::SerializeStruct for StructCollector {
    type Ok = Value;
    type Error = ReflectError;
    fn serialize_field<T: Serialize + ?Sized>(
        &mut self,
        key: &'static str,
        value: &T,
    ) -> Result<(), ReflectError> {
        self.fields.push((key.to_owned(), to_value(value)?));
        Ok(())
    }
    fn end(self) -> Result<Value, ReflectError> {
        Ok(self.finish())
    }
}

impl ser::SerializeStructVariant for StructCollector {
    type Ok = Value;
    type Error = ReflectError;
    fn serialize_field<T: Serialize + ?Sized>(
        &mut self,
        key: &'static str,
        value: &T,
    ) -> Result<(), ReflectError> {
        self.fields.push((key.to_owned(), to_value(value)?));
        Ok(())
    }
    fn end(self) -> Result<Value, ReflectError> {
        Ok(self.finish())
    }
}

// Deserializing from a `Value`.

type Found = RefCell<Vec<EnumAt>>;

static DEFAULT: Value = Value::Default;

/// Reads typed values from a [`Value`].
struct Owned<'v, 'f> {
    value: &'v Value,
    /// Where to record enums, for [`enum_variants`].
    found: Option<&'f Found>,
    /// Only kept when `found` is set.
    path: Vec<PathStep>,
}

impl<'v, 'f> Owned<'v, 'f> {
    fn new(value: &'v Value, found: Option<&'f Found>, path: Vec<PathStep>) -> Self {
        Self { value, found, path }
    }

    fn child(&self, value: &'v Value, step: PathStep) -> Owned<'v, 'f> {
        let path = if self.found.is_some() {
            let mut path = self.path.clone();
            path.push(step);
            path
        } else {
            Vec::new()
        };
        Owned {
            value,
            found: self.found,
            path,
        }
    }
}

fn unexpected(value: &Value) -> de::Unexpected<'_> {
    match value {
        Value::Default => de::Unexpected::Other("a default value"),
        Value::Unit => de::Unexpected::Unit,
        Value::Bool(v) => de::Unexpected::Bool(*v),
        Value::I64(v) => de::Unexpected::Signed(*v),
        Value::U64(v) => de::Unexpected::Unsigned(*v),
        Value::F32(v) => de::Unexpected::Float(f64::from(*v)),
        Value::F64(v) => de::Unexpected::Float(*v),
        Value::Char(v) => de::Unexpected::Char(*v),
        Value::String(v) => de::Unexpected::Str(v),
        Value::Bytes(v) => de::Unexpected::Bytes(v),
        Value::Option(_) => de::Unexpected::Option,
        Value::Seq(_) => de::Unexpected::Seq,
        Value::Map(_) => de::Unexpected::Map,
        Value::Struct { .. } => de::Unexpected::Other("a struct"),
        Value::Enum { .. } => de::Unexpected::Enum,
    }
}

impl<'de> de::Deserializer<'de> for Owned<'_, '_> {
    type Error = ReflectError;

    fn deserialize_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, ReflectError> {
        self.read_any(visitor)
    }

    fn deserialize_bool<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, ReflectError> {
        self.read_bool(visitor)
    }
    fn deserialize_i8<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, ReflectError> {
        self.read_i64(visitor)
    }
    fn deserialize_i16<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, ReflectError> {
        self.read_i64(visitor)
    }
    fn deserialize_i32<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, ReflectError> {
        self.read_i64(visitor)
    }
    fn deserialize_i64<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, ReflectError> {
        self.read_i64(visitor)
    }
    fn deserialize_u8<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, ReflectError> {
        self.read_u64(visitor)
    }
    fn deserialize_u16<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, ReflectError> {
        self.read_u64(visitor)
    }
    fn deserialize_u32<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, ReflectError> {
        self.read_u64(visitor)
    }
    fn deserialize_u64<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, ReflectError> {
        self.read_u64(visitor)
    }
    fn deserialize_f32<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, ReflectError> {
        self.read_f32(visitor)
    }
    fn deserialize_f64<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, ReflectError> {
        self.read_f64(visitor)
    }
    fn deserialize_char<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, ReflectError> {
        self.read_char(visitor)
    }
    fn deserialize_str<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, ReflectError> {
        self.read_string(visitor)
    }
    fn deserialize_string<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, ReflectError> {
        self.read_string(visitor)
    }
    fn deserialize_bytes<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, ReflectError> {
        self.read_byte_buf(visitor)
    }
    fn deserialize_byte_buf<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, ReflectError> {
        self.read_byte_buf(visitor)
    }
    fn deserialize_option<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, ReflectError> {
        self.read_option(visitor)
    }
    fn deserialize_unit<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, ReflectError> {
        visitor.visit_unit()
    }
    fn deserialize_unit_struct<V: Visitor<'de>>(
        self,
        _name: &'static str,
        visitor: V,
    ) -> Result<V::Value, ReflectError> {
        visitor.visit_unit()
    }
    fn deserialize_newtype_struct<V: Visitor<'de>>(
        self,
        _name: &'static str,
        visitor: V,
    ) -> Result<V::Value, ReflectError> {
        self.read_newtype_struct(visitor)
    }
    fn deserialize_seq<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, ReflectError> {
        self.read_seq(None, visitor)
    }
    fn deserialize_tuple<V: Visitor<'de>>(
        self,
        len: usize,
        visitor: V,
    ) -> Result<V::Value, ReflectError> {
        self.read_seq(Some(len), visitor)
    }
    fn deserialize_tuple_struct<V: Visitor<'de>>(
        self,
        _name: &'static str,
        len: usize,
        visitor: V,
    ) -> Result<V::Value, ReflectError> {
        self.read_seq(Some(len), visitor)
    }
    fn deserialize_map<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, ReflectError> {
        self.read_map(visitor)
    }
    fn deserialize_struct<V: Visitor<'de>>(
        self,
        _name: &'static str,
        fields: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, ReflectError> {
        self.read_struct(fields, visitor)
    }
    fn deserialize_enum<V: Visitor<'de>>(
        self,
        _name: &'static str,
        variants: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, ReflectError> {
        self.read_enum(variants, visitor)
    }
    fn deserialize_identifier<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, ReflectError> {
        self.read_identifier(visitor)
    }
    fn deserialize_ignored_any<V: Visitor<'de>>(
        self,
        visitor: V,
    ) -> Result<V::Value, ReflectError> {
        visitor.visit_unit()
    }
}

impl<'v, 'f> Owned<'v, 'f> {
    fn read_any<'de, V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, ReflectError> {
        let value = self.value;
        let me = self;
        match value {
            Value::Default | Value::Unit => visitor.visit_unit(),
            Value::Bool(v) => visitor.visit_bool(*v),
            Value::I64(v) => visitor.visit_i64(*v),
            Value::U64(v) => visitor.visit_u64(*v),
            Value::F32(v) => visitor.visit_f32(*v),
            Value::F64(v) => visitor.visit_f64(*v),
            Value::Char(v) => visitor.visit_char(*v),
            Value::String(v) => visitor.visit_str(v),
            Value::Bytes(v) => visitor.visit_bytes(v),
            Value::Option(None) => visitor.visit_none(),
            Value::Option(Some(v)) => visitor.visit_some(me.child(v, PathStep::Some)),
            Value::Seq(items) => visitor.visit_seq(Seq::new(&me, items, None)),
            Value::Map(entries) => visitor.visit_map(Map::entries(&me, entries)),
            Value::Struct { fields, .. } => match fields {
                Fields::Unit => visitor.visit_unit(),
                Fields::Newtype(v) => visitor.visit_newtype_struct(me.child(v, PathStep::Index(0))),
                Fields::Tuple(items) => visitor.visit_seq(Seq::new(&me, items, None)),
                Fields::Named(fields) => visitor.visit_map(Map::fields(&me, fields, None)),
            },
            Value::Enum { .. } => visitor.visit_enum(Enum { de: me }),
        }
    }

    fn read_bool<'de, V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, ReflectError> {
        let value = self.value;
        match value {
            Value::Default => visitor.visit_bool(false),
            _ => self.read_any(visitor),
        }
    }

    fn read_i64<'de, V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, ReflectError> {
        let value = self.value;
        match *value {
            Value::Default => visitor.visit_i64(0),
            // Numbers edited as floating point come back to integers.
            Value::F32(v) => visitor.visit_i64(v.round() as i64),
            Value::F64(v) => visitor.visit_i64(v.round() as i64),
            _ => self.read_any(visitor),
        }
    }

    fn read_u64<'de, V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, ReflectError> {
        let value = self.value;
        match *value {
            Value::Default => visitor.visit_u64(0),
            Value::F32(v) => visitor.visit_u64(v.round().max(0.0) as u64),
            Value::F64(v) => visitor.visit_u64(v.round().max(0.0) as u64),
            Value::I64(v) if v >= 0 => visitor.visit_u64(v as u64),
            _ => self.read_any(visitor),
        }
    }

    fn read_f32<'de, V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, ReflectError> {
        let value = self.value;
        match value {
            Value::Default => visitor.visit_f32(0.0),
            _ => self.read_any(visitor),
        }
    }

    fn read_f64<'de, V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, ReflectError> {
        let value = self.value;
        match value {
            Value::Default => visitor.visit_f64(0.0),
            _ => self.read_any(visitor),
        }
    }

    fn read_char<'de, V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, ReflectError> {
        let value = self.value;
        match value {
            Value::Default => visitor.visit_char(' '),
            _ => self.read_any(visitor),
        }
    }

    fn read_string<'de, V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, ReflectError> {
        let value = self.value;
        match value {
            Value::Default => visitor.visit_str(""),
            _ => self.read_any(visitor),
        }
    }

    fn read_byte_buf<'de, V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, ReflectError> {
        let value = self.value;
        match value {
            Value::Default => visitor.visit_bytes(&[]),
            _ => self.read_any(visitor),
        }
    }

    fn read_option<'de, V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, ReflectError> {
        let value = self.value;
        let me = self;
        match value {
            Value::Default | Value::Unit | Value::Option(None) => visitor.visit_none(),
            Value::Option(Some(v)) => visitor.visit_some(me.child(v, PathStep::Some)),
            // A bare value where an option is expected is `Some`.
            _ => visitor.visit_some(me),
        }
    }

    fn read_newtype_struct<'de, V: Visitor<'de>>(
        self,
        visitor: V,
    ) -> Result<V::Value, ReflectError> {
        let value = self.value;
        let me = self;
        match value {
            Value::Struct {
                fields: Fields::Newtype(v),
                ..
            } => visitor.visit_newtype_struct(me.child(v, PathStep::Index(0))),
            Value::Struct {
                fields: Fields::Unit,
                ..
            } => visitor.visit_newtype_struct(me.child(&DEFAULT, PathStep::Index(0))),
            // The inner value on its own.
            _ => visitor.visit_newtype_struct(me),
        }
    }

    fn read_seq<'de, V: Visitor<'de>>(
        self,
        len: Option<usize>,
        visitor: V,
    ) -> Result<V::Value, ReflectError> {
        let value = self.value;
        let me = self;
        match value {
            Value::Default
            | Value::Struct {
                fields: Fields::Unit,
                ..
            } => visitor.visit_seq(Seq::new(&me, &[], len)),
            Value::Seq(items)
            | Value::Struct {
                fields: Fields::Tuple(items),
                ..
            } => visitor.visit_seq(Seq::new(&me, items, len)),
            other => Err(de::Error::invalid_type(unexpected(other), &visitor)),
        }
    }

    fn read_map<'de, V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, ReflectError> {
        let value = self.value;
        let me = self;
        match value {
            Value::Default => visitor.visit_map(Map::entries(&me, &[])),
            Value::Map(entries) => visitor.visit_map(Map::entries(&me, entries)),
            Value::Struct {
                fields: Fields::Named(fields),
                ..
            } => visitor.visit_map(Map::fields(&me, fields, None)),
            other => Err(de::Error::invalid_type(unexpected(other), &visitor)),
        }
    }

    fn read_struct<'de, V: Visitor<'de>>(
        self,
        names: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, ReflectError> {
        let value = self.value;
        let me = self;
        match value {
            Value::Default
            | Value::Struct {
                fields: Fields::Unit,
                ..
            } => visitor.visit_map(Map::fields(&me, &[], Some(names))),
            Value::Struct {
                fields: Fields::Named(fields),
                ..
            } => visitor.visit_map(Map::fields(&me, fields, Some(names))),
            Value::Map(entries) => visitor.visit_map(Map::entries(&me, entries)),
            Value::Seq(items)
            | Value::Struct {
                fields: Fields::Tuple(items),
                ..
            } => visitor.visit_seq(Seq::new(&me, items, Some(names.len()))),
            other => Err(de::Error::invalid_type(unexpected(other), &visitor)),
        }
    }

    fn read_enum<'de, V: Visitor<'de>>(
        self,
        variants: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, ReflectError> {
        if let Some(found) = self.found {
            found.borrow_mut().push((self.path.clone(), variants));
        }
        let value = self.value;
        let me = self;
        match value {
            Value::Enum { .. } => visitor.visit_enum(Enum { de: me }),
            Value::Default => {
                let first = variants
                    .first()
                    .ok_or_else(|| ReflectError("an enum without variants".to_owned()))?;
                visitor.visit_enum(DefaultEnum {
                    variant: first,
                    de: me,
                })
            }
            // A unit variant written as its name.
            Value::String(name) => visitor.visit_enum(name.as_str().into_deserializer()),
            other => Err(de::Error::invalid_type(unexpected(other), &visitor)),
        }
    }

    fn read_identifier<'de, V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, ReflectError> {
        self.read_any(visitor)
    }
}

/// Elements of a sequence. A reader that expects more elements than there
/// are gets [`Value::Default`] for the rest.
struct Seq<'a, 'v, 'f> {
    parent: &'a Owned<'v, 'f>,
    items: &'v [Value],
    index: usize,
    len: usize,
}

impl<'a, 'v, 'f> Seq<'a, 'v, 'f> {
    fn new(parent: &'a Owned<'v, 'f>, items: &'v [Value], expected: Option<usize>) -> Self {
        Self {
            parent,
            items,
            index: 0,
            len: expected.map_or(items.len(), |n| n.max(items.len())),
        }
    }
}

impl<'de> SeqAccess<'de> for Seq<'_, '_, '_> {
    type Error = ReflectError;

    fn next_element_seed<T: DeserializeSeed<'de>>(
        &mut self,
        seed: T,
    ) -> Result<Option<T::Value>, ReflectError> {
        if self.index >= self.len {
            return Ok(None);
        }
        let value = self.items.get(self.index).unwrap_or(&DEFAULT);
        let child = self.parent.child(value, PathStep::Index(self.index));
        self.index += 1;
        seed.deserialize(child).map(Some)
    }

    fn size_hint(&self) -> Option<usize> {
        Some(self.len - self.index)
    }
}

/// Entries of a map, or fields of a struct. With the reader's field names,
/// fields the value lacks are read as [`Value::Default`].
struct Map<'a, 'v, 'f> {
    parent: &'a Owned<'v, 'f>,
    entries: Vec<(Key<'v>, &'v Value)>,
    index: usize,
}

enum Key<'v> {
    Value(&'v Value),
    Name(&'v str),
    Static(&'static str),
}

impl<'a, 'v, 'f> Map<'a, 'v, 'f> {
    fn entries(parent: &'a Owned<'v, 'f>, entries: &'v [(Value, Value)]) -> Self {
        Self {
            parent,
            entries: entries.iter().map(|(k, v)| (Key::Value(k), v)).collect(),
            index: 0,
        }
    }

    fn fields(
        parent: &'a Owned<'v, 'f>,
        fields: &'v [(String, Value)],
        expected: Option<&'static [&'static str]>,
    ) -> Self {
        let mut entries: Vec<(Key<'v>, &'v Value)> = fields
            .iter()
            .map(|(name, value)| (Key::Name(name.as_str()), value))
            .collect();
        for &name in expected.unwrap_or(&[]) {
            if !fields.iter().any(|(n, _)| n == name) {
                entries.push((Key::Static(name), &DEFAULT));
            }
        }
        Self {
            parent,
            entries,
            index: 0,
        }
    }
}

impl<'de> MapAccess<'de> for Map<'_, '_, '_> {
    type Error = ReflectError;

    fn next_key_seed<K: DeserializeSeed<'de>>(
        &mut self,
        seed: K,
    ) -> Result<Option<K::Value>, ReflectError> {
        let Some((key, _)) = self.entries.get(self.index) else {
            return Ok(None);
        };
        match *key {
            Key::Value(value) => seed
                .deserialize(Owned::new(value, None, Vec::new()))
                .map(Some),
            Key::Name(name) => seed.deserialize(name.into_deserializer()).map(Some),
            Key::Static(name) => seed.deserialize(name.into_deserializer()).map(Some),
        }
    }

    fn next_value_seed<V: DeserializeSeed<'de>>(
        &mut self,
        seed: V,
    ) -> Result<V::Value, ReflectError> {
        let (key, value) = &self.entries[self.index];
        let step = match *key {
            Key::Name(name) => PathStep::Field(name.to_owned()),
            Key::Static(name) => PathStep::Field(name.to_owned()),
            Key::Value(_) => PathStep::Index(self.index),
        };
        let child = self.parent.child(value, step);
        self.index += 1;
        seed.deserialize(child)
    }
}

/// A variant read from a [`Value::Enum`].
struct Enum<'v, 'f> {
    de: Owned<'v, 'f>,
}

impl<'de, 'v, 'f> EnumAccess<'de> for Enum<'v, 'f> {
    type Error = ReflectError;
    type Variant = Self;

    fn variant_seed<S: DeserializeSeed<'de>>(
        self,
        seed: S,
    ) -> Result<(S::Value, Self), ReflectError> {
        let Value::Enum { variant, .. } = self.de.value else {
            unreachable!("only made for enum values");
        };
        let variant = seed.deserialize(variant.as_str().into_deserializer())?;
        Ok((variant, self))
    }
}

impl<'de> VariantAccess<'de> for Enum<'_, '_> {
    type Error = ReflectError;

    fn unit_variant(self) -> Result<(), ReflectError> {
        Ok(())
    }

    fn newtype_variant_seed<S: DeserializeSeed<'de>>(
        self,
        seed: S,
    ) -> Result<S::Value, ReflectError> {
        let Value::Enum { fields, .. } = self.de.value else {
            unreachable!("only made for enum values");
        };
        let value = match fields {
            Fields::Newtype(value) => value,
            Fields::Unit => &DEFAULT,
            _ => return Err(ReflectError("expected one unnamed field".to_owned())),
        };
        seed.deserialize(self.de.child(value, PathStep::Index(0)))
    }

    fn tuple_variant<V: Visitor<'de>>(
        self,
        len: usize,
        visitor: V,
    ) -> Result<V::Value, ReflectError> {
        let Value::Enum { fields, .. } = self.de.value else {
            unreachable!("only made for enum values");
        };
        match fields {
            Fields::Tuple(items) => visitor.visit_seq(Seq::new(&self.de, items, Some(len))),
            Fields::Unit => visitor.visit_seq(Seq::new(&self.de, &[], Some(len))),
            _ => Err(ReflectError("expected unnamed fields".to_owned())),
        }
    }

    fn struct_variant<V: Visitor<'de>>(
        self,
        names: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, ReflectError> {
        let Value::Enum { fields, .. } = self.de.value else {
            unreachable!("only made for enum values");
        };
        match fields {
            Fields::Named(fields) => visitor.visit_map(Map::fields(&self.de, fields, Some(names))),
            Fields::Unit => visitor.visit_map(Map::fields(&self.de, &[], Some(names))),
            _ => Err(ReflectError("expected named fields".to_owned())),
        }
    }
}

/// The first variant of an enum, with zero fields, for [`Value::Default`].
struct DefaultEnum<'v, 'f> {
    variant: &'static str,
    de: Owned<'v, 'f>,
}

impl<'de, 'v, 'f> EnumAccess<'de> for DefaultEnum<'v, 'f> {
    type Error = ReflectError;
    type Variant = Self;

    fn variant_seed<S: DeserializeSeed<'de>>(
        self,
        seed: S,
    ) -> Result<(S::Value, Self), ReflectError> {
        let variant = seed.deserialize(self.variant.into_deserializer())?;
        Ok((variant, self))
    }
}

impl<'de> VariantAccess<'de> for DefaultEnum<'_, '_> {
    type Error = ReflectError;

    fn unit_variant(self) -> Result<(), ReflectError> {
        Ok(())
    }

    fn newtype_variant_seed<S: DeserializeSeed<'de>>(
        self,
        seed: S,
    ) -> Result<S::Value, ReflectError> {
        seed.deserialize(self.de.child(&DEFAULT, PathStep::Index(0)))
    }

    fn tuple_variant<V: Visitor<'de>>(
        self,
        len: usize,
        visitor: V,
    ) -> Result<V::Value, ReflectError> {
        visitor.visit_seq(Seq::new(&self.de, &[], Some(len)))
    }

    fn struct_variant<V: Visitor<'de>>(
        self,
        names: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, ReflectError> {
        visitor.visit_map(Map::fields(&self.de, &[], Some(names)))
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use serde::{Deserialize, Serialize};

    use super::*;

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    enum Shape {
        Point,
        Sphere(f32),
        Pair(f32, f32),
        Box { width: f32, height: f32 },
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    struct Meters(f64);

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    struct Everything {
        flag: bool,
        small: i8,
        count: u32,
        big: i64,
        ratio: f32,
        letter: char,
        name: String,
        maybe: Option<u16>,
        list: Vec<Shape>,
        pair: (u8, String),
        table: BTreeMap<String, i32>,
        distance: Meters,
        shape: Shape,
    }

    fn sample() -> Everything {
        Everything {
            flag: true,
            small: -3,
            count: 7,
            big: -1 << 40,
            ratio: 0.25,
            letter: 'ש',
            name: "Tessaly".to_owned(),
            maybe: Some(9),
            list: vec![
                Shape::Point,
                Shape::Sphere(1.5),
                Shape::Pair(1.0, 2.0),
                Shape::Box {
                    width: 2.0,
                    height: 3.0,
                },
            ],
            pair: (4, "four".to_owned()),
            table: [("a".to_owned(), 1), ("b".to_owned(), -2)].into(),
            distance: Meters(12.5),
            shape: Shape::Sphere(0.5),
        }
    }

    #[test]
    fn values_round_trip() {
        let value = to_value(&sample()).unwrap();
        assert_eq!(from_value::<Everything>(&value).unwrap(), sample());
    }

    #[test]
    fn values_keep_names() {
        let value = to_value(&sample()).unwrap();
        let Value::Struct { name, .. } = &value else {
            panic!("{value:?}");
        };
        assert_eq!(name, "Everything");
        assert_eq!(value.field("count"), Some(&Value::U64(7)));
        assert_eq!(
            value.field("shape"),
            Some(&Value::Enum {
                name: "Shape".to_owned(),
                variant: "Sphere".to_owned(),
                fields: Fields::Newtype(Box::new(Value::F32(0.5))),
            })
        );
    }

    #[test]
    fn defaults_fill_any_type() {
        let zero: Everything = from_value(&Value::Default).unwrap();
        assert!(!zero.flag);
        assert_eq!(zero.count, 0);
        assert_eq!(zero.maybe, None);
        assert!(zero.list.is_empty());
        assert_eq!(zero.pair, (0, String::new()));
        assert_eq!(zero.distance, Meters(0.0));
        assert_eq!(zero.shape, Shape::Point);
    }

    #[test]
    fn missing_fields_and_variant_fields_are_zero() {
        let value = Value::Struct {
            name: "Everything".to_owned(),
            fields: Fields::Named(vec![
                ("count".to_owned(), Value::U64(3)),
                (
                    "shape".to_owned(),
                    Value::Enum {
                        name: "Shape".to_owned(),
                        variant: "Box".to_owned(),
                        fields: Fields::Unit,
                    },
                ),
            ]),
        };
        let read: Everything = from_value(&value).unwrap();
        assert_eq!(read.count, 3);
        assert_eq!(
            read.shape,
            Shape::Box {
                width: 0.0,
                height: 0.0
            }
        );
        for variant in ["Sphere", "Pair"] {
            let value = Value::Enum {
                name: "Shape".to_owned(),
                variant: variant.to_owned(),
                fields: Fields::Unit,
            };
            assert!(from_value::<Shape>(&value).is_ok(), "{variant}");
        }
    }

    #[test]
    fn edited_numbers_convert() {
        let mut value = to_value(&sample()).unwrap();
        if let Value::Struct {
            fields: Fields::Named(fields),
            ..
        } = &mut value
        {
            for (name, field) in fields {
                match name.as_str() {
                    "count" => *field = Value::F64(4.6),
                    "ratio" => *field = Value::F64(0.5),
                    "small" => *field = Value::I64(5),
                    _ => {}
                }
            }
        }
        let read: Everything = from_value(&value).unwrap();
        assert_eq!((read.count, read.ratio, read.small), (5, 0.5, 5));
    }

    #[test]
    fn wrong_types_are_errors() {
        let value = Value::Struct {
            name: "Everything".to_owned(),
            fields: Fields::Named(vec![("name".to_owned(), Value::Seq(vec![]))]),
        };
        assert!(from_value::<Everything>(&value).is_err());
        let unknown = Value::Enum {
            name: "Shape".to_owned(),
            variant: "Cone".to_owned(),
            fields: Fields::Unit,
        };
        assert!(from_value::<Shape>(&unknown).is_err());
    }

    #[test]
    fn enums_are_found_with_their_paths() {
        let value = to_value(&sample()).unwrap();
        let found = enum_variants::<Everything>(&value).unwrap();
        let variants: &[&str] = &["Point", "Sphere", "Pair", "Box"];
        assert!(found.contains(&(vec![PathStep::Field("shape".to_owned())], variants)));
        assert!(found.contains(&(
            vec![PathStep::Field("list".to_owned()), PathStep::Index(3)],
            variants
        )));
        assert_eq!(found.len(), 5);
    }

    #[test]
    fn math_types_round_trip() {
        let transform = tessaly_math::Transform {
            translation: tessaly_math::Vec3::new(1.0, 2.0, 3.0),
            rotation: tessaly_math::Quat::from_rotation_y(0.5),
            scale: tessaly_math::Vec3::splat(2.0),
        };
        let value = to_value(&transform).unwrap();
        assert_eq!(
            from_value::<tessaly_math::Transform>(&value).unwrap(),
            transform
        );
    }
}
