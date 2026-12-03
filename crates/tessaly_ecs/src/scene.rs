//! Saving and loading worlds as text scenes, with entity IDs that stay the
//! same across saves.
//!
//! A scene is RON text:
//!
//! ```text
//! (
//!     entities: [
//!         (
//!             id: 1,
//!             components: {
//!                 "game::Health": (current: 10, max: 10),
//!                 "tessaly::Transform": (translation: (0.0, 1.0, 0.0), ...),
//!             },
//!         ),
//!     ],
//! )
//! ```
//!
//! Entities are listed by [`StableId`] and components by their registered
//! name, both sorted, so saving the same world twice gives the same text and
//! version control shows small diffs. Inside a scene, entity references
//! (such as a [`Parent`]) are written as stable IDs.

use std::any::{Any, TypeId};
use std::collections::{HashMap, HashSet};
use std::fmt;

use serde::de::{self, DeserializeOwned, DeserializeSeed, MapAccess, SeqAccess, Visitor};
use serde::ser::{SerializeMap, SerializeStruct};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use tessaly_math::Transform;

use crate::reflect::{self, EnumAt, ReflectError, Value};
use crate::{Component, Entity, Name, Parent, World};

/// An ID that identifies an entity across saves and loads, and later across
/// the network. [`World::save_scene`] gives one to every saved entity that
/// lacks one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct StableId(pub u64);

/// Components that refer to other entities implement this, so the
/// references can be translated between a world and a scene.
pub trait MapEntities {
    /// Replaces every entity this value refers to with `map(entity)`.
    fn map_entities(&mut self, map: &mut dyn FnMut(Entity) -> Entity);
}

impl MapEntities for Parent {
    fn map_entities(&mut self, map: &mut dyn FnMut(Entity) -> Entity) {
        self.0 = map(self.0);
    }
}

impl Serialize for Entity {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.to_bits().serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for Entity {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        u64::deserialize(deserializer).map(Entity::from_bits)
    }
}

impl Serialize for Parent {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for Parent {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Entity::deserialize(deserializer).map(Parent)
    }
}

/// An entity reference that matches no entity, used for references to
/// entities that are not part of a scene.
const DANGLING: Entity = Entity::from_bits(u64::MAX);

/// A component value ready to be written.
enum Saved<'a> {
    Borrowed(&'a dyn erased_serde::Serialize),
    Owned(Box<dyn erased_serde::Serialize + 'a>),
}

impl Serialize for Saved<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Borrowed(value) => value.serialize(serializer),
            Self::Owned(value) => value.serialize(serializer),
        }
    }
}

type Loaded = Box<dyn Any + Send>;
type SaveFn = for<'a> fn(&'a World, Entity, &mut dyn FnMut(Entity) -> Entity) -> Option<Saved<'a>>;
type LoadFn = fn(&mut dyn erased_serde::Deserializer<'_>) -> Result<Loaded, erased_serde::Error>;
type InsertFn = fn(&mut World, Entity, Loaded, &mut dyn FnMut(Entity) -> Entity);

struct Registration {
    name: &'static str,
    type_id: TypeId,
    save: SaveFn,
    load: LoadFn,
    insert: InsertFn,
    remove: fn(&mut World, Entity),
    /// Inserts the type's `Default` value, for types registered with one.
    default: Option<fn(&mut World, Entity)>,
}

/// The component types that scenes save and load, each under a name that
/// stays the same when the Rust type is renamed or moved.
///
/// [`SceneRegistry::new`] registers the engine's own components
/// (`tessaly::Transform`, `tessaly::Name` and `tessaly::Parent`);
/// [`Children`] and
/// [`GlobalTransform`] are rebuilt on load instead.
///
/// [`Children`]: crate::Children
/// [`GlobalTransform`]: crate::GlobalTransform
pub struct SceneRegistry {
    registrations: Vec<Registration>,
    by_name: HashMap<&'static str, usize>,
    by_type: HashMap<TypeId, usize>,
}

impl Default for SceneRegistry {
    fn default() -> Self {
        Self::new()
    }
}

fn load<T: DeserializeOwned + Send + 'static>(
    deserializer: &mut dyn erased_serde::Deserializer<'_>,
) -> Result<Loaded, erased_serde::Error> {
    Ok(Box::new(erased_serde::deserialize::<T>(deserializer)?))
}

fn downcast<T: 'static>(value: Loaded) -> T {
    *value
        .downcast::<T>()
        .expect("loaded values have their registered type")
}

impl SceneRegistry {
    /// A registry with the engine's own components.
    pub fn new() -> Self {
        let mut registry = Self {
            registrations: Vec::new(),
            by_name: HashMap::new(),
            by_type: HashMap::new(),
        };
        registry.register_default::<Transform>("tessaly::Transform");
        registry.register_default::<Name>("tessaly::Name");
        registry.add(Registration {
            name: "tessaly::Parent",
            type_id: TypeId::of::<Parent>(),
            save: |world, entity, map| {
                let mut parent = *world.get::<Parent>(entity)?;
                parent.map_entities(map);
                Some(Saved::Owned(Box::new(parent)))
            },
            load: load::<Parent>,
            // Keeps `Children` in step with the parent.
            insert: |world, entity, value, map| {
                let mut parent = downcast::<Parent>(value);
                parent.map_entities(map);
                let _ = world.set_parent(entity, parent.0);
            },
            remove: |world, entity| {
                world.remove_parent(entity);
            },
            default: None,
        });
        registry
    }

    /// Saves and loads components of type `T` under `name`, such as
    /// `"game::Health"`.
    ///
    /// # Panics
    ///
    /// If the name or the type is already registered.
    pub fn register<T>(&mut self, name: &'static str) -> &mut Self
    where
        T: Component + Serialize + DeserializeOwned,
    {
        self.add(Registration {
            name,
            type_id: TypeId::of::<T>(),
            save: |world, entity, _| {
                let value: &dyn erased_serde::Serialize = world.get::<T>(entity)?;
                Some(Saved::Borrowed(value))
            },
            load: load::<T>,
            insert: |world, entity, value, _| {
                let _ = world.insert(entity, downcast::<T>(value));
            },
            remove: |world, entity| {
                world.remove::<T>(entity);
            },
            default: None,
        })
    }

    /// Like [`register`](Self::register), and tools such as the editor may
    /// add the component with its `Default` value.
    pub fn register_default<T>(&mut self, name: &'static str) -> &mut Self
    where
        T: Component + Serialize + DeserializeOwned + Default,
    {
        self.register::<T>(name);
        let last = self.registrations.len() - 1;
        self.registrations[last].default = Some(|world, entity| {
            let _ = world.insert(entity, T::default());
        });
        self
    }

    /// Like [`register`](Self::register), for components that refer to
    /// other entities. Saving clones the value to translate its references.
    pub fn register_with_entities<T>(&mut self, name: &'static str) -> &mut Self
    where
        T: Component + Serialize + DeserializeOwned + Clone + MapEntities,
    {
        self.add(Registration {
            name,
            type_id: TypeId::of::<T>(),
            save: |world, entity, map| {
                let mut value = world.get::<T>(entity)?.clone();
                value.map_entities(map);
                Some(Saved::Owned(Box::new(value)))
            },
            load: load::<T>,
            insert: |world, entity, value, map| {
                let mut value = downcast::<T>(value);
                value.map_entities(map);
                let _ = world.insert(entity, value);
            },
            remove: |world, entity| {
                world.remove::<T>(entity);
            },
            default: None,
        })
    }

    fn add(&mut self, registration: Registration) -> &mut Self {
        assert!(
            !self.by_name.contains_key(registration.name),
            "component name {} is registered twice",
            registration.name
        );
        assert!(
            !self.by_type.contains_key(&registration.type_id),
            "a type is registered twice (the second time as {})",
            registration.name
        );
        let index = self.registrations.len();
        self.by_name.insert(registration.name, index);
        self.by_type.insert(registration.type_id, index);
        self.registrations.push(registration);
        self
    }

    /// The registered names, in registration order.
    pub fn names(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.registrations.iter().map(|r| r.name)
    }

    fn registration(&self, name: &str) -> Result<&Registration, ReflectError> {
        self.by_name
            .get(name)
            .map(|&index| &self.registrations[index])
            .ok_or_else(|| ReflectError::new(format!("{name} is not a registered component")))
    }

    /// The registered components `entity` has, in registration order.
    pub fn components_of(&self, world: &World, entity: Entity) -> Vec<&'static str> {
        self.registrations
            .iter()
            .filter(|r| world.has_type(entity, r.type_id))
            .map(|r| r.name)
            .collect()
    }

    /// Whether the component `name` can be added with
    /// [`insert_default`](Self::insert_default) from its `Default` value,
    /// rather than with every field zero.
    pub fn has_default(&self, name: &str) -> bool {
        self.registration(name).is_ok_and(|r| r.default.is_some())
    }

    /// The component `name` of `entity` as a [`Value`], or `None` if the
    /// entity does not have it. References to other entities become their
    /// [`StableId`]s, as in a saved scene.
    pub fn get_value(
        &self,
        world: &World,
        entity: Entity,
        name: &str,
    ) -> Result<Option<Value>, ReflectError> {
        let registration = self.registration(name)?;
        let mut map = |e: Entity| {
            world
                .get::<StableId>(e)
                .map_or(DANGLING, |id| Entity::from_bits(id.0))
        };
        match (registration.save)(world, entity, &mut map) {
            Some(saved) => reflect::to_value(&saved).map(Some),
            None => Ok(None),
        }
    }

    /// Sets the component `name` of `entity` from a [`Value`], adding it if
    /// the entity does not have it. Entity references in the value are
    /// [`StableId`]s, as [`get_value`](Self::get_value) writes them.
    pub fn set_value(
        &self,
        world: &mut World,
        entity: Entity,
        name: &str,
        value: &Value,
    ) -> Result<(), ReflectError> {
        let registration = self.registration(name)?;
        if !world.contains(entity) {
            return Err(ReflectError::new(format!(
                "entity {entity:?} does not exist"
            )));
        }
        let loaded = (registration.load)(&mut <dyn erased_serde::Deserializer>::erase(
            reflect::deserializer(value, None),
        ))
        .map_err(|e| ReflectError::new(e.to_string()))?;
        Self::insert_loaded(registration, world, entity, loaded);
        Ok(())
    }

    /// The component `name` of `entity` as RON text, as a saved scene
    /// writes it, or `None` if the entity does not have it.
    pub fn get_ron(
        &self,
        world: &World,
        entity: Entity,
        name: &str,
    ) -> Result<Option<String>, ReflectError> {
        let registration = self.registration(name)?;
        let mut map = |e: Entity| {
            world
                .get::<StableId>(e)
                .map_or(DANGLING, |id| Entity::from_bits(id.0))
        };
        match (registration.save)(world, entity, &mut map) {
            Some(saved) => ron::to_string(&saved)
                .map(Some)
                .map_err(|e| ReflectError::new(e.to_string())),
            None => Ok(None),
        }
    }

    /// Sets the component `name` of `entity` from RON text, as
    /// [`get_ron`](Self::get_ron) writes it, adding it if missing.
    pub fn set_ron(
        &self,
        world: &mut World,
        entity: Entity,
        name: &str,
        text: &str,
    ) -> Result<(), ReflectError> {
        let registration = self.registration(name)?;
        if !world.contains(entity) {
            return Err(ReflectError::new(format!(
                "entity {entity:?} does not exist"
            )));
        }
        let mut deserializer =
            ron::Deserializer::from_str(text).map_err(|e| ReflectError::new(e.to_string()))?;
        let loaded = (registration.load)(&mut <dyn erased_serde::Deserializer>::erase(
            &mut deserializer,
        ))
        .map_err(|e| ReflectError::new(e.to_string()))?;
        deserializer
            .end()
            .map_err(|e| ReflectError::new(e.to_string()))?;
        Self::insert_loaded(registration, world, entity, loaded);
        Ok(())
    }

    /// Inserts a loaded component, mapping stable IDs back to entities.
    fn insert_loaded(
        registration: &Registration,
        world: &mut World,
        entity: Entity,
        loaded: Loaded,
    ) {
        let by_id: HashMap<u64, Entity> = world
            .query::<(Entity, &StableId)>()
            .into_iter()
            .map(|(e, id)| (id.0, e))
            .collect();
        let mut map = |e: Entity| by_id.get(&e.to_bits()).copied().unwrap_or(DANGLING);
        (registration.insert)(world, entity, loaded, &mut map);
    }

    /// The enums inside a value of the component `name`, with the names of
    /// their variants; see [`reflect::enum_variants`].
    pub fn enum_variants(&self, name: &str, value: &Value) -> Result<Vec<EnumAt>, ReflectError> {
        let registration = self.registration(name)?;
        let found = std::cell::RefCell::new(Vec::new());
        (registration.load)(&mut <dyn erased_serde::Deserializer>::erase(
            reflect::deserializer(value, Some(&found)),
        ))
        .map_err(|e| ReflectError::new(e.to_string()))?;
        Ok(found.into_inner())
    }

    /// Adds the component `name` to `entity`: its `Default` value if it was
    /// registered with [`register_default`](Self::register_default),
    /// otherwise with every field zero ([`Value::Default`]).
    pub fn insert_default(
        &self,
        world: &mut World,
        entity: Entity,
        name: &str,
    ) -> Result<(), ReflectError> {
        let registration = self.registration(name)?;
        match registration.default {
            Some(default) if world.contains(entity) => {
                default(world, entity);
                Ok(())
            }
            _ => self.set_value(world, entity, name, &Value::Default),
        }
    }

    /// Removes the component `name` from `entity`. Returns whether it had
    /// it.
    pub fn remove(&self, world: &mut World, entity: Entity, name: &str) -> bool {
        let Ok(registration) = self.registration(name) else {
            return false;
        };
        let had = world.has_type(entity, registration.type_id);
        if had {
            (registration.remove)(world, entity);
        }
        had
    }
}

impl fmt::Debug for SceneRegistry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list().entries(self.names()).finish()
    }
}

/// Why a scene could not be loaded.
#[derive(Debug)]
pub enum SceneError {
    /// The text is not a valid scene, or a component value does not match
    /// its type. Unknown component names are reported here too.
    Parse(ron::error::SpannedError),
    /// The scene lists a stable ID twice, or one that an entity in the world
    /// already has.
    DuplicateId(u64),
    /// Writing the scene failed.
    Write(ron::Error),
}

impl fmt::Display for SceneError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Parse(e) => write!(f, "invalid scene: {e}"),
            Self::DuplicateId(id) => write!(f, "stable ID {id} is used twice"),
            Self::Write(e) => write!(f, "could not write the scene: {e}"),
        }
    }
}

impl std::error::Error for SceneError {}

struct SceneOut<'a> {
    entities: Vec<EntityOut<'a>>,
}

struct EntityOut<'a> {
    id: u64,
    components: Vec<(&'static str, Saved<'a>)>,
}

impl Serialize for SceneOut<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut scene = serializer.serialize_struct("Scene", 1)?;
        scene.serialize_field("entities", &self.entities)?;
        scene.end()
    }
}

impl Serialize for EntityOut<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        struct Components<'b, 'a>(&'b [(&'static str, Saved<'a>)]);

        impl Serialize for Components<'_, '_> {
            fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                let mut map = serializer.serialize_map(Some(self.0.len()))?;
                for (name, value) in self.0 {
                    map.serialize_entry(name, value)?;
                }
                map.end()
            }
        }

        let mut entity = serializer.serialize_struct("Entity", 2)?;
        entity.serialize_field("id", &self.id)?;
        entity.serialize_field("components", &Components(&self.components))?;
        entity.end()
    }
}

impl World {
    /// Writes every entity that has a registered component as a RON scene.
    /// Entities without a [`StableId`] get one first.
    pub fn save_scene(&mut self, registry: &SceneRegistry) -> Result<String, SceneError> {
        let registered: Vec<Entity> = self
            .query::<Entity>()
            .into_iter()
            .filter(|&e| {
                self.has::<StableId>(e)
                    || registry
                        .registrations
                        .iter()
                        .any(|r| self.has_type(e, r.type_id))
            })
            .collect();
        let mut next = self
            .query::<&StableId>()
            .into_iter()
            .map(|id| id.0 + 1)
            .max()
            .unwrap_or(1);
        for &entity in &registered {
            if !self.has::<StableId>(entity) {
                self.insert(entity, StableId(next))
                    .expect("entity was just queried");
                next += 1;
            }
        }

        let ids: HashMap<Entity, u64> = registered
            .iter()
            .map(|&e| (e, self.get::<StableId>(e).expect("assigned above").0))
            .collect();
        let mut by_name: Vec<&Registration> = registry.registrations.iter().collect();
        by_name.sort_by_key(|r| r.name);
        let mut entities: Vec<EntityOut<'_>> = registered
            .iter()
            .map(|&entity| {
                let mut map = |e: Entity| ids.get(&e).map_or(DANGLING, |&id| Entity::from_bits(id));
                let components = by_name
                    .iter()
                    .filter_map(|r| Some((r.name, (r.save)(self, entity, &mut map)?)))
                    .collect();
                EntityOut {
                    id: ids[&entity],
                    components,
                }
            })
            .collect();
        entities.sort_by_key(|e| e.id);
        let config = ron::ser::PrettyConfig::default();
        ron::ser::to_string_pretty(&SceneOut { entities }, config).map_err(SceneError::Write)
    }

    /// Adds the entities of a RON scene written by
    /// [`save_scene`](Self::save_scene) and returns them, in scene order.
    /// Components with names the registry does not know are an error.
    pub fn load_scene(
        &mut self,
        registry: &SceneRegistry,
        text: &str,
    ) -> Result<Vec<Entity>, SceneError> {
        let scene = ron::Options::default()
            .from_str_seed(text, SceneSeed { registry })
            .map_err(SceneError::Parse)?;

        let mut taken: HashSet<u64> = self
            .query::<&StableId>()
            .into_iter()
            .map(|id| id.0)
            .collect();
        for entity in &scene {
            if !taken.insert(entity.id) {
                return Err(SceneError::DuplicateId(entity.id));
            }
        }
        let spawned: Vec<Entity> = scene
            .iter()
            .map(|entity| self.spawn((StableId(entity.id),)))
            .collect();
        let by_id: HashMap<u64, Entity> = scene
            .iter()
            .map(|e| e.id)
            .zip(spawned.iter().copied())
            .collect();
        let mut map = |e: Entity| by_id.get(&e.to_bits()).copied().unwrap_or(DANGLING);
        for (entity, loaded) in spawned.iter().zip(scene) {
            for (index, value) in loaded.components {
                (registry.registrations[index].insert)(self, *entity, value, &mut map);
            }
        }
        Ok(spawned)
    }

    pub(crate) fn has_type(&self, entity: Entity, ty: TypeId) -> bool {
        self.entity_types(entity)
            .is_some_and(|types| types.binary_search(&ty).is_ok())
    }
}

struct LoadedEntity {
    id: u64,
    components: Vec<(usize, Loaded)>,
}

struct SceneSeed<'r> {
    registry: &'r SceneRegistry,
}

impl<'de> DeserializeSeed<'de> for SceneSeed<'_> {
    type Value = Vec<LoadedEntity>;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<Self::Value, D::Error> {
        deserializer.deserialize_struct("Scene", &["entities"], self)
    }
}

impl<'de> Visitor<'de> for SceneSeed<'_> {
    type Value = Vec<LoadedEntity>;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a scene: (entities: [...])")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        let mut entities = None;
        while let Some(key) = map.next_key::<String>()? {
            match key.as_str() {
                "entities" => {
                    entities = Some(map.next_value_seed(EntitiesSeed {
                        registry: self.registry,
                    })?);
                }
                other => return Err(de::Error::unknown_field(other, &["entities"])),
            }
        }
        entities.ok_or_else(|| de::Error::missing_field("entities"))
    }
}

struct EntitiesSeed<'r> {
    registry: &'r SceneRegistry,
}

impl<'de> DeserializeSeed<'de> for EntitiesSeed<'_> {
    type Value = Vec<LoadedEntity>;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<Self::Value, D::Error> {
        deserializer.deserialize_seq(self)
    }
}

impl<'de> Visitor<'de> for EntitiesSeed<'_> {
    type Value = Vec<LoadedEntity>;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a list of entities")
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
        let mut entities = Vec::new();
        while let Some(entity) = seq.next_element_seed(EntitySeed {
            registry: self.registry,
        })? {
            entities.push(entity);
        }
        Ok(entities)
    }
}

struct EntitySeed<'r> {
    registry: &'r SceneRegistry,
}

impl<'de> DeserializeSeed<'de> for EntitySeed<'_> {
    type Value = LoadedEntity;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<Self::Value, D::Error> {
        deserializer.deserialize_struct("Entity", &["id", "components"], self)
    }
}

impl<'de> Visitor<'de> for EntitySeed<'_> {
    type Value = LoadedEntity;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("an entity: (id: ..., components: {...})")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        let (mut id, mut components) = (None, None);
        while let Some(key) = map.next_key::<String>()? {
            match key.as_str() {
                "id" => id = Some(map.next_value::<u64>()?),
                "components" => {
                    components = Some(map.next_value_seed(ComponentsSeed {
                        registry: self.registry,
                    })?);
                }
                other => return Err(de::Error::unknown_field(other, &["id", "components"])),
            }
        }
        Ok(LoadedEntity {
            id: id.ok_or_else(|| de::Error::missing_field("id"))?,
            components: components.unwrap_or_default(),
        })
    }
}

struct ComponentsSeed<'r> {
    registry: &'r SceneRegistry,
}

impl<'de> DeserializeSeed<'de> for ComponentsSeed<'_> {
    type Value = Vec<(usize, Loaded)>;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<Self::Value, D::Error> {
        deserializer.deserialize_map(self)
    }
}

impl<'de> Visitor<'de> for ComponentsSeed<'_> {
    type Value = Vec<(usize, Loaded)>;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a map from component names to values")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        let mut components = Vec::new();
        let mut seen = HashSet::new();
        while let Some(name) = map.next_key::<String>()? {
            let &index = self.registry.by_name.get(name.as_str()).ok_or_else(|| {
                de::Error::custom(format!(
                    "unknown component `{name}`; register it in the SceneRegistry"
                ))
            })?;
            if !seen.insert(index) {
                return Err(de::Error::custom(format!(
                    "component `{name}` appears twice"
                )));
            }
            let value = map.next_value_seed(ComponentSeed(&self.registry.registrations[index]))?;
            components.push((index, value));
        }
        Ok(components)
    }
}

struct ComponentSeed<'r>(&'r Registration);

impl<'de> DeserializeSeed<'de> for ComponentSeed<'_> {
    type Value = Loaded;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<Self::Value, D::Error> {
        let mut erased = <dyn erased_serde::Deserializer<'_>>::erase(deserializer);
        (self.0.load)(&mut erased)
            .map_err(|e| de::Error::custom(format!("component `{}`: {e}", self.0.name)))
    }
}
