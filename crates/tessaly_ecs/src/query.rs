//! Queries over the components of many entities.

use std::any::{TypeId, type_name};
use std::iter::Copied;
use std::slice;

use tessaly_jobs::JobSystem;

use crate::Component;
use crate::entity::Entity;
use crate::storage::{AnyColumn, downcast, downcast_mut};

/// What a query reads or writes, such as `&Position`, `&mut Velocity`,
/// `Entity`, `Option<&Name>`, or a tuple of these.
///
/// `&T` and `&mut T` match only entities that have `T`. `Option<&T>` and
/// `Option<&mut T>` match every entity and yield `None` where `T` is missing.
/// A component type may appear only once in a query.
pub trait QueryData {
    /// The matched components of one archetype, as parallel slices.
    type Slice<'w>: QuerySlice;

    #[doc(hidden)]
    fn access(out: &mut Vec<ComponentAccess>);
    #[doc(hidden)]
    fn fetch<'w>(fetcher: &mut Fetcher<'w>) -> Self::Slice<'w>;
}

/// A [`QueryData`] that only reads, so it can run on a shared `&World`.
pub trait ReadOnlyQueryData: QueryData {}

/// The item a query yields for one entity.
pub type QueryItem<'w, Q> = <<Q as QueryData>::Slice<'w> as QuerySlice>::Item;

/// How a query uses one component type.
#[doc(hidden)]
#[derive(Clone, Copy, Debug)]
pub struct ComponentAccess {
    pub(crate) type_id: TypeId,
    pub(crate) type_name: &'static str,
    pub(crate) required: bool,
}

impl ComponentAccess {
    fn of<T: Component>(required: bool) -> Self {
        Self {
            type_id: TypeId::of::<T>(),
            type_name: type_name::<T>(),
            required,
        }
    }
}

enum ColumnRef<'w> {
    Shared(&'w dyn AnyColumn),
    Mut(&'w mut dyn AnyColumn),
}

/// Hands out the columns of one archetype to a query.
#[doc(hidden)]
pub struct Fetcher<'w> {
    types: &'w [TypeId],
    columns: Vec<Option<ColumnRef<'w>>>,
    entities: &'w [Entity],
}

impl<'w> Fetcher<'w> {
    pub(crate) fn shared(
        types: &'w [TypeId],
        columns: &'w [Box<dyn AnyColumn>],
        entities: &'w [Entity],
    ) -> Self {
        Self {
            types,
            columns: columns
                .iter()
                .map(|c| Some(ColumnRef::Shared(&**c)))
                .collect(),
            entities,
        }
    }

    pub(crate) fn exclusive(
        types: &'w [TypeId],
        columns: &'w mut [Box<dyn AnyColumn>],
        entities: &'w [Entity],
    ) -> Self {
        Self {
            types,
            columns: columns
                .iter_mut()
                .map(|c| Some(ColumnRef::Mut(&mut **c)))
                .collect(),
            entities,
        }
    }

    fn take(&mut self, ty: TypeId) -> Option<ColumnRef<'w>> {
        let i = self.types.binary_search(&ty).ok()?;
        Some(
            self.columns[i]
                .take()
                .expect("a component type appears twice in a query"),
        )
    }

    fn take_ref<T: Component>(&mut self) -> Option<&'w [T]> {
        let column: &'w dyn AnyColumn = match self.take(TypeId::of::<T>())? {
            ColumnRef::Shared(c) => c,
            ColumnRef::Mut(c) => c,
        };
        Some(&downcast::<T>(column).0)
    }

    fn take_mut<T: Component>(&mut self) -> Option<&'w mut [T]> {
        match self.take(TypeId::of::<T>())? {
            ColumnRef::Mut(c) => Some(&mut downcast_mut::<T>(c).0),
            ColumnRef::Shared(_) => unreachable!("a read-only query asked for &mut access"),
        }
    }
}

/// The components of one archetype that a query matched, as slices of equal
/// length that can be split for parallel work.
pub trait QuerySlice: Sized + Send {
    /// What the query yields per entity.
    type Item;
    /// Iterator over the items.
    type Iter: Iterator<Item = Self::Item>;

    /// Number of entities.
    fn len(&self) -> usize;
    /// Returns `true` if there are no entities.
    fn is_empty(&self) -> bool {
        self.len() == 0
    }
    /// Splits into the first `mid` entities and the rest.
    fn split_at(self, mid: usize) -> (Self, Self);
    /// Iterates over the entities.
    fn into_items(self) -> Self::Iter;
}

impl<'a, T: Sync> QuerySlice for &'a [T] {
    type Item = &'a T;
    type Iter = slice::Iter<'a, T>;

    fn len(&self) -> usize {
        <[T]>::len(self)
    }

    fn split_at(self, mid: usize) -> (Self, Self) {
        <[T]>::split_at(self, mid)
    }

    fn into_items(self) -> Self::Iter {
        self.iter()
    }
}

impl<'a, T: Send> QuerySlice for &'a mut [T] {
    type Item = &'a mut T;
    type Iter = slice::IterMut<'a, T>;

    fn len(&self) -> usize {
        <[T]>::len(self)
    }

    fn split_at(self, mid: usize) -> (Self, Self) {
        self.split_at_mut(mid)
    }

    fn into_items(self) -> Self::Iter {
        self.iter_mut()
    }
}

/// The entity IDs of matched entities.
#[derive(Clone, Copy, Debug)]
pub struct EntitySlice<'a>(&'a [Entity]);

impl<'a> QuerySlice for EntitySlice<'a> {
    type Item = Entity;
    type Iter = Copied<slice::Iter<'a, Entity>>;

    fn len(&self) -> usize {
        self.0.len()
    }

    fn split_at(self, mid: usize) -> (Self, Self) {
        let (a, b) = self.0.split_at(mid);
        (Self(a), Self(b))
    }

    fn into_items(self) -> Self::Iter {
        self.0.iter().copied()
    }
}

/// The slice of an optional component: present for the whole archetype or
/// absent for all of it.
#[derive(Debug)]
pub struct OptionSlice<S> {
    inner: Option<S>,
    len: usize,
}

impl<S: QuerySlice> QuerySlice for OptionSlice<S> {
    type Item = Option<S::Item>;
    type Iter = OptionIter<S::Iter>;

    fn len(&self) -> usize {
        self.len
    }

    fn split_at(self, mid: usize) -> (Self, Self) {
        match self.inner {
            Some(inner) => {
                let (a, b) = inner.split_at(mid);
                (
                    Self {
                        inner: Some(a),
                        len: mid,
                    },
                    Self {
                        inner: Some(b),
                        len: self.len - mid,
                    },
                )
            }
            None => (
                Self {
                    inner: None,
                    len: mid,
                },
                Self {
                    inner: None,
                    len: self.len - mid,
                },
            ),
        }
    }

    fn into_items(self) -> Self::Iter {
        match self.inner {
            Some(inner) => OptionIter::Present(inner.into_items()),
            None => OptionIter::Absent(self.len),
        }
    }
}

/// Iterator over an optional component.
#[derive(Debug)]
pub enum OptionIter<I> {
    /// The archetype has the component.
    Present(I),
    /// The archetype lacks it; yields `None` this many more times.
    Absent(usize),
}

impl<I: Iterator> Iterator for OptionIter<I> {
    type Item = Option<I::Item>;

    fn next(&mut self) -> Option<Self::Item> {
        match self {
            Self::Present(iter) => iter.next().map(Some),
            Self::Absent(0) => None,
            Self::Absent(n) => {
                *n -= 1;
                Some(None)
            }
        }
    }
}

impl<T: Component> QueryData for &T {
    type Slice<'w> = &'w [T];

    fn access(out: &mut Vec<ComponentAccess>) {
        out.push(ComponentAccess::of::<T>(true));
    }

    fn fetch<'w>(fetcher: &mut Fetcher<'w>) -> Self::Slice<'w> {
        fetcher.take_ref().expect("archetype matched the query")
    }
}

impl<T: Component> ReadOnlyQueryData for &T {}

impl<T: Component> QueryData for &mut T {
    type Slice<'w> = &'w mut [T];

    fn access(out: &mut Vec<ComponentAccess>) {
        out.push(ComponentAccess::of::<T>(true));
    }

    fn fetch<'w>(fetcher: &mut Fetcher<'w>) -> Self::Slice<'w> {
        fetcher.take_mut().expect("archetype matched the query")
    }
}

impl QueryData for Entity {
    type Slice<'w> = EntitySlice<'w>;

    fn access(_: &mut Vec<ComponentAccess>) {}

    fn fetch<'w>(fetcher: &mut Fetcher<'w>) -> Self::Slice<'w> {
        EntitySlice(fetcher.entities)
    }
}

impl ReadOnlyQueryData for Entity {}

impl<T: Component> QueryData for Option<&T> {
    type Slice<'w> = OptionSlice<&'w [T]>;

    fn access(out: &mut Vec<ComponentAccess>) {
        out.push(ComponentAccess::of::<T>(false));
    }

    fn fetch<'w>(fetcher: &mut Fetcher<'w>) -> Self::Slice<'w> {
        OptionSlice {
            inner: fetcher.take_ref(),
            len: fetcher.entities.len(),
        }
    }
}

impl<T: Component> ReadOnlyQueryData for Option<&T> {}

impl<T: Component> QueryData for Option<&mut T> {
    type Slice<'w> = OptionSlice<&'w mut [T]>;

    fn access(out: &mut Vec<ComponentAccess>) {
        out.push(ComponentAccess::of::<T>(false));
    }

    fn fetch<'w>(fetcher: &mut Fetcher<'w>) -> Self::Slice<'w> {
        OptionSlice {
            inner: fetcher.take_mut(),
            len: fetcher.entities.len(),
        }
    }
}

/// Iterator over a tuple of query slices.
#[derive(Debug)]
pub struct TupleIter<T>(T);

macro_rules! impl_tuple {
    ($($name:ident),+) => {
        impl<$($name: QueryData),+> QueryData for ($($name,)+) {
            type Slice<'w> = ($($name::Slice<'w>,)+);

            fn access(out: &mut Vec<ComponentAccess>) {
                $($name::access(out);)+
            }

            fn fetch<'w>(fetcher: &mut Fetcher<'w>) -> Self::Slice<'w> {
                ($($name::fetch(fetcher),)+)
            }
        }

        impl<$($name: ReadOnlyQueryData),+> ReadOnlyQueryData for ($($name,)+) {}

        #[allow(non_snake_case)]
        impl<$($name: QuerySlice),+> QuerySlice for ($($name,)+) {
            type Item = ($($name::Item,)+);
            type Iter = TupleIter<($($name::Iter,)+)>;

            fn len(&self) -> usize {
                self.0.len()
            }

            fn split_at(self, mid: usize) -> (Self, Self) {
                let ($($name,)+) = self;
                $(let $name = $name.split_at(mid);)+
                (($($name.0,)+), ($($name.1,)+))
            }

            fn into_items(self) -> Self::Iter {
                let ($($name,)+) = self;
                TupleIter(($($name.into_items(),)+))
            }
        }

        #[allow(non_snake_case)]
        impl<$($name: Iterator),+> Iterator for TupleIter<($($name,)+)> {
            type Item = ($($name::Item,)+);

            fn next(&mut self) -> Option<Self::Item> {
                let ($($name,)+) = &mut self.0;
                Some(($($name.next()?,)+))
            }
        }
    };
}

impl_tuple!(A);
impl_tuple!(A, B);
impl_tuple!(A, B, C);
impl_tuple!(A, B, C, D);
impl_tuple!(A, B, C, D, E);
impl_tuple!(A, B, C, D, E, F);
impl_tuple!(A, B, C, D, E, F, G);
impl_tuple!(A, B, C, D, E, F, G, H);

/// Lists what `Q` accesses, and panics if a component type appears twice.
pub(crate) fn access_of<Q: QueryData>() -> Vec<ComponentAccess> {
    let mut access = Vec::new();
    Q::access(&mut access);
    let mut sorted = access.clone();
    sorted.sort_unstable_by_key(|a| a.type_id);
    if let Some(pair) = sorted.windows(2).find(|w| w[0].type_id == w[1].type_id) {
        panic!(
            "component type {} appears twice in a query",
            pair[0].type_name
        );
    }
    access
}

/// Whether an archetype with the sorted component `types` matches.
pub(crate) fn matches(access: &[ComponentAccess], types: &[TypeId]) -> bool {
    access
        .iter()
        .all(|a| !a.required || types.binary_search(&a.type_id).is_ok())
}

/// The result of a query: every matching entity, grouped by archetype.
///
/// Iterate over it with `for`, or process it in parallel with
/// [`par_for_each`](Self::par_for_each).
pub struct Query<'w, Q: QueryData> {
    slices: Vec<Q::Slice<'w>>,
}

impl<'w, Q: QueryData> Query<'w, Q> {
    pub(crate) fn new(slices: Vec<Q::Slice<'w>>) -> Self {
        Self { slices }
    }

    /// Number of matching entities.
    pub fn len(&self) -> usize {
        self.slices.iter().map(QuerySlice::len).sum()
    }

    /// Returns `true` if no entity matched.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Calls `f` for every matching entity, in parallel batches of at most
    /// `batch_size` entities.
    pub fn par_for_each<F>(self, jobs: &JobSystem, batch_size: usize, f: F)
    where
        F: Fn(QueryItem<'w, Q>) + Sync,
    {
        let batch_size = batch_size.max(1);
        let f = &f;
        jobs.scope(|s| {
            for mut rest in self.slices {
                while !rest.is_empty() {
                    let mid = rest.len().min(batch_size);
                    let (batch, tail) = rest.split_at(mid);
                    rest = tail;
                    s.spawn(move |_| batch.into_items().for_each(f));
                }
            }
        });
    }
}

impl<'w, Q: QueryData> IntoIterator for Query<'w, Q> {
    type Item = QueryItem<'w, Q>;
    type IntoIter = QueryIter<'w, Q>;

    fn into_iter(self) -> Self::IntoIter {
        QueryIter {
            slices: self.slices.into_iter(),
            current: None,
        }
    }
}

/// Iterator over the entities of a [`Query`].
pub struct QueryIter<'w, Q: QueryData> {
    slices: std::vec::IntoIter<Q::Slice<'w>>,
    current: Option<<Q::Slice<'w> as QuerySlice>::Iter>,
}

impl<'w, Q: QueryData> Iterator for QueryIter<'w, Q> {
    type Item = QueryItem<'w, Q>;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            if let Some(item) = self.current.as_mut().and_then(Iterator::next) {
                return Some(item);
            }
            self.current = Some(self.slices.next()?.into_items());
        }
    }
}
