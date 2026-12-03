use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use tessaly_jobs::JobSystem;

use crate::{Entity, NoSuchEntity, Schedule, World};

#[derive(Debug, PartialEq, Clone, Copy)]
struct Pos(f32);
#[derive(Debug, PartialEq, Clone, Copy)]
struct Vel(f32);
#[derive(Debug, PartialEq)]
struct Name(&'static str);

/// Counts how many times it was dropped.
struct Tracked(Arc<AtomicUsize>);

impl Drop for Tracked {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::Relaxed);
    }
}

#[test]
fn spawn_and_get() {
    let mut world = World::new();
    let a = world.spawn((Pos(1.0), Vel(2.0)));
    let b = world.spawn((Pos(3.0),));
    assert_eq!(world.len(), 2);
    assert_eq!(world.get::<Pos>(a), Some(&Pos(1.0)));
    assert_eq!(world.get::<Vel>(a), Some(&Vel(2.0)));
    assert_eq!(world.get::<Vel>(b), None);
    assert!(world.has::<Pos>(b));
    world.get_mut::<Pos>(b).unwrap().0 = 4.0;
    assert_eq!(world.get::<Pos>(b), Some(&Pos(4.0)));
}

#[test]
fn bundle_order_does_not_matter() {
    let mut world = World::new();
    world.spawn((Pos(1.0), Vel(1.0)));
    world.spawn((Vel(1.0), Pos(1.0)));
    // The empty archetype plus one for {Pos, Vel}.
    assert_eq!(world.archetype_count(), 2);
}

#[test]
#[should_panic(expected = "appears twice in a bundle")]
fn duplicate_bundle_type_panics() {
    World::new().spawn((Pos(1.0), Pos(2.0)));
}

#[test]
fn despawn_reuses_index_with_new_generation() {
    let mut world = World::new();
    let a = world.spawn((Pos(1.0),));
    let b = world.spawn((Pos(2.0),));
    assert!(world.despawn(a));
    assert!(!world.despawn(a));
    assert!(!world.contains(a));
    assert_eq!(world.get::<Pos>(a), None);
    // `b` was moved into `a`'s row and must still be found.
    assert_eq!(world.get::<Pos>(b), Some(&Pos(2.0)));
    let c = world.spawn((Pos(3.0),));
    assert_eq!(c.index(), a.index());
    assert_ne!(c.generation(), a.generation());
    assert_eq!(world.get::<Pos>(a), None);
    assert_eq!(Entity::from_bits(c.to_bits()), c);
}

#[test]
fn insert_and_remove_move_between_archetypes() {
    let mut world = World::new();
    let a = world.spawn((Pos(1.0),));
    let b = world.spawn((Pos(2.0),));
    world.insert(a, Vel(5.0)).unwrap();
    assert_eq!(world.get::<Pos>(a), Some(&Pos(1.0)));
    assert_eq!(world.get::<Vel>(a), Some(&Vel(5.0)));
    assert_eq!(world.get::<Pos>(b), Some(&Pos(2.0)));

    // Replacing does not move.
    world.insert(a, Vel(6.0)).unwrap();
    assert_eq!(world.get::<Vel>(a), Some(&Vel(6.0)));

    assert_eq!(world.remove::<Vel>(a), Some(Vel(6.0)));
    assert_eq!(world.remove::<Vel>(a), None);
    assert_eq!(world.get::<Pos>(a), Some(&Pos(1.0)));

    assert_eq!(world.remove::<Pos>(b), Some(Pos(2.0)));
    assert!(world.contains(b));
    world.despawn(b);
    assert_eq!(world.insert(b, Pos(0.0)), Err(NoSuchEntity(b)));
}

#[test]
fn components_are_dropped_exactly_once() {
    let drops = Arc::new(AtomicUsize::new(0));
    {
        let mut world = World::new();
        let a = world.spawn((Tracked(Arc::clone(&drops)), Pos(0.0)));
        let b = world.spawn((Tracked(Arc::clone(&drops)), Pos(0.0)));
        let c = world.spawn((Tracked(Arc::clone(&drops)),));
        world.insert(a, Vel(0.0)).unwrap(); // moves, no drop
        world.remove::<Pos>(b).unwrap(); // moves, no drop of Tracked
        assert_eq!(drops.load(Ordering::Relaxed), 0);
        world.despawn(c);
        assert_eq!(drops.load(Ordering::Relaxed), 1);
        let removed = world.remove::<Tracked>(a).unwrap();
        assert_eq!(drops.load(Ordering::Relaxed), 1);
        drop(removed);
        assert_eq!(drops.load(Ordering::Relaxed), 2);
    }
    assert_eq!(drops.load(Ordering::Relaxed), 3);
}

#[test]
fn queries_span_archetypes() {
    let mut world = World::new();
    let a = world.spawn((Pos(0.0), Vel(1.0)));
    let b = world.spawn((Pos(0.0), Vel(2.0), Name("b")));
    let c = world.spawn((Pos(7.0),));

    for (p, v) in world.query_mut::<(&mut Pos, &Vel)>() {
        p.0 += v.0;
    }
    assert_eq!(world.get::<Pos>(a), Some(&Pos(1.0)));
    assert_eq!(world.get::<Pos>(b), Some(&Pos(2.0)));
    assert_eq!(world.get::<Pos>(c), Some(&Pos(7.0)));

    assert_eq!(world.query::<&Pos>().len(), 3);
    assert_eq!(world.query::<(&Pos, &Vel)>().len(), 2);

    let mut named: Vec<(Entity, Option<&Name>)> = world
        .query::<(Entity, Option<&Name>)>()
        .into_iter()
        .collect();
    named.sort_by_key(|(e, _)| *e);
    assert_eq!(named, [(a, None), (b, Some(&Name("b"))), (c, None)]);

    for v in world.query_mut::<Option<&mut Vel>>().into_iter().flatten() {
        v.0 = 0.0;
    }
    assert_eq!(world.get::<Vel>(b), Some(&Vel(0.0)));
}

#[test]
#[should_panic(expected = "appears twice in a query")]
fn duplicate_query_type_panics() {
    let mut world = World::new();
    world.spawn((Pos(0.0),));
    let _ = world.query_mut::<(&Pos, &mut Pos)>();
}

#[test]
fn par_for_each_visits_every_entity() {
    let jobs = JobSystem::new(3);
    let mut world = World::new();
    for i in 0..10_000 {
        if i % 3 == 0 {
            world.spawn((Pos(0.0), Vel(1.0), Name("x")));
        } else {
            world.spawn((Pos(0.0), Vel(1.0)));
        }
    }
    let visited = AtomicUsize::new(0);
    world
        .query_mut::<(&mut Pos, &Vel)>()
        .par_for_each(&jobs, 128, |(p, v)| {
            p.0 += v.0;
            visited.fetch_add(1, Ordering::Relaxed);
        });
    assert_eq!(visited.load(Ordering::Relaxed), 10_000);
    assert!(world.query::<&Pos>().into_iter().all(|p| p.0 == 1.0));
}

#[test]
fn resources() {
    let mut world = World::new();
    assert_eq!(world.insert_resource(5u32), None);
    assert_eq!(world.insert_resource(6u32), Some(5));
    *world.resource_mut::<u32>().unwrap() += 1;
    assert_eq!(world.resource::<u32>(), Some(&7));
    assert_eq!(world.remove_resource::<u32>(), Some(7));
    assert_eq!(world.resource::<u32>(), None);
}

#[test]
fn schedule_runs_systems_in_order() {
    let mut world = World::new();
    world.insert_resource(Vec::<&'static str>::new());
    let mut schedule = Schedule::new();
    schedule
        .add_system(|w| w.resource_mut::<Vec<&str>>().unwrap().push("first"))
        .add_system(|w| w.resource_mut::<Vec<&str>>().unwrap().push("second"));
    schedule.run(&mut world);
    assert_eq!(world.resource::<Vec<&str>>().unwrap(), &["first", "second"]);
}

#[test]
fn spawn_empty_bundle() {
    let mut world = World::new();
    let e = world.spawn(());
    assert!(world.contains(e));
    world.insert(e, Pos(1.0)).unwrap();
    assert_eq!(world.query::<Entity>().len(), 1);
}
