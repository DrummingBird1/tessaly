//! Queries over the components of many entities.

use std::any::{TypeId, type_name};
use std::iter::{Copied, Zip};
use std::marker::PhantomData;
use std::slice;

use tessaly_jobs::JobSystem;

use crate::Component;
use crate::change::{Mut, Tick};
use crate::entity::Entity;
use crate::storage::{AnyColumn, Ticks, downcast, downcast_mut};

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
    /// Whether matched entities must have the component.
    pub(crate) required: bool,
    /// Whether the query writes it.
    pub(crate) mutable: bool,
}

impl ComponentAccess {
    fn of<T: Component>(required: bool, mutable: bool) -> Self {
        Self {
            type_id: TypeId::of::<T>(),
            type_name: type_name::<T>(),
            required,
            mutable,
        }
    }
}

/// One column of an archetype, as a query or system may use it.
pub(crate) enum ColumnRef<'w> {
    Shared(&'w dyn AnyColumn, &'w Ticks),
    Mut(&'w mut dyn AnyColumn, &'w mut Ticks),
}

impl ColumnRef<'_> {
    /// A shorter borrow of the same column.
    pub(crate) fn reborrow(&mut self) -> ColumnRef<'_> {
        match self {
            Self::Shared(c, t) => ColumnRef::Shared(*c, t),
            Self::Mut(c, t) => ColumnRef::Mut(&mut **c, t),
        }
    }

    fn ticks(&self) -> &Ticks {
        match self {
            Self::Shared(_, t) => t,
            Self::Mut(_, t) => t,
        }
    }
}

/// Hands out the columns of one archetype to a query.
#[doc(hidden)]
pub struct Fetcher<'w> {
    types: &'w [TypeId],
    columns: Vec<Option<ColumnRef<'w>>>,
    entities: &'w [Entity],
    change_tick: Tick,
}

impl std::fmt::Debug for Fetcher<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Fetcher")
            .field("rows", &self.entities.len())
            .field("change_tick", &self.change_tick)
            .finish_non_exhaustive()
    }
}

impl<'w> Fetcher<'w> {
    pub(crate) fn shared(
        types: &'w [TypeId],
        columns: &'w [Box<dyn AnyColumn>],
        ticks: &'w [Ticks],
        entities: &'w [Entity],
        change_tick: Tick,
    ) -> Self {
        Self {
            types,
            columns: columns
                .iter()
                .zip(ticks)
                .map(|(c, t)| Some(ColumnRef::Shared(&**c, t)))
                .collect(),
            entities,
            change_tick,
        }
    }

    /// A fetcher over columns handed out one by one; `None` marks a column
    /// the caller may not use.
    pub(crate) fn from_refs(
        types: &'w [TypeId],
        columns: Vec<Option<ColumnRef<'w>>>,
        entities: &'w [Entity],
        change_tick: Tick,
    ) -> Self {
        Self {
            types,
            columns,
            entities,
            change_tick,
        }
    }

    /// The ticks of the `ty` column, if the archetype has it.
    fn ticks(&self, ty: TypeId) -> Option<&Ticks> {
        let i = self.types.binary_search(&ty).ok()?;
        Some(
            self.columns[i]
                .as_ref()
                .expect("filters read only columns the query may use")
                .ticks(),
        )
    }

    pub(crate) fn exclusive(
        types: &'w [TypeId],
        columns: &'w mut [Box<dyn AnyColumn>],
        ticks: &'w mut [Ticks],
        entities: &'w [Entity],
        change_tick: Tick,
    ) -> Self {
        Self {
            types,
            columns: columns
                .iter_mut()
                .zip(ticks)
                .map(|(c, t)| Some(ColumnRef::Mut(&mut **c, t)))
                .collect(),
            entities,
            change_tick,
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
            ColumnRef::Shared(c, _) => c,
            ColumnRef::Mut(c, _) => c,
        };
        Some(&downcast::<T>(column).0)
    }

    fn take_mut<T: Component>(&mut self) -> Option<MutSlice<'w, T>> {
        match self.take(TypeId::of::<T>())? {
            ColumnRef::Mut(c, ticks) => Some(MutSlice {
                values: &mut downcast_mut::<T>(c).0,
                changed: &mut ticks.changed,
                tick: self.change_tick,
            }),
            ColumnRef::Shared(..) => unreachable!("a read-only query asked for &mut access"),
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

/// Components matched by `&mut T`, with their change ticks.
#[derive(Debug)]
pub struct MutSlice<'a, T> {
    values: &'a mut [T],
    changed: &'a mut [Tick],
    tick: Tick,
}

impl<'a, T: Send> QuerySlice for MutSlice<'a, T> {
    type Item = Mut<'a, T>;
    type Iter = MutIter<'a, T>;

    fn len(&self) -> usize {
        self.values.len()
    }

    fn split_at(self, mid: usize) -> (Self, Self) {
        let (a, b) = self.values.split_at_mut(mid);
        let (c, d) = self.changed.split_at_mut(mid);
        (
            Self {
                values: a,
                changed: c,
                tick: self.tick,
            },
            Self {
                values: b,
                changed: d,
                tick: self.tick,
            },
        )
    }

    fn into_items(self) -> Self::Iter {
        MutIter {
            inner: self.values.iter_mut().zip(self.changed.iter_mut()),
            tick: self.tick,
        }
    }
}

/// Iterator over components matched by `&mut T`.
#[derive(Debug)]
pub struct MutIter<'a, T> {
    inner: Zip<slice::IterMut<'a, T>, slice::IterMut<'a, Tick>>,
    tick: Tick,
}

impl<'a, T> Iterator for MutIter<'a, T> {
    type Item = Mut<'a, T>;

    fn next(&mut self) -> Option<Self::Item> {
        let (value, changed) = self.inner.next()?;
        Some(Mut::new(value, changed, self.tick))
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        self.inner.size_hint()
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
        out.push(ComponentAccess::of::<T>(true, false));
    }

    fn fetch<'w>(fetcher: &mut Fetcher<'w>) -> Self::Slice<'w> {
        fetcher.take_ref().expect("archetype matched the query")
    }
}

impl<T: Component> ReadOnlyQueryData for &T {}

impl<T: Component> QueryData for &mut T {
    type Slice<'w> = MutSlice<'w, T>;

    fn access(out: &mut Vec<ComponentAccess>) {
        out.push(ComponentAccess::of::<T>(true, true));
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
        out.push(ComponentAccess::of::<T>(false, false));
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
    type Slice<'w> = OptionSlice<MutSlice<'w, T>>;

    fn access(out: &mut Vec<ComponentAccess>) {
        out.push(ComponentAccess::of::<T>(false, true));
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

/// Which rows of an archetype pass a query's filter; `None` means all.
type RowMask = Option<Vec<bool>>;

/// The result of a query: every matching entity, grouped by archetype.
///
/// Iterate over it with `for`, or process it in parallel with
/// [`par_for_each`](Self::par_for_each).
pub struct Query<'w, Q: QueryData> {
    slices: Vec<(Q::Slice<'w>, RowMask)>,
}

impl<Q: QueryData> std::fmt::Debug for Query<'_, Q> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Query")
            .field("len", &self.len())
            .finish_non_exhaustive()
    }
}

impl<'w, Q: QueryData> Query<'w, Q> {
    pub(crate) fn new(slices: Vec<(Q::Slice<'w>, RowMask)>) -> Self {
        Self { slices }
    }

    /// Number of matching entities.
    pub fn len(&self) -> usize {
        self.slices
            .iter()
            .map(|(slice, mask)| match mask {
                Some(mask) => mask.iter().filter(|&&pass| pass).count(),
                None => slice.len(),
            })
            .sum()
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
            for (mut rest, mut mask) in self.slices {
                while !rest.is_empty() {
                    let mid = rest.len().min(batch_size);
                    let (batch, tail) = rest.split_at(mid);
                    let tail_mask = mask.as_mut().map(|m| m.split_off(mid));
                    let batch_mask = std::mem::replace(&mut mask, tail_mask);
                    rest = tail;
                    s.spawn(move |_| for_each_masked(batch.into_items(), batch_mask, f));
                }
            }
        });
    }
}

fn for_each_masked<I: Iterator>(items: I, mask: RowMask, f: impl Fn(I::Item)) {
    match mask {
        Some(mask) => items
            .zip(mask)
            .filter_map(|(item, pass)| pass.then_some(item))
            .for_each(f),
        None => items.for_each(f),
    }
}

impl<'w, Q: QueryData> IntoIterator for Query<'w, Q> {
    type Item = QueryItem<'w, Q>;
    type IntoIter = QueryIter<'w, Q>;

    fn into_iter(self) -> Self::IntoIter {
        QueryIter {
            slices: self.slices.into_iter(),
            items: None,
            mask: None,
        }
    }
}

type SliceIter<'w, Q> = <<Q as QueryData>::Slice<'w> as QuerySlice>::Iter;

/// Iterator over the entities of a [`Query`].
pub struct QueryIter<'w, Q: QueryData> {
    slices: std::vec::IntoIter<(Q::Slice<'w>, RowMask)>,
    /// The items of the current archetype.
    items: Option<SliceIter<'w, Q>>,
    /// Which of them pass the filter; `None` means all.
    mask: Option<std::vec::IntoIter<bool>>,
}

impl<Q: QueryData> std::fmt::Debug for QueryIter<'_, Q> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("QueryIter").finish_non_exhaustive()
    }
}

impl<'w, Q: QueryData> Iterator for QueryIter<'w, Q> {
    type Item = QueryItem<'w, Q>;

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        loop {
            if let Some(items) = &mut self.items {
                match &mut self.mask {
                    None => {
                        if let Some(item) = items.next() {
                            return Some(item);
                        }
                    }
                    Some(mask) => {
                        for item in items.by_ref() {
                            if mask.next() == Some(true) {
                                return Some(item);
                            }
                        }
                    }
                }
            }
            let (slice, mask) = self.slices.next()?;
            self.items = Some(slice.into_items());
            self.mask = mask.map(Vec::into_iter);
        }
    }

    fn fold<B, G>(mut self, init: B, mut g: G) -> B
    where
        G: FnMut(B, Self::Item) -> B,
    {
        let mut acc = init;
        if let Some(items) = self.items.take() {
            acc = fold_masked(items, self.mask.take(), acc, &mut g);
        }
        for (slice, mask) in self.slices {
            acc = fold_masked(slice.into_items(), mask.map(Vec::into_iter), acc, &mut g);
        }
        acc
    }
}

fn fold_masked<I: Iterator, B>(
    items: I,
    mask: Option<std::vec::IntoIter<bool>>,
    init: B,
    g: &mut impl FnMut(B, I::Item) -> B,
) -> B {
    match mask {
        Some(mask) => items.zip(mask).fold(
            init,
            |acc, (item, pass)| if pass { g(acc, item) } else { acc },
        ),
        None => items.fold(init, g),
    }
}

/// Selects which entities a query visits, beyond what its data requires:
/// [`With`], [`Without`], [`Added`], [`Changed`], `()` (no filter), or a
/// tuple of these, which must all pass.
pub trait QueryFilter {
    /// Whether entities of an archetype with the sorted component `types`
    /// can pass.
    #[doc(hidden)]
    fn matches_archetype(types: &[TypeId]) -> bool;
    /// Which rows pass; `None` means all.
    #[doc(hidden)]
    fn row_mask(fetcher: &Fetcher<'_>, last_run: Tick) -> Option<Vec<bool>>;
    /// The components whose values (or ticks) the filter reads.
    #[doc(hidden)]
    fn access(_out: &mut Vec<ComponentAccess>) {}
}

/// Passes entities that have a `T`, without reading it.
pub struct With<T>(PhantomData<fn() -> T>);

impl<T> std::fmt::Debug for With<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "With<{}>", std::any::type_name::<T>())
    }
}

/// Passes entities that do not have a `T`.
pub struct Without<T>(PhantomData<fn() -> T>);

impl<T> std::fmt::Debug for Without<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Without<{}>", std::any::type_name::<T>())
    }
}

/// Passes entities whose `T` was added since the system last ran (see
/// [`World::last_run`](crate::World::last_run)).
pub struct Added<T>(PhantomData<fn() -> T>);

impl<T> std::fmt::Debug for Added<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Added<{}>", std::any::type_name::<T>())
    }
}

/// Passes entities whose `T` was added or written through [`Mut`] since the
/// system last ran (see [`World::last_run`](crate::World::last_run)).
pub struct Changed<T>(PhantomData<fn() -> T>);

impl<T> std::fmt::Debug for Changed<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Changed<{}>", std::any::type_name::<T>())
    }
}

impl<T: Component> QueryFilter for With<T> {
    fn matches_archetype(types: &[TypeId]) -> bool {
        types.binary_search(&TypeId::of::<T>()).is_ok()
    }

    fn row_mask(_: &Fetcher<'_>, _: Tick) -> Option<Vec<bool>> {
        None
    }
}

impl<T: Component> QueryFilter for Without<T> {
    fn matches_archetype(types: &[TypeId]) -> bool {
        types.binary_search(&TypeId::of::<T>()).is_err()
    }

    fn row_mask(_: &Fetcher<'_>, _: Tick) -> Option<Vec<bool>> {
        None
    }
}

fn tick_mask<T: Component>(
    fetcher: &Fetcher<'_>,
    last_run: Tick,
    which: fn(&Ticks) -> &[Tick],
) -> Option<Vec<bool>> {
    let ticks = fetcher
        .ticks(TypeId::of::<T>())
        .expect("archetype matched the filter");
    Some(which(ticks).iter().map(|&t| t > last_run).collect())
}

impl<T: Component> QueryFilter for Added<T> {
    fn matches_archetype(types: &[TypeId]) -> bool {
        With::<T>::matches_archetype(types)
    }

    fn row_mask(fetcher: &Fetcher<'_>, last_run: Tick) -> Option<Vec<bool>> {
        tick_mask::<T>(fetcher, last_run, |t| &t.added)
    }

    fn access(out: &mut Vec<ComponentAccess>) {
        out.push(ComponentAccess::of::<T>(true, false));
    }
}

impl<T: Component> QueryFilter for Changed<T> {
    fn matches_archetype(types: &[TypeId]) -> bool {
        With::<T>::matches_archetype(types)
    }

    fn row_mask(fetcher: &Fetcher<'_>, last_run: Tick) -> Option<Vec<bool>> {
        tick_mask::<T>(fetcher, last_run, |t| &t.changed)
    }

    fn access(out: &mut Vec<ComponentAccess>) {
        out.push(ComponentAccess::of::<T>(true, false));
    }
}

impl QueryFilter for () {
    fn matches_archetype(_: &[TypeId]) -> bool {
        true
    }

    fn row_mask(_: &Fetcher<'_>, _: Tick) -> Option<Vec<bool>> {
        None
    }
}

/// Combines two row masks: a row passes if it passes both.
fn and_masks(a: Option<Vec<bool>>, b: Option<Vec<bool>>) -> Option<Vec<bool>> {
    match (a, b) {
        (Some(mut a), Some(b)) => {
            a.iter_mut().zip(b).for_each(|(a, b)| *a &= b);
            Some(a)
        }
        (a, None) => a,
        (None, b) => b,
    }
}

macro_rules! impl_filter_tuple {
    ($($name:ident),+) => {
        impl<$($name: QueryFilter),+> QueryFilter for ($($name,)+) {
            fn matches_archetype(types: &[TypeId]) -> bool {
                $($name::matches_archetype(types))&&+
            }

            fn row_mask(fetcher: &Fetcher<'_>, last_run: Tick) -> Option<Vec<bool>> {
                let mask = None;
                $(let mask = and_masks(mask, $name::row_mask(fetcher, last_run));)+
                mask
            }

            fn access(out: &mut Vec<ComponentAccess>) {
                $($name::access(out);)+
            }
        }
    };
}

impl_filter_tuple!(A);
impl_filter_tuple!(A, B);
impl_filter_tuple!(A, B, C);
impl_filter_tuple!(A, B, C, D);
