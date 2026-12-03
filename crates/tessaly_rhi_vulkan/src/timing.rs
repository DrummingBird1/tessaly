//! GPU timings from timestamp queries.
//!
//! Each frame slot owns a query pool. Named regions (debug labels, which the
//! render graph opens for every pass, and the whole frame) write a timestamp
//! at their start and end. The results are read when the slot is reused,
//! after the GPU has finished it, so reading never waits.

use std::cell::RefCell;

use ash::vk;
use tessaly_rhi::GpuTiming;

/// Timestamps per frame: a start and an end for up to half as many regions.
pub(crate) const MAX_QUERIES: u32 = 512;

struct Region {
    name: String,
    depth: u32,
    begin: u32,
    end: Option<u32>,
}

/// The regions recorded in one frame.
#[derive(Default)]
pub(crate) struct Regions {
    regions: Vec<Region>,
    /// Indices into `regions` of the regions still open.
    open: Vec<usize>,
    next_query: u32,
}

impl Regions {
    /// Opens a region. Returns the query to write the start timestamp to,
    /// or `None` when the pool is full (the region is then not timed).
    pub(crate) fn begin(&mut self, name: &str) -> Option<u32> {
        // Keep room for the end timestamps of every open region.
        if self.next_query + self.open.len() as u32 + 2 > MAX_QUERIES {
            return None;
        }
        let query = self.next_query;
        self.next_query += 1;
        self.open.push(self.regions.len());
        self.regions.push(Region {
            name: name.to_owned(),
            depth: self.open.len() as u32 - 1,
            begin: query,
            end: None,
        });
        Some(query)
    }

    /// Closes the innermost open region. Returns the query to write the end
    /// timestamp to, or `None` if no timed region is open.
    pub(crate) fn end(&mut self) -> Option<u32> {
        let index = self.open.pop()?;
        let query = self.next_query;
        self.next_query += 1;
        self.regions[index].end = Some(query);
        Some(query)
    }

    /// Number of queries written.
    pub(crate) fn query_count(&self) -> u32 {
        self.next_query
    }

    /// Turns the timestamps of this frame's queries into timings, then
    /// forgets the regions. `period` is the length of a timestamp tick in
    /// nanoseconds; `valid_bits` the number of meaningful bits.
    pub(crate) fn resolve(
        &mut self,
        timestamps: &[u64],
        period: f32,
        valid_bits: u32,
    ) -> Vec<GpuTiming> {
        let mask = if valid_bits >= 64 {
            u64::MAX
        } else {
            (1u64 << valid_bits) - 1
        };
        let timings = self
            .regions
            .iter()
            .filter_map(|region| {
                let begin = *timestamps.get(region.begin as usize)? & mask;
                let end = *timestamps.get(region.end? as usize)? & mask;
                let ticks = end.wrapping_sub(begin) & mask;
                Some(GpuTiming {
                    name: region.name.clone(),
                    depth: region.depth,
                    milliseconds: ticks as f64 * f64::from(period) / 1e6,
                })
            })
            .collect();
        self.clear();
        timings
    }

    /// Forgets the regions without resolving them.
    pub(crate) fn clear(&mut self) {
        self.regions.clear();
        self.open.clear();
        self.next_query = 0;
    }
}

/// Timestamp queries of one frame slot.
pub(crate) struct FrameQueries {
    pub(crate) pool: vk::QueryPool,
    pub(crate) regions: RefCell<Regions>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nested_regions_resolve_in_order() {
        let mut regions = Regions::default();
        assert_eq!(regions.begin("frame"), Some(0));
        assert_eq!(regions.begin("shadows"), Some(1));
        assert_eq!(regions.end(), Some(2));
        assert_eq!(regions.begin("scene"), Some(3));
        assert_eq!(regions.end(), Some(4));
        assert_eq!(regions.end(), Some(5));
        // An unbalanced end is ignored.
        assert_eq!(regions.end(), None);
        let timings = regions.resolve(&[100, 110, 130, 130, 190, 200], 1000.0, 64);
        let summary: Vec<_> = timings
            .iter()
            .map(|t| (t.name.as_str(), t.depth, t.milliseconds))
            .collect();
        assert_eq!(
            summary,
            [("frame", 0, 0.1), ("shadows", 1, 0.02), ("scene", 1, 0.06)]
        );
        assert_eq!(regions.query_count(), 0);
    }

    #[test]
    fn full_pools_stop_timing_but_stay_balanced() {
        let mut regions = Regions::default();
        let mut timed = 0;
        for _ in 0..MAX_QUERIES {
            if regions.begin("pass").is_some() {
                timed += 1;
                assert!(regions.end().is_some());
            }
        }
        assert!(timed > 0);
        assert!(regions.query_count() <= MAX_QUERIES);
    }

    #[test]
    fn regions_left_open_are_dropped_and_counters_wrap() {
        let mut regions = Regions::default();
        regions.begin("open");
        regions.begin("closed");
        regions.end();
        // A 32-bit counter that wrapped between the two timestamps.
        let timings = regions.resolve(&[0, u64::from(u32::MAX) - 9, 10], 1.0, 32);
        assert_eq!(timings.len(), 1);
        assert_eq!(timings[0].milliseconds, 20.0 / 1e6);
    }
}
