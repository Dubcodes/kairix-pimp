use std::{
    collections::HashMap,
    path::Path,
    time::{Duration, Instant},
};

const AVAILABLE_REFRESH_INTERVAL: Duration = Duration::from_secs(10);
const UNAVAILABLE_REFRESH_INTERVAL: Duration = Duration::from_secs(30);
const MAX_AVAILABILITY_RECORDS: usize = 100_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AvailabilityEntry {
    pub relative_path: String,
    pub available: bool,
}

#[derive(Clone, Debug)]
pub struct AvailabilityRequest {
    pub generation: u64,
    pub entries: Vec<(String, String)>,
}

#[derive(Clone, Debug)]
pub struct AvailabilityScan {
    pub generation: u64,
    pub observations: Vec<(String, bool)>,
    pub unavailable: usize,
    pub cancelled: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RefreshStart {
    Busy,
    Throttled,
    Started,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RefreshFinish {
    Applied { changed: bool },
    Cancelled,
    Stale,
}

#[derive(Default)]
pub struct AvailabilityState {
    generation: u64,
    entries: HashMap<String, AvailabilityEntry>,
    active_generation: Option<u64>,
    last_completed: Option<Instant>,
    last_unavailable: usize,
}

impl AvailabilityState {
    pub fn reconcile_catalogue<I>(&mut self, entries: I) -> HashMap<String, bool>
    where
        I: IntoIterator<Item = (String, String)>,
    {
        let next = entries
            .into_iter()
            .map(|(id, relative_path)| {
                let available = self
                    .entries
                    .get(&id)
                    .filter(|entry| entry.relative_path == relative_path)
                    .is_some_and(|entry| entry.available);
                (
                    id,
                    AvailabilityEntry {
                        relative_path,
                        available,
                    },
                )
            })
            .collect::<HashMap<_, _>>();
        let identities_changed = next.len() != self.entries.len()
            || next.iter().any(|(id, entry)| {
                self.entries
                    .get(id)
                    .is_none_or(|current| current.relative_path != entry.relative_path)
            });
        if identities_changed {
            self.generation = self.generation.wrapping_add(1);
        }
        self.entries = next;
        self.entries
            .iter()
            .map(|(id, entry)| (id.clone(), entry.available))
            .collect()
    }

    #[cfg(test)]
    pub fn replace(&mut self, entries: HashMap<String, AvailabilityEntry>) {
        self.generation = self.generation.wrapping_add(1);
        self.entries = entries;
    }

    pub fn begin(
        &mut self,
        now: Instant,
    ) -> Result<(RefreshStart, Option<AvailabilityRequest>), String> {
        if self.active_generation.is_some() {
            return Ok((RefreshStart::Busy, None));
        }
        let interval = if self.last_unavailable > 0 {
            UNAVAILABLE_REFRESH_INTERVAL
        } else {
            AVAILABLE_REFRESH_INTERVAL
        };
        if self
            .last_completed
            .is_some_and(|completed| now.saturating_duration_since(completed) < interval)
        {
            return Ok((RefreshStart::Throttled, None));
        }
        if self.entries.len() > MAX_AVAILABILITY_RECORDS {
            return Err(format!(
                "Availability refresh is limited to {MAX_AVAILABILITY_RECORDS} records"
            ));
        }
        self.active_generation = Some(self.generation);
        let request = AvailabilityRequest {
            generation: self.generation,
            entries: self
                .entries
                .iter()
                .map(|(id, entry)| (id.clone(), entry.relative_path.clone()))
                .collect(),
        };
        Ok((RefreshStart::Started, Some(request)))
    }

    pub fn finish(&mut self, scan: AvailabilityScan, now: Instant) -> RefreshFinish {
        if self.active_generation != Some(scan.generation) {
            return RefreshFinish::Stale;
        }
        self.active_generation = None;
        if scan.cancelled {
            return RefreshFinish::Cancelled;
        }
        if self.generation != scan.generation {
            return RefreshFinish::Stale;
        }
        let mut changed = false;
        for (id, available) in scan.observations {
            let Some(entry) = self.entries.get_mut(&id) else {
                continue;
            };
            if entry.available != available {
                entry.available = available;
                changed = true;
            }
        }
        self.last_completed = Some(now);
        self.last_unavailable = scan.unavailable;
        RefreshFinish::Applied { changed }
    }

    pub fn abandon(&mut self, generation: u64) {
        if self.active_generation == Some(generation) {
            self.active_generation = None;
        }
    }

    #[cfg(test)]
    pub fn entry(&self, id: &str) -> Option<&AvailabilityEntry> {
        self.entries.get(id)
    }
}

pub fn scan_availability(
    master: &Path,
    request: AvailabilityRequest,
    cancelled: impl Fn() -> bool,
    mut progress: impl FnMut(usize, usize),
    check: impl Fn(&Path, &str) -> bool,
) -> AvailabilityScan {
    let total = request.entries.len();
    let mut observations = Vec::with_capacity(total);
    let mut unavailable = 0;
    for (index, (id, relative_path)) in request.entries.into_iter().enumerate() {
        if cancelled() {
            return AvailabilityScan {
                generation: request.generation,
                observations,
                unavailable,
                cancelled: true,
            };
        }
        let available = check(master, &relative_path);
        unavailable += usize::from(!available);
        observations.push((id, available));
        if index % 64 == 63 || index + 1 == total {
            progress(index + 1, total);
        }
    }
    AvailabilityScan {
        generation: request.generation,
        observations,
        unavailable,
        cancelled: false,
    }
}

pub fn check_path(master: &Path, relative_path: &str) -> bool {
    crate::fs_safe::resolve_existing(master, relative_path)
        .map(|path| path.is_file())
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    fn entries(count: usize, available: bool) -> HashMap<String, AvailabilityEntry> {
        (0..count)
            .map(|index| {
                (
                    format!("media-{index}"),
                    AvailabilityEntry {
                        relative_path: format!("20261130/clip-{index}.mp4"),
                        available,
                    },
                )
            })
            .collect()
    }

    #[test]
    fn scans_three_thousand_records_without_holding_state_or_overlapping() {
        let now = Instant::now();
        let mut state = AvailabilityState::default();
        state.replace(entries(3_000, true));
        let (_, request) = state.begin(now).unwrap();
        let request = request.unwrap();
        assert_eq!(state.begin(now).unwrap().0, RefreshStart::Busy);
        let checked = AtomicUsize::new(0);
        let scan = scan_availability(
            Path::new("master"),
            request,
            || false,
            |_, _| {},
            |_, relative| {
                checked.fetch_add(1, Ordering::Relaxed);
                !relative.ends_with("clip-2999.mp4")
            },
        );
        assert_eq!(checked.load(Ordering::Relaxed), 3_000);
        assert_eq!(
            state.finish(scan, now),
            RefreshFinish::Applied { changed: true }
        );
        assert!(!state.entry("media-2999").unwrap().available);
    }

    #[test]
    fn cancellation_stops_a_slow_thousand_record_scan_without_applying_partial_results() {
        let now = Instant::now();
        let mut state = AvailabilityState::default();
        state.replace(entries(1_000, true));
        let (_, request) = state.begin(now).unwrap();
        let checked = AtomicUsize::new(0);
        let cancel = AtomicBool::new(false);
        let scan = scan_availability(
            Path::new("unavailable-storage"),
            request.unwrap(),
            || cancel.load(Ordering::Relaxed),
            |completed, _| {
                if completed >= 64 {
                    cancel.store(true, Ordering::Relaxed);
                }
            },
            |_, _| {
                checked.fetch_add(1, Ordering::Relaxed);
                false
            },
        );
        assert!(scan.cancelled);
        assert!(checked.load(Ordering::Relaxed) < 1_000);
        assert_eq!(state.finish(scan, now), RefreshFinish::Cancelled);
        assert!(state.entry("media-0").unwrap().available);
    }

    #[test]
    fn stale_results_are_rejected_after_catalogue_identity_changes() {
        let now = Instant::now();
        let mut state = AvailabilityState::default();
        state.replace(entries(1, true));
        let (_, request) = state.begin(now).unwrap();
        let scan = scan_availability(
            Path::new("master"),
            request.unwrap(),
            || false,
            |_, _| {},
            |_, _| false,
        );
        state.replace(entries(1, true));
        assert_eq!(state.finish(scan, now), RefreshFinish::Stale);
        assert!(state.entry("media-0").unwrap().available);
    }

    #[test]
    fn unavailable_storage_uses_the_longer_backoff() {
        let now = Instant::now();
        let mut state = AvailabilityState::default();
        state.replace(entries(1, true));
        let (_, request) = state.begin(now).unwrap();
        let scan = scan_availability(
            Path::new("missing"),
            request.unwrap(),
            || false,
            |_, _| {},
            |_, _| false,
        );
        assert_eq!(
            state.finish(scan, now),
            RefreshFinish::Applied { changed: true }
        );
        assert_eq!(
            state.begin(now + Duration::from_secs(20)).unwrap().0,
            RefreshStart::Throttled
        );
        assert_eq!(
            state.begin(now + Duration::from_secs(31)).unwrap().0,
            RefreshStart::Started
        );
    }

    #[test]
    fn catalogue_reconciliation_preserves_only_same_identity_and_path_results() {
        let now = Instant::now();
        let mut state = AvailabilityState::default();
        state.replace(entries(1, false));
        let (_, request) = state.begin(now).unwrap();
        let scan = scan_availability(
            Path::new("master"),
            request.unwrap(),
            || false,
            |_, _| {},
            |_, _| true,
        );
        assert_eq!(
            state.finish(scan, now),
            RefreshFinish::Applied { changed: true }
        );
        let unchanged =
            state.reconcile_catalogue([("media-0".into(), "20261130/clip-0.mp4".into())]);
        assert_eq!(unchanged["media-0"], true);
        let moved = state.reconcile_catalogue([("media-0".into(), "20261130/moved.mp4".into())]);
        assert_eq!(moved["media-0"], false);
    }
}
