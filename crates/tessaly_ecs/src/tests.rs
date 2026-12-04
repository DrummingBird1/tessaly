use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use tessaly_jobs::JobSystem;

use crate::{
    Added, Changed, Entity, EventCursor, Events, NoSuchEntity, Schedule, System, With, Without,
    World,
};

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

    for (mut p, v) in world.query_mut::<(&mut Pos, &Vel)>() {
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

    for mut v in world.query_mut::<Option<&mut Vel>>().into_iter().flatten() {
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
        .par_for_each(&jobs, 128, |(mut p, v)| {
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

fn sorted<T: Ord>(mut items: Vec<T>) -> Vec<T> {
    items.sort();
    items
}

#[test]
fn with_and_without_filters() {
    let mut world = World::new();
    let a = world.spawn((Pos(0.0), Vel(1.0)));
    let b = world.spawn((Pos(0.0),));
    let c = world.spawn((Pos(0.0), Vel(1.0), Name("c")));
    let with: Vec<Entity> = world
        .query_filtered::<Entity, With<Vel>>()
        .into_iter()
        .collect();
    assert_eq!(sorted(with), sorted(vec![a, c]));
    let without: Vec<Entity> = world
        .query_filtered::<Entity, (With<Pos>, Without<Name>)>()
        .into_iter()
        .collect();
    assert_eq!(sorted(without), sorted(vec![a, b]));
}

#[test]
fn changed_sees_writes_through_mut_only() {
    let mut world = World::new();
    let a = world.spawn((Pos(0.0), Vel(1.0)));
    let b = world.spawn((Pos(0.0), Vel(0.0)));
    // Outside a schedule, everything added since tick 0 counts as changed.
    assert_eq!(world.query_filtered::<&Pos, Changed<Pos>>().len(), 2);

    world.clear_trackers();
    assert_eq!(world.query_filtered::<&Pos, Changed<Pos>>().len(), 0);

    for (mut p, v) in world.query_mut::<(&mut Pos, &Vel)>() {
        // Reading does not count; only the entity that moves is changed.
        if v.0 != 0.0 {
            p.0 += v.0;
        }
    }
    let changed: Vec<Entity> = world
        .query_filtered::<Entity, Changed<Pos>>()
        .into_iter()
        .collect();
    assert_eq!(changed, [a]);

    world.clear_trackers();
    world.get_mut::<Pos>(b).unwrap().0 = 5.0;
    world.insert(a, Vel(2.0)).unwrap();
    let changed: Vec<Entity> = world
        .query_filtered::<Entity, Changed<Pos>>()
        .into_iter()
        .collect();
    assert_eq!(changed, [b]);
    assert_eq!(world.query_filtered::<&Vel, Changed<Vel>>().len(), 1);
}

#[test]
fn added_survives_archetype_moves() {
    let mut world = World::new();
    let a = world.spawn((Pos(0.0),));
    world.clear_trackers();
    let b = world.spawn((Pos(1.0),));
    // Adding a component moves `a` to another archetype; its Pos keeps its
    // old ticks.
    world.insert(a, Vel(1.0)).unwrap();
    let added: Vec<Entity> = world
        .query_filtered::<Entity, Added<Pos>>()
        .into_iter()
        .collect();
    assert_eq!(added, [b]);
    let added: Vec<Entity> = world
        .query_filtered::<Entity, Added<Vel>>()
        .into_iter()
        .collect();
    assert_eq!(added, [a]);
}

#[test]
fn filtered_par_for_each_visits_only_changed() {
    let jobs = JobSystem::new(3);
    let mut world = World::new();
    let entities: Vec<Entity> = (0..1000)
        .map(|_| world.spawn((Pos(0.0), Vel(1.0))))
        .collect();
    world.clear_trackers();
    for e in entities.iter().step_by(10) {
        world.get_mut::<Pos>(*e).unwrap().0 = 1.0;
    }
    let visited = AtomicUsize::new(0);
    world
        .query_filtered_mut::<(&mut Vel, &Pos), Changed<Pos>>()
        .par_for_each(&jobs, 7, |(mut v, p)| {
            assert_eq!(p.0, 1.0);
            v.0 = 0.0;
            visited.fetch_add(1, Ordering::Relaxed);
        });
    assert_eq!(visited.load(Ordering::Relaxed), 100);
}

#[test]
fn schedules_track_changes_per_system() {
    #[derive(Default)]
    struct Seen(Vec<usize>);

    let mut world = World::new();
    world.insert_resource(Seen::default());
    let e = world.spawn((Pos(0.0),));
    let mut schedule = Schedule::new();
    let mut runs = 0;
    schedule.add_system(move |world: &mut World| {
        runs += 1;
        // The writer moves the entity on the first and third runs.
        if runs != 2 {
            world.get_mut::<Pos>(e).unwrap().0 += 1.0;
        }
    });
    schedule.add_system(|world: &mut World| {
        let n = world.query_filtered::<&Pos, Changed<Pos>>().len();
        world.resource_mut::<Seen>().unwrap().0.push(n);
    });
    for _ in 0..3 {
        schedule.run(&mut world);
    }
    assert_eq!(world.resource::<Seen>().unwrap().0, [1, 0, 1]);
}

#[test]
fn events_live_for_two_runs() {
    struct Hit(u32);

    let mut world = World::new();
    world.add_event::<Hit>();
    let mut cursor = EventCursor::<Hit>::default();

    world.send_event(Hit(1));
    world.update_events();
    world.send_event(Hit(2));
    let read: Vec<u32> = cursor
        .read(world.resource::<Events<Hit>>().unwrap())
        .map(|h| h.0)
        .collect();
    assert_eq!(read, [1, 2]);

    world.update_events();
    world.send_event(Hit(3));
    let read: Vec<u32> = cursor
        .read(world.resource::<Events<Hit>>().unwrap())
        .map(|h| h.0)
        .collect();
    assert_eq!(read, [3]);

    // A reader that was away for two runs misses the dropped events.
    let mut late = EventCursor::<Hit>::default();
    world.update_events();
    world.update_events();
    world.send_event(Hit(4));
    let read: Vec<u32> = late
        .read(world.resource::<Events<Hit>>().unwrap())
        .map(|h| h.0)
        .collect();
    assert_eq!(read, [4]);

    let drained: Vec<u32> = world
        .resource_mut::<Events<Hit>>()
        .unwrap()
        .drain()
        .map(|h| h.0)
        .collect();
    assert_eq!(drained, [4]);
    assert_eq!(
        cursor
            .read(world.resource::<Events<Hit>>().unwrap())
            .count(),
        0
    );
}

fn integrate() -> System {
    System::new("integrate", |ctx| {
        for (mut p, v) in ctx.query::<(&mut Pos, &Vel)>() {
            p.0 += v.0;
        }
    })
    .writes::<Pos>()
    .reads::<Vel>()
}

#[test]
fn stages_group_systems_without_conflicts() {
    let mut schedule = Schedule::new();
    schedule
        .add(integrate())
        .add(System::new("names", |_| {}).reads::<Name>())
        // Reads what `integrate` writes: a new stage, which `damp` joins.
        .add(System::new("read positions", |_| {}).reads::<Pos>())
        .add(System::new("damp", |_| {}).writes::<Vel>())
        .add_system(|_: &mut World| {})
        .add(System::new("after", |_| {}).reads::<Pos>());
    let stages: Vec<usize> = schedule.stages().iter().map(Vec::len).collect();
    assert_eq!(stages, [2, 2, 1, 1]);
}

#[test]
fn parallel_schedule_matches_sequential() {
    #[derive(Default)]
    struct Total(f32);

    let build = || {
        let mut schedule = Schedule::new();
        schedule
            .add(integrate())
            .add(
                System::new("count names", |ctx| {
                    let n = ctx.query::<&Name>().len();
                    ctx.resource_mut::<Total>().unwrap().0 += n as f32;
                })
                .reads::<Name>()
                .writes_resource::<Total>(),
            )
            .add(
                System::new("sum", |ctx| {
                    let sum: f32 = ctx.query::<&Pos>().into_iter().map(|p| p.0).sum();
                    ctx.resource_mut::<Total>().unwrap().0 += sum;
                })
                .reads::<Pos>()
                .writes_resource::<Total>(),
            );
        schedule
    };
    let world = || {
        let mut world = World::new();
        world.insert_resource(Total::default());
        for i in 0..100 {
            world.spawn((Pos(i as f32), Vel(1.0)));
            if i % 2 == 0 {
                world.spawn((Pos(0.0), Vel(0.5), Name("n")));
            }
        }
        world
    };
    let jobs = JobSystem::new(3);
    let (mut a, mut b) = (world(), world());
    let (mut sa, mut sb) = (build(), build());
    for _ in 0..3 {
        sa.run(&mut a);
        sb.run_parallel(&mut b, &jobs);
    }
    assert_eq!(
        a.resource::<Total>().unwrap().0,
        b.resource::<Total>().unwrap().0
    );
    assert!(a.resource::<Total>().unwrap().0 > 0.0);
}

#[test]
fn systems_in_one_stage_run_at_the_same_time() {
    use std::sync::mpsc;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    // Each system signals the other and waits for its signal. Run one after
    // the other, the first would time out.
    let (to_b, from_a) = mpsc::channel::<()>();
    let (to_a, from_b) = mpsc::channel::<()>();
    let from_a = Arc::new(Mutex::new(from_a));
    let from_b = Arc::new(Mutex::new(from_b));
    let met = Arc::new(AtomicUsize::new(0));
    let mut schedule = Schedule::new();
    let (met_a, met_b) = (met.clone(), met.clone());
    schedule
        .add(
            System::new("a", move |_| {
                to_b.send(()).unwrap();
                if from_b
                    .lock()
                    .unwrap()
                    .recv_timeout(Duration::from_secs(10))
                    .is_ok()
                {
                    met_a.fetch_add(1, Ordering::SeqCst);
                }
            })
            .writes::<Pos>(),
        )
        .add(
            System::new("b", move |_| {
                to_a.send(()).unwrap();
                if from_a
                    .lock()
                    .unwrap()
                    .recv_timeout(Duration::from_secs(10))
                    .is_ok()
                {
                    met_b.fetch_add(1, Ordering::SeqCst);
                }
            })
            .writes::<Vel>(),
        );
    assert_eq!(schedule.stages().len(), 1);
    let jobs = JobSystem::new(2);
    schedule.run_parallel(&mut World::new(), &jobs);
    assert_eq!(met.load(Ordering::SeqCst), 2);
}

#[test]
#[should_panic(expected = "system `sneaky` writes component")]
fn undeclared_access_panics() {
    let mut schedule = Schedule::new();
    schedule.add(
        System::new("sneaky", |ctx| {
            for mut p in ctx.query::<&mut Pos>() {
                p.0 = 0.0;
            }
        })
        .reads::<Pos>(),
    );
    let mut world = World::new();
    world.spawn((Pos(1.0),));
    schedule.run(&mut world);
}

#[test]
fn commands_apply_after_the_stage() {
    let mut world = World::new();
    let old = world.spawn((Pos(1.0), Vel(0.0)));
    let mut schedule = Schedule::new();
    schedule.add(
        System::new("spawner", move |ctx| {
            let n = ctx.query::<&Pos>().len();
            let mut commands = ctx.commands();
            let child = commands.spawn((Pos(n as f32), Name("new")));
            commands.insert(child, Vel(2.0));
            commands.despawn(old);
            commands.remove::<Vel>(old);
        })
        .reads::<Pos>(),
    );
    schedule.run(&mut world);
    assert!(!world.contains(old));
    let spawned: Vec<(f32, f32)> = world
        .query::<(&Pos, &Vel, &Name)>()
        .into_iter()
        .map(|(p, v, _)| (p.0, v.0))
        .collect();
    assert_eq!(spawned, [(1.0, 2.0)]);
    // The second run spawns another entity; `old` is already gone.
    schedule.run(&mut world);
    assert_eq!(world.len(), 2);
}

#[test]
fn parallel_systems_see_their_own_changes() {
    #[derive(Default)]
    struct Seen(Vec<usize>);

    let mut world = World::new();
    world.insert_resource(Seen::default());
    let e = world.spawn((Pos(0.0),));
    let mut schedule = Schedule::new();
    let mut runs = 0;
    schedule.add_system(move |world: &mut World| {
        runs += 1;
        if runs != 2 {
            world.get_mut::<Pos>(e).unwrap().0 += 1.0;
        }
    });
    schedule.add(
        System::new("observer", |ctx| {
            let n = ctx.query_filtered::<&Pos, Changed<Pos>>().len();
            ctx.resource_mut::<Seen>().unwrap().0.push(n);
        })
        .reads::<Pos>()
        .writes_resource::<Seen>(),
    );
    let jobs = JobSystem::new(2);
    for _ in 0..3 {
        schedule.run_parallel(&mut world, &jobs);
    }
    assert_eq!(world.resource::<Seen>().unwrap().0, [1, 0, 1]);
}

#[test]
fn systems_send_and_read_events() {
    struct Ping(u32);

    let mut world = World::new();
    world.add_event::<Ping>();
    world.insert_resource(0u32);
    let mut schedule = Schedule::new();
    let mut cursor = EventCursor::<Ping>::default();
    schedule
        .add(System::new("send", |ctx| ctx.send_event(Ping(2))).sends_events::<Ping>())
        .add(
            System::new("read", move |ctx| {
                let sum: u32 = cursor
                    .read(ctx.events::<Ping>().unwrap())
                    .map(|p| p.0)
                    .sum();
                *ctx.resource_mut::<u32>().unwrap() += sum;
            })
            .reads_events::<Ping>()
            .writes_resource::<u32>(),
        );
    for _ in 0..3 {
        schedule.run(&mut world);
    }
    assert_eq!(*world.resource::<u32>().unwrap(), 6);
}

#[test]
fn writes_between_runs_count_as_changes() {
    let mut world = World::new();
    world.insert_resource(Vec::<usize>::new());
    let e = world.spawn((Pos(0.0),));
    let mut schedule = Schedule::new();
    schedule.add_system(|world: &mut World| {
        let n = world.query_filtered::<&Pos, Changed<Pos>>().len();
        world.resource_mut::<Vec<usize>>().unwrap().push(n);
    });
    schedule.run(&mut world);
    schedule.run(&mut world);
    // Written outside the schedule, between two runs.
    world.get_mut::<Pos>(e).unwrap().0 = 1.0;
    schedule.run(&mut world);
    assert_eq!(*world.resource::<Vec<usize>>().unwrap(), [1, 0, 1]);
}

mod hierarchy {
    use tessaly_math::{Transform, Vec3};

    use crate::{
        Children, GlobalTransform, HierarchyError, Parent, Schedule, System, World,
        propagate_transforms,
    };

    fn at(x: f32) -> Transform {
        Transform::from_translation(Vec3::new(x, 0.0, 0.0))
    }

    fn global_x(world: &World, e: crate::Entity) -> f32 {
        world.get::<GlobalTransform>(e).unwrap().0.w_axis.x
    }

    #[test]
    fn set_parent_keeps_both_sides_in_step() {
        let mut world = World::new();
        let a = world.spawn(());
        let b = world.spawn(());
        let c = world.spawn(());
        world.set_parent(c, a).unwrap();
        assert_eq!(world.get::<Parent>(c).unwrap().get(), a);
        assert_eq!(world.get::<Children>(a).unwrap().as_slice(), [c]);

        // Moving to another parent leaves the old one.
        world.set_parent(c, b).unwrap();
        assert!(world.get::<Children>(a).is_none());
        assert_eq!(world.get::<Children>(b).unwrap().as_slice(), [c]);

        assert_eq!(world.set_parent(b, c), Err(HierarchyError::Cycle));
        assert_eq!(world.set_parent(b, b), Err(HierarchyError::Cycle));
        assert_eq!(world.remove_parent(c), Some(b));
        assert!(!world.has::<Children>(b) && !world.has::<Parent>(c));
    }

    #[test]
    fn despawn_detaches_and_despawn_recursive_removes_subtrees() {
        let mut world = World::new();
        let root = world.spawn(());
        let mid = world.spawn(());
        let leaf = world.spawn(());
        let other = world.spawn(());
        world.set_parent(mid, root).unwrap();
        world.set_parent(leaf, mid).unwrap();
        world.set_parent(other, root).unwrap();

        world.despawn(mid);
        assert_eq!(world.get::<Children>(root).unwrap().as_slice(), [other]);
        assert!(world.contains(leaf) && !world.has::<Parent>(leaf));

        world.set_parent(leaf, other).unwrap();
        assert!(world.despawn_recursive(root));
        assert!(world.is_empty());
    }

    #[test]
    fn transforms_propagate_from_the_roots() {
        let mut world = World::new();
        let root = world.spawn((at(1.0),));
        let child = world.spawn((at(2.0),));
        let grandchild = world.spawn((at(4.0),));
        world.set_parent(child, root).unwrap();
        world.set_parent(grandchild, child).unwrap();
        propagate_transforms(&mut world);
        assert_eq!(global_x(&world, grandchild), 7.0);

        // Only the moved subtree is recomputed.
        let mut schedule = Schedule::new();
        schedule.add_system(propagate_transforms);
        schedule.run(&mut world);
        world.clear_trackers();
        world.get_mut::<Transform>(child).unwrap().translation.x = 3.0;
        schedule.run(&mut world);
        assert_eq!(global_x(&world, grandchild), 8.0);
        assert_eq!(global_x(&world, root), 1.0);

        // A detached child becomes a root.
        world.remove_parent(child);
        schedule.run(&mut world);
        assert_eq!(global_x(&world, child), 3.0);
        assert_eq!(global_x(&world, grandchild), 7.0);
    }

    #[test]
    fn untouched_subtrees_are_not_rewritten() {
        let mut world = World::new();
        let a = world.spawn((at(1.0),));
        let b = world.spawn((at(2.0),));
        let mut schedule = Schedule::new();
        schedule.add_system(propagate_transforms);
        schedule.add(
            System::new("observe", |ctx| {
                let n = ctx
                    .query_filtered::<&GlobalTransform, crate::Changed<GlobalTransform>>()
                    .len();
                *ctx.resource_mut::<usize>().unwrap() = n;
            })
            .reads::<GlobalTransform>()
            .writes_resource::<usize>(),
        );
        world.insert_resource(0usize);
        schedule.run(&mut world);
        assert_eq!(*world.resource::<usize>().unwrap(), 2);
        world.get_mut::<Transform>(a).unwrap().translation.y = 1.0;
        schedule.run(&mut world);
        assert_eq!(*world.resource::<usize>().unwrap(), 1);
        assert_eq!(global_x(&world, b), 2.0);
    }

    #[test]
    fn commands_build_hierarchies() {
        let mut world = World::new();
        let mut schedule = Schedule::new();
        let mut done = false;
        schedule.add(System::new("build", move |ctx| {
            if !done {
                done = true;
                let mut commands = ctx.commands();
                let parent = commands.spawn((at(10.0),));
                let child = commands.spawn((at(1.0),));
                commands.set_parent(child, parent);
            }
        }));
        schedule.add_system(propagate_transforms);
        schedule.run(&mut world);
        let child = world
            .query::<(crate::Entity, &Parent)>()
            .into_iter()
            .next()
            .unwrap()
            .0;
        assert_eq!(global_x(&world, child), 11.0);
    }
}

mod scenes {
    use serde::{Deserialize, Serialize};
    use tessaly_math::{Transform, Vec3};

    use crate::{
        Children, Entity, MapEntities, Parent, SceneError, SceneRegistry, StableId, World,
    };

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    struct Health {
        current: u32,
        max: u32,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    struct Target(Entity);

    impl MapEntities for Target {
        fn map_entities(&mut self, map: &mut dyn FnMut(Entity) -> Entity) {
            self.0 = map(self.0);
        }
    }

    /// Not registered, so not saved.
    struct Scratch;

    fn registry() -> SceneRegistry {
        let mut registry = SceneRegistry::new();
        registry
            .register::<Health>("game::Health")
            .register_with_entities::<Target>("game::Target");
        registry
    }

    fn world() -> (World, Entity, Entity) {
        let mut world = World::new();
        let hero = world.spawn((
            Transform::from_translation(Vec3::new(1.0, 2.0, 3.0)),
            Health {
                current: 7,
                max: 10,
            },
        ));
        let sword = world.spawn((Transform::IDENTITY, Scratch));
        world.set_parent(sword, hero).unwrap();
        let enemy = world.spawn((Health { current: 3, max: 3 }, Target(hero)));
        world.spawn((Scratch,));
        let _ = enemy;
        (world, hero, sword)
    }

    #[test]
    fn scenes_round_trip() {
        let registry = registry();
        let (mut world, hero, sword) = world();
        let text = world.save_scene(&registry).unwrap();
        assert!(text.contains("\"game::Health\""), "{text}");
        assert!(!text.contains("Scratch"));

        let mut loaded = World::new();
        let entities = loaded.load_scene(&registry, &text).unwrap();
        assert_eq!(entities.len(), 3);
        let by_id = |world: &World, id: StableId| {
            world
                .query::<(Entity, &StableId)>()
                .into_iter()
                .find(|(_, s)| **s == id)
                .unwrap()
                .0
        };
        let hero_id = *world.get::<StableId>(hero).unwrap();
        let sword_id = *world.get::<StableId>(sword).unwrap();
        let new_hero = by_id(&loaded, hero_id);
        let new_sword = by_id(&loaded, sword_id);
        assert_eq!(
            loaded.get::<Health>(new_hero),
            Some(&Health {
                current: 7,
                max: 10
            })
        );
        assert_eq!(
            loaded.get::<Transform>(new_hero).unwrap().translation,
            Vec3::new(1.0, 2.0, 3.0)
        );
        // The hierarchy is rebuilt on both sides.
        assert_eq!(loaded.get::<Parent>(new_sword).unwrap().get(), new_hero);
        assert_eq!(
            loaded.get::<Children>(new_hero).unwrap().as_slice(),
            [new_sword]
        );
        // Entity references point to the loaded entities.
        let target = loaded.query::<&Target>().into_iter().next().unwrap().0;
        assert_eq!(target, new_hero);

        // Saving the loaded world gives the same text.
        assert_eq!(loaded.save_scene(&registry).unwrap(), text);
    }

    #[test]
    fn stable_ids_survive_saves() {
        let registry = registry();
        let (mut world, hero, _) = world();
        let first = world.save_scene(&registry).unwrap();
        let id = *world.get::<StableId>(hero).unwrap();
        world.spawn((Health { current: 1, max: 1 },));
        let second = world.save_scene(&registry).unwrap();
        assert_eq!(*world.get::<StableId>(hero).unwrap(), id);
        // The new entity is added after the others, and the text of the
        // old ones is unchanged.
        let first_entities = &first[..first.rfind(']').unwrap()];
        assert!(
            second.starts_with(first_entities.trim_end()),
            "{first}
---
{second}"
        );
        assert!(second.contains("id: 4,"), "{second}");
    }

    #[test]
    fn load_errors() {
        let registry = registry();
        let unknown = r#"(entities: [(id: 1, components: {"game::Mana": 5})])"#;
        let err = World::new().load_scene(&registry, unknown).unwrap_err();
        assert!(matches!(err, SceneError::Parse(_)));
        assert!(err.to_string().contains("game::Mana"), "{err}");

        let bad_value =
            r#"(entities: [(id: 1, components: {"game::Health": (current: -1, max: 2)})])"#;
        assert!(World::new().load_scene(&registry, bad_value).is_err());

        let twice = r#"(entities: [(id: 1, components: {}), (id: 1, components: {})])"#;
        assert!(matches!(
            World::new().load_scene(&registry, twice),
            Err(SceneError::DuplicateId(1))
        ));

        // Loading the same scene twice into one world reuses its IDs.
        let mut world = World::new();
        let one = r#"(entities: [(id: 4, components: {"game::Health": (current: 1, max: 1)})])"#;
        world.load_scene(&registry, one).unwrap();
        assert!(matches!(
            world.load_scene(&registry, one),
            Err(SceneError::DuplicateId(4))
        ));
    }

    #[test]
    fn components_are_read_and_written_as_ron() {
        let registry = registry();
        let (mut world, hero, sword) = world();
        let text = registry
            .get_ron(&world, hero, "game::Health")
            .unwrap()
            .unwrap();
        assert_eq!(text, "(current:7,max:10)");
        registry
            .set_ron(&mut world, hero, "game::Health", "(current: 3, max: 10)")
            .unwrap();
        assert_eq!(world.get::<Health>(hero).map(|h| h.current), Some(3));
        // Entity references are stable IDs, as in saved scenes.
        world.insert(hero, StableId(42)).unwrap();
        let parent = registry
            .get_ron(&world, sword, "tessaly::Parent")
            .unwrap()
            .unwrap();
        assert_eq!(parent, "42");
        assert!(
            registry
                .get_ron(&world, sword, "game::Health")
                .unwrap()
                .is_none()
        );
        assert!(
            registry
                .set_ron(&mut world, hero, "game::Health", "(current: 1) trailing")
                .is_err()
        );
        assert!(
            registry
                .set_ron(&mut world, hero, "game::Unknown", "()")
                .is_err()
        );
    }

    #[test]
    fn components_are_read_and_written_as_values() {
        use crate::reflect::{Fields, Value};

        let registry = registry();
        let (mut world, hero, sword) = world();
        assert_eq!(
            registry.components_of(&world, hero),
            ["tessaly::Transform", "game::Health"]
        );
        assert_eq!(
            registry.components_of(&world, sword),
            ["tessaly::Transform", "tessaly::Parent"]
        );

        // Edit a field through the generic form.
        let mut health = registry
            .get_value(&world, hero, "game::Health")
            .unwrap()
            .unwrap();
        let Value::Struct {
            fields: Fields::Named(fields),
            ..
        } = &mut health
        else {
            panic!("{health:?}");
        };
        fields[0].1 = Value::U64(9);
        registry
            .set_value(&mut world, hero, "game::Health", &health)
            .unwrap();
        assert_eq!(
            world.get::<Health>(hero),
            Some(&Health {
                current: 9,
                max: 10
            })
        );

        // Entity references are stable IDs in values.
        world.save_scene(&registry).unwrap();
        let hero_id = world.get::<StableId>(hero).unwrap().0;
        let parent = registry
            .get_value(&world, sword, "tessaly::Parent")
            .unwrap()
            .unwrap();
        assert_eq!(parent, Value::U64(hero_id));
        let other = world.spawn((StableId(99), Transform::IDENTITY));
        registry
            .set_value(&mut world, sword, "tessaly::Parent", &Value::U64(99))
            .unwrap();
        assert_eq!(world.get::<Parent>(sword), Some(&Parent(other)));
        assert!(
            world
                .get::<Children>(other)
                .unwrap()
                .as_slice()
                .contains(&sword)
        );

        // Values of the wrong shape and unknown names are errors.
        assert!(
            registry
                .set_value(&mut world, hero, "game::Health", &Value::Bool(true))
                .is_err()
        );
        assert!(registry.get_value(&world, hero, "game::Mana").is_err());
        assert_eq!(
            registry.get_value(&world, sword, "game::Health").unwrap(),
            None
        );
    }

    #[test]
    fn components_are_added_and_removed_by_name() {
        let registry = registry();
        let (mut world, hero, sword) = world();
        assert!(registry.has_default("tessaly::Name"));
        assert!(!registry.has_default("game::Health"));

        registry
            .insert_default(&mut world, hero, "tessaly::Name")
            .unwrap();
        assert_eq!(
            world.get::<crate::Name>(hero),
            Some(&crate::Name::default())
        );
        // Without a `Default`, every field is zero.
        registry
            .insert_default(&mut world, sword, "game::Health")
            .unwrap();
        assert_eq!(
            world.get::<Health>(sword),
            Some(&Health { current: 0, max: 0 })
        );

        assert!(registry.remove(&mut world, sword, "tessaly::Parent"));
        assert!(!world.has::<Parent>(sword));
        assert!(
            world
                .get::<Children>(hero)
                .is_none_or(|c| c.as_slice().is_empty())
        );
        assert!(!registry.remove(&mut world, sword, "tessaly::Parent"));
        assert!(registry.remove(&mut world, hero, "game::Health"));
        assert!(!world.has::<Health>(hero));
    }

    #[test]
    fn names_are_saved() {
        let registry = registry();
        let mut world = World::new();
        world.spawn((crate::Name::new("Hero"),));
        let text = world.save_scene(&registry).unwrap();
        assert!(text.contains("\"tessaly::Name\": (\"Hero\")"), "{text}");
        let mut loaded = World::new();
        let entities = loaded.load_scene(&registry, &text).unwrap();
        assert_eq!(
            loaded
                .get::<crate::Name>(entities[0])
                .map(crate::Name::as_str),
            Some("Hero")
        );
    }

    #[test]
    fn enum_variants_are_listed_by_component() {
        #[derive(Debug, Serialize, Deserialize)]
        enum Shape {
            Ball(f32),
            Cube { side: f32 },
        }

        let mut registry = SceneRegistry::new();
        registry.register::<Shape>("game::Shape");
        let value = crate::reflect::to_value(&Shape::Ball(1.0)).unwrap();
        let found = registry.enum_variants("game::Shape", &value).unwrap();
        assert_eq!(found, [(vec![], &["Ball", "Cube"][..])]);
    }
}
