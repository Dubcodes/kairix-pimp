use std::{
    collections::HashMap,
    fs, io,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

const AVAILABLE_REFRESH_INTERVAL: Duration = Duration::from_secs(10);
const UNAVAILABLE_REFRESH_INTERVAL: Duration = Duration::from_secs(30);
const MAX_AVAILABILITY_RECORDS: usize = 100_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AvailabilityScope {
    pub master_root: PathBuf,
    pub catalogue_root: PathBuf,
}

impl AvailabilityScope {
    pub fn new(master_root: PathBuf, catalogue_root: PathBuf) -> Self {
        Self {
            master_root,
            catalogue_root,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AvailabilityObservation {
    Available,
    ConfirmedMissing,
    Inaccessible,
    #[default]
    Checking,
}

impl AvailabilityObservation {
    fn is_available(self) -> bool {
        matches!(self, Self::Available)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AvailabilityEntry {
    pub relative_path: String,
    pub observation: AvailabilityObservation,
}

#[derive(Clone, Debug)]
pub struct AvailabilityRequest {
    pub generation: u64,
    pub scope: AvailabilityScope,
    pub entries: Vec<(String, String)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScanCondition {
    Accessible,
    StorageUnavailable,
    StorageInaccessible,
}

#[derive(Clone, Debug)]
pub struct AvailabilityScan {
    pub generation: u64,
    pub scope: AvailabilityScope,
    pub observations: Vec<(String, AvailabilityObservation)>,
    pub missing: usize,
    pub inaccessible: usize,
    pub cancelled: bool,
    pub condition: ScanCondition,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RefreshStart {
    Busy,
    Throttled,
    Started,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RefreshFinish {
    Applied {
        changed: bool,
        condition: ScanCondition,
    },
    Cancelled,
    Stale,
}

#[derive(Default)]
pub struct AvailabilityState {
    generation: u64,
    scope: Option<AvailabilityScope>,
    entries: HashMap<String, AvailabilityEntry>,
    active_generation: Option<u64>,
    last_completed: Option<Instant>,
    last_problem_count: usize,
}

impl AvailabilityState {
    pub fn reconcile_catalogue<I>(
        &mut self,
        scope: AvailabilityScope,
        entries: I,
    ) -> HashMap<String, bool>
    where
        I: IntoIterator<Item = (String, String)>,
    {
        let scope_changed = self.scope.as_ref() != Some(&scope);
        let next = entries
            .into_iter()
            .map(|(id, relative_path)| {
                let observation = if scope_changed {
                    AvailabilityObservation::Checking
                } else {
                    self.entries
                        .get(&id)
                        .filter(|entry| entry.relative_path == relative_path)
                        .map(|entry| entry.observation)
                        .unwrap_or(AvailabilityObservation::Checking)
                };
                (
                    id,
                    AvailabilityEntry {
                        relative_path,
                        observation,
                    },
                )
            })
            .collect::<HashMap<_, _>>();
        let identities_changed = scope_changed
            || next.len() != self.entries.len()
            || next.iter().any(|(id, entry)| {
                self.entries
                    .get(id)
                    .is_none_or(|current| current.relative_path != entry.relative_path)
            });
        if identities_changed {
            self.generation = self.generation.wrapping_add(1);
        }
        if scope_changed {
            self.last_completed = None;
            self.last_problem_count = 0;
        }
        self.scope = Some(scope);
        self.entries = next;
        self.available_map()
    }

    pub fn invalidate_scope(&mut self, scope: AvailabilityScope) -> bool {
        if self.scope.as_ref() == Some(&scope) {
            return false;
        }
        self.generation = self.generation.wrapping_add(1);
        self.scope = Some(scope);
        self.entries
            .values_mut()
            .for_each(|entry| entry.observation = AvailabilityObservation::Checking);
        self.last_completed = None;
        self.last_problem_count = 0;
        true
    }

    fn available_map(&self) -> HashMap<String, bool> {
        self.entries
            .iter()
            .map(|(id, entry)| (id.clone(), entry.observation.is_available()))
            .collect()
    }

    #[cfg(test)]
    pub fn replace(
        &mut self,
        scope: AvailabilityScope,
        entries: HashMap<String, AvailabilityEntry>,
    ) {
        self.generation = self.generation.wrapping_add(1);
        self.scope = Some(scope);
        self.entries = entries;
    }

    pub fn begin(
        &mut self,
        now: Instant,
    ) -> Result<(RefreshStart, Option<AvailabilityRequest>), String> {
        if self.active_generation.is_some() {
            return Ok((RefreshStart::Busy, None));
        }
        let interval = if self.last_problem_count > 0 {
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
        let scope = self
            .scope
            .clone()
            .ok_or("Availability has no authorized storage scope")?;
        self.active_generation = Some(self.generation);
        Ok((
            RefreshStart::Started,
            Some(AvailabilityRequest {
                generation: self.generation,
                scope,
                entries: self
                    .entries
                    .iter()
                    .map(|(id, entry)| (id.clone(), entry.relative_path.clone()))
                    .collect(),
            }),
        ))
    }

    pub fn finish(&mut self, scan: AvailabilityScan, now: Instant) -> RefreshFinish {
        if self.active_generation != Some(scan.generation) {
            return RefreshFinish::Stale;
        }
        self.active_generation = None;
        if scan.cancelled {
            return RefreshFinish::Cancelled;
        }
        if self.generation != scan.generation || self.scope.as_ref() != Some(&scan.scope) {
            return RefreshFinish::Stale;
        }
        let mut changed = false;
        for (id, observation) in scan.observations {
            let Some(entry) = self.entries.get_mut(&id) else {
                continue;
            };
            if entry.observation != observation {
                entry.observation = observation;
                changed = true;
            }
        }
        self.last_completed = Some(now);
        self.last_problem_count = scan.missing
            + scan.inaccessible
            + usize::from(scan.condition != ScanCondition::Accessible);
        RefreshFinish::Applied {
            changed,
            condition: scan.condition,
        }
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
    request: AvailabilityRequest,
    cancelled: impl Fn() -> bool,
    mut progress: impl FnMut(usize, usize),
    inspect_root: impl Fn(&Path) -> ScanCondition,
    check: impl Fn(&Path, &str) -> AvailabilityObservation,
) -> AvailabilityScan {
    let total = request.entries.len();
    let condition = inspect_root(&request.scope.master_root);
    if condition != ScanCondition::Accessible {
        return AvailabilityScan {
            generation: request.generation,
            scope: request.scope,
            observations: vec![],
            missing: 0,
            inaccessible: 0,
            cancelled: false,
            condition,
        };
    }
    let scan_root = match request.scope.master_root.canonicalize() {
        Ok(root) => root,
        Err(_) => {
            return AvailabilityScan {
                generation: request.generation,
                scope: request.scope,
                observations: vec![],
                missing: 0,
                inaccessible: 0,
                cancelled: false,
                condition: ScanCondition::StorageInaccessible,
            };
        }
    };
    let mut observations = Vec::with_capacity(total);
    let mut missing = 0;
    let mut inaccessible = 0;
    for (index, (id, relative_path)) in request.entries.into_iter().enumerate() {
        if cancelled() {
            return AvailabilityScan {
                generation: request.generation,
                scope: request.scope,
                observations,
                missing,
                inaccessible,
                cancelled: true,
                condition,
            };
        }
        let observation = check(&scan_root, &relative_path);
        missing += usize::from(observation == AvailabilityObservation::ConfirmedMissing);
        inaccessible += usize::from(observation == AvailabilityObservation::Inaccessible);
        observations.push((id, observation));
        if index % 64 == 63 || index + 1 == total {
            progress(index + 1, total);
        }
    }
    AvailabilityScan {
        generation: request.generation,
        scope: request.scope,
        observations,
        missing,
        inaccessible,
        cancelled: false,
        condition,
    }
}

pub fn inspect_root(root: &Path) -> ScanCondition {
    match fs::metadata(root) {
        Ok(metadata) if metadata.is_dir() => ScanCondition::Accessible,
        Ok(_) => ScanCondition::StorageInaccessible,
        Err(error) if error.kind() == io::ErrorKind::NotFound => ScanCondition::StorageUnavailable,
        Err(_) => ScanCondition::StorageInaccessible,
    }
}

pub fn check_path(root: &Path, relative_path: &str) -> AvailabilityObservation {
    let Ok(relative) = crate::fs_safe::validate_relative(relative_path) else {
        return AvailabilityObservation::Inaccessible;
    };
    let candidate = root.join(relative);
    match fs::symlink_metadata(&candidate) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            AvailabilityObservation::ConfirmedMissing
        }
        Err(_) => AvailabilityObservation::Inaccessible,
        Ok(metadata) if !metadata.is_file() && !metadata.file_type().is_symlink() => {
            AvailabilityObservation::Inaccessible
        }
        Ok(_) => match candidate.canonicalize() {
            Ok(canonical) if crate::fs_safe::within(root, &canonical) && canonical.is_file() => {
                AvailabilityObservation::Available
            }
            _ => AvailabilityObservation::Inaccessible,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    fn scope(name: &str) -> AvailabilityScope {
        let root = std::env::current_dir().unwrap();
        AvailabilityScope::new(root.clone(), root.join(format!("scope-{name}")))
    }
    fn entries(
        count: usize,
        observation: AvailabilityObservation,
    ) -> HashMap<String, AvailabilityEntry> {
        (0..count)
            .map(|index| {
                (
                    format!("media-{index}"),
                    AvailabilityEntry {
                        relative_path: format!("20261130/clip-{index}.mp4"),
                        observation,
                    },
                )
            })
            .collect()
    }

    #[test]
    fn scans_three_thousand_records_without_holding_state_or_overlapping() {
        let now = Instant::now();
        let mut state = AvailabilityState::default();
        state.replace(
            scope("master"),
            entries(3_000, AvailabilityObservation::Available),
        );
        let (_, request) = state.begin(now).unwrap();
        assert_eq!(state.begin(now).unwrap().0, RefreshStart::Busy);
        let checked = AtomicUsize::new(0);
        let scan = scan_availability(
            request.unwrap(),
            || false,
            |_, _| {},
            |_| ScanCondition::Accessible,
            |_, relative| {
                checked.fetch_add(1, Ordering::Relaxed);
                if relative.ends_with("clip-2999.mp4") {
                    AvailabilityObservation::ConfirmedMissing
                } else {
                    AvailabilityObservation::Available
                }
            },
        );
        assert_eq!(checked.load(Ordering::Relaxed), 3_000);
        assert_eq!(
            state.finish(scan, now),
            RefreshFinish::Applied {
                changed: true,
                condition: ScanCondition::Accessible
            }
        );
        assert_eq!(
            state.entry("media-2999").unwrap().observation,
            AvailabilityObservation::ConfirmedMissing
        );
    }

    #[test]
    fn cancellation_stops_a_slow_scan_without_applying_partial_results() {
        let now = Instant::now();
        let mut state = AvailabilityState::default();
        state.replace(
            scope("master"),
            entries(1_000, AvailabilityObservation::Available),
        );
        let (_, request) = state.begin(now).unwrap();
        let checked = AtomicUsize::new(0);
        let cancel = AtomicBool::new(false);
        let scan = scan_availability(
            request.unwrap(),
            || cancel.load(Ordering::Relaxed),
            |completed, _| {
                if completed >= 64 {
                    cancel.store(true, Ordering::Relaxed);
                }
            },
            |_| ScanCondition::Accessible,
            |_, _| {
                checked.fetch_add(1, Ordering::Relaxed);
                AvailabilityObservation::ConfirmedMissing
            },
        );
        assert!(scan.cancelled);
        assert!(checked.load(Ordering::Relaxed) < 1_000);
        assert_eq!(state.finish(scan, now), RefreshFinish::Cancelled);
        assert_eq!(
            state.entry("media-0").unwrap().observation,
            AvailabilityObservation::Available
        );
    }

    #[test]
    fn changing_root_during_active_scan_rejects_old_positive_results() {
        let now = Instant::now();
        let mut state = AvailabilityState::default();
        state.replace(
            scope("old-master"),
            entries(1, AvailabilityObservation::Checking),
        );
        let (_, request) = state.begin(now).unwrap();
        let scan = scan_availability(
            request.unwrap(),
            || false,
            |_, _| {},
            |_| ScanCondition::Accessible,
            |_, _| AvailabilityObservation::Available,
        );
        assert!(state.invalidate_scope(scope("new-master")));
        assert_eq!(state.finish(scan, now), RefreshFinish::Stale);
        assert_eq!(
            state.entry("media-0").unwrap().observation,
            AvailabilityObservation::Checking
        );
    }

    #[test]
    fn catalogue_changes_reject_active_results() {
        let now = Instant::now();
        let mut state = AvailabilityState::default();
        state.replace(
            scope("master"),
            entries(1, AvailabilityObservation::Available),
        );
        let (_, request) = state.begin(now).unwrap();
        let scan = scan_availability(
            request.unwrap(),
            || false,
            |_, _| {},
            |_| ScanCondition::Accessible,
            |_, _| AvailabilityObservation::ConfirmedMissing,
        );
        state.reconcile_catalogue(
            scope("master"),
            [("media-0".into(), "20261130/moved.mp4".into())],
        );
        assert_eq!(state.finish(scan, now), RefreshFinish::Stale);
        assert_eq!(
            state.entry("media-0").unwrap().observation,
            AvailabilityObservation::Checking
        );
    }

    #[test]
    fn disconnected_or_inaccessible_root_does_not_erase_prior_positive_evidence() {
        for condition in [
            ScanCondition::StorageUnavailable,
            ScanCondition::StorageInaccessible,
        ] {
            let now = Instant::now();
            let mut state = AvailabilityState::default();
            state.replace(
                scope("master"),
                entries(1, AvailabilityObservation::Available),
            );
            let (_, request) = state.begin(now).unwrap();
            let scan = scan_availability(
                request.unwrap(),
                || false,
                |_, _| {},
                |_| condition,
                |_, _| panic!("path inspection must not run"),
            );
            assert_eq!(
                state.finish(scan, now),
                RefreshFinish::Applied {
                    changed: false,
                    condition
                }
            );
            assert_eq!(
                state.entry("media-0").unwrap().observation,
                AvailabilityObservation::Available
            );
        }
    }

    #[test]
    fn same_root_return_and_repeated_scans_preserve_current_evidence() {
        let now = Instant::now();
        let mut state = AvailabilityState::default();
        state.replace(
            scope("master"),
            entries(1, AvailabilityObservation::ConfirmedMissing),
        );
        let (_, request) = state.begin(now).unwrap();
        let scan = scan_availability(
            request.unwrap(),
            || false,
            |_, _| {},
            |_| ScanCondition::Accessible,
            |_, _| AvailabilityObservation::Available,
        );
        assert!(matches!(
            state.finish(scan, now),
            RefreshFinish::Applied { changed: true, .. }
        ));
        let map = state.reconcile_catalogue(
            scope("master"),
            [("media-0".into(), "20261130/clip-0.mp4".into())],
        );
        assert!(map["media-0"]);
        assert_eq!(
            state.begin(now + Duration::from_secs(5)).unwrap().0,
            RefreshStart::Throttled
        );
    }
}
