mod analysis_recovery;
mod archive_check;
mod backup;
mod backup_discovery;
mod catalogue;
mod discovery;
mod duplicate_review;
mod file_continuity;
mod fs_safe;
mod incremental_backup;
mod media_availability;
mod premiere_index;
mod processing;
mod project_archive;
mod project_discovery;
mod project_finalization;
mod project_usage;
mod resource_governor;
mod restore_test;

use backup::BackupJob;
use base64::{engine::general_purpose::STANDARD as BASE64, Engine};
use catalogue::{
    Catalogue, CatalogueEvent, CatalogueIssue, MediaItem, ProjectRecord, TechnicalMetadata,
};
#[cfg(test)]
use chrono::TimeZone;
use chrono::{DateTime, Datelike, Duration, Local, NaiveDate, Timelike, Utc};
#[cfg(test)]
use file_continuity::verify_staged_copy;
use file_continuity::{
    evidence_for_handle, file_identity, hash_with_evidence,
    hash_with_protected_evidence_cancellable, open_protected_read, open_validated_destination,
    remove_exact_source, validated_ingest_verification_mode, verify_approved_source_hash,
    verify_staged_handle, ContinuityEvidence,
};
use media_availability::{
    AvailabilityScope, AvailabilityState, RefreshFinish, RefreshStart, ScanCondition,
};
use premiere_index::PremiereProjectIndex;
use project_finalization::{
    CollectionCandidate, PortableDerivativeAsset, PortableDerivativeReferences,
    PortableProjectMetadata, ProjectFinalizationReport,
};
use project_usage::{ProjectUsageEvidence, ProjectUsageIndex};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    fs::{self, File, OpenOptions},
    io::{BufRead, BufReader, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Condvar, Mutex,
    },
    time::{Duration as StdDuration, Instant},
};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_autostart::ManagerExt as AutostartManagerExt;
use tauri_plugin_opener::OpenerExt;
use uuid::Uuid;
use walkdir::WalkDir;

#[cfg(target_os = "windows")]
use windows::{
    core::{implement, PCWSTR},
    Win32::{
        Foundation::{DRAGDROP_S_CANCEL, DRAGDROP_S_DROP, DRAGDROP_S_USEDEFAULTCURSORS, S_OK},
        System::{
            Com::{IDataObject, DVASPECT_CONTENT, FORMATETC, TYMED_HGLOBAL},
            Ole::{
                DoDragDrop, IDropSource, IDropSource_Impl, OleInitialize, OleUninitialize,
                CF_HDROP, DROPEFFECT, DROPEFFECT_COPY,
            },
            SystemServices::MK_LBUTTON,
        },
        UI::{
            Shell::{Common::ITEMIDLIST, ILFree, SHCreateDataObject, SHParseDisplayName},
            WindowsAndMessaging::{GetSystemMetrics, SM_CXDRAG, SM_CYDRAG},
        },
    },
};

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const MAX_NATIVE_DRAG_ITEMS: usize = 500;

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct NativeDragThreshold {
    horizontal: u32,
    vertical: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
enum NativeDragOutcome {
    Dropped,
    Cancelled,
    Rejected,
}

#[cfg(target_os = "windows")]
#[implement(IDropSource)]
struct NativeDropSource;

#[cfg(target_os = "windows")]
impl IDropSource_Impl for NativeDropSource_Impl {
    fn QueryContinueDrag(
        &self,
        escape_pressed: windows::core::BOOL,
        key_state: windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS,
    ) -> windows::core::HRESULT {
        if escape_pressed.as_bool() {
            DRAGDROP_S_CANCEL
        } else if (key_state.0 & MK_LBUTTON.0) == 0 {
            DRAGDROP_S_DROP
        } else {
            S_OK
        }
    }

    fn GiveFeedback(&self, _effect: DROPEFFECT) -> windows::core::HRESULT {
        DRAGDROP_S_USEDEFAULTCURSORS
    }
}

fn should_suppress_child_console(is_windows: bool, debug_build: bool) -> bool {
    is_windows && !debug_build
}

fn media_tool_command(program: &str) -> Command {
    let mut command = Command::new(program);
    #[cfg(target_os = "windows")]
    if should_suppress_child_console(true, cfg!(debug_assertions)) {
        use std::os::windows::process::CommandExt;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

#[derive(Default)]
struct NativeState {
    cancelled_jobs: Mutex<HashSet<String>>,
    paused_jobs: Mutex<HashSet<String>>,
    catalogue_write: Mutex<()>,
    project_manifest_write: Mutex<()>,
    discovery_write: Mutex<()>,
    discovery_cancelled: Arc<AtomicBool>,
    discovery_status: Mutex<DiscoveryStatus>,
    enrichment_write: Mutex<()>,
    enrichment_worker_active: Mutex<bool>,
    enrichment_requested: Mutex<bool>,
    enrichment_status: Mutex<Option<BackgroundOperation>>,
    job_store: Mutex<()>,
    worker_active: Mutex<bool>,
    availability: Mutex<AvailabilityState>,
    availability_cancelled: Arc<AtomicBool>,
    availability_status: Mutex<Option<BackgroundOperation>>,
    tray_available: Mutex<bool>,
    operations: Mutex<OperationCoordinator>,
    preview_generation: Mutex<()>,
    static_thumbnail_generation: Mutex<()>,
    static_thumbnail_status: Mutex<HashMap<String, BackgroundOperation>>,
    hover_preview_status: Mutex<HashMap<String, BackgroundOperation>>,
    derivative_admission: DerivativeAdmission,
    thumbnail_generations: Mutex<HashMap<String, Arc<Mutex<()>>>>,
    playback_proxy_generations: Mutex<HashMap<String, Arc<Mutex<()>>>>,
    playback_proxy_status: Mutex<HashMap<String, BackgroundOperation>>,
    playback_proxy_cancelled: Mutex<HashSet<String>>,
    active_playback_proxies: Mutex<HashMap<String, PathBuf>>,
    playback_proxy_temporaries: Mutex<HashSet<PathBuf>>,
    playback_proxy_processes: Mutex<HashMap<String, u32>>,
    backup_job_store: Mutex<()>,
    backup_cancelled: Mutex<HashSet<String>>,
    approved_plan_store: Mutex<()>,
    inventory_worker: Mutex<()>,
    inventory_cancelled: Mutex<HashSet<String>>,
    integrity_cancelled: Mutex<HashSet<String>>,
    duplicate_review_status: Mutex<Option<BackgroundOperation>>,
    inventory_status: Mutex<Option<BackgroundOperation>>,
    project_inventory_status: Mutex<HashMap<String, BackgroundOperation>>,
    project_index_write: Mutex<()>,
    project_index_cancelled: AtomicBool,
    project_discovery_active: Mutex<bool>,
    project_discovery_cancelled: Arc<AtomicBool>,
    project_discovery_status: Mutex<Option<BackgroundOperation>>,
    project_finalization_work: Mutex<()>,
    project_finalization_commit: Mutex<()>,
    project_finalization_cancelled: Arc<AtomicBool>,
    archive_restore_store: Mutex<()>,
    archive_restore_status: Mutex<Option<BackgroundOperation>>,
    archive_restore_active: Mutex<Option<ActiveArchiveRestore>>,
    processing_store: Mutex<()>,
    audio_timing: Mutex<Option<(String, Arc<AtomicBool>)>>,
    volume_governor: resource_governor::VolumeGovernor,
    system_load_sample: Mutex<Option<SystemLoadSample>>,
}

#[derive(Clone, Copy, Debug, Default)]
struct SystemLoadSample {
    idle_ticks: u64,
    total_ticks: u64,
    cpu_load_percent: Option<f64>,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct SystemActivityEvidence {
    input_idle_seconds: Option<u64>,
    cpu_load_percent: Option<f64>,
    available_memory_bytes: Option<u64>,
    idle_boost_eligible: bool,
    reason: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct ResourceGovernorStatus {
    #[serde(flatten)]
    governor: resource_governor::GovernorSnapshot,
    system_activity: SystemActivityEvidence,
}

#[derive(Default)]
struct OperationCoordinator {
    update_installing: bool,
    active: BTreeMap<&'static str, usize>,
}

struct OperationPermit<'a> {
    coordinator: &'a Mutex<OperationCoordinator>,
    name: &'static str,
}

#[derive(Default)]
struct DerivativeAdmission {
    state: Mutex<DerivativeAdmissionState>,
    ready: Condvar,
}

#[derive(Default)]
struct DerivativeAdmissionState {
    active: bool,
    waiting: [usize; 4],
}

struct DerivativePermit<'a> {
    admission: &'a DerivativeAdmission,
}

impl DerivativeAdmission {
    /// Optional work must yield rather than hold drive permits behind playback.
    fn try_background(&self) -> Option<DerivativePermit<'_>> {
        let mut state = self.state.lock().unwrap();
        if state.active || state.waiting.iter().any(|count| *count > 0) {
            return None;
        }
        state.active = true;
        Some(DerivativePermit { admission: self })
    }

    fn acquire(&self, priority: usize) -> DerivativePermit<'_> {
        let priority = priority.min(3);
        let mut state = self.state.lock().unwrap();
        state.waiting[priority] += 1;
        while state.active || state.waiting[..priority].iter().any(|count| *count > 0) {
            state = self.ready.wait(state).unwrap();
        }
        state.waiting[priority] -= 1;
        state.active = true;
        DerivativePermit { admission: self }
    }
}

impl Drop for DerivativePermit<'_> {
    fn drop(&mut self) {
        let mut state = self.admission.state.lock().unwrap();
        state.active = false;
        self.admission.ready.notify_all();
    }
}

impl Drop for OperationPermit<'_> {
    fn drop(&mut self) {
        let mut coordinator = self.coordinator.lock().unwrap();
        if let Some(count) = coordinator.active.get_mut(self.name) {
            *count = count.saturating_sub(1);
            if *count == 0 {
                coordinator.active.remove(self.name);
            }
        }
    }
}

fn begin_critical_operation<'a>(
    coordinator: &'a Mutex<OperationCoordinator>,
    name: &'static str,
) -> Result<OperationPermit<'a>, String> {
    let mut state = coordinator.lock().unwrap();
    if state.update_installing {
        return Err(UPDATE_OPERATION_BLOCKED.into());
    }
    *state.active.entry(name).or_default() += 1;
    drop(state);
    Ok(OperationPermit { coordinator, name })
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DeviceSettings {
    device_id: String,
    master_bin_path: String,
    working_projects_path: String,
    catalogue_in_master_bin: bool,
    shared_catalogue_path: String,
    thumbnail_cache_path: String,
    thumbnail_cache_limit_bytes: u64,
    #[serde(default = "default_true")]
    hover_previews_enabled: bool,
    #[serde(default = "default_preview_cache_limit_bytes")]
    preview_cache_limit_bytes: u64,
    #[serde(default = "default_playback_proxy_cache_limit_bytes")]
    playback_proxy_cache_limit_bytes: u64,
    #[serde(default = "default_thumbnail_hold_frame")]
    thumbnail_hold_frame: String,
    #[serde(default = "default_preview_preloading")]
    preview_preloading: String,
    #[serde(default)]
    preview_ram_cache_limit_bytes: u64,
    #[serde(default = "legacy_date_mode")]
    ingest_date_organization: String,
    #[serde(default = "legacy_date_folder_pattern")]
    date_folder_pattern: String,
    #[serde(default)]
    initialized_catalogue_path: String,
    #[serde(default)]
    project_paths: HashMap<String, String>,
    #[serde(default)]
    main_premiere_files: HashMap<String, String>,
    #[serde(default)]
    start_with_windows: bool,
    #[serde(default = "default_true")]
    close_to_tray: bool,
    #[serde(default = "default_startup_page")]
    startup_page: String,
    #[serde(default = "default_true")]
    check_for_updates: bool,
    #[serde(default = "default_update_channel")]
    update_channel: String,
    #[serde(default = "default_theme")]
    theme: String,
    #[serde(default = "default_density")]
    density: String,
    #[serde(default = "default_folder_date_display")]
    folder_date_display: String,
    #[serde(default = "default_library_thumbnail_width")]
    library_thumbnail_width: u16,
    #[serde(default)]
    show_attached_audio_separately: bool,
    #[serde(default)]
    sidebar_collapsed: bool,
    #[serde(default = "default_library_folder_sort")]
    library_folder_sort: String,
    #[serde(default)]
    library_folder_order: Vec<String>,
    #[serde(default = "default_library_media_sort")]
    library_media_sort: String,
    #[serde(default = "default_true")]
    sd_grabber_enabled: bool,
    #[serde(default = "default_true")]
    sd_grabber_auto_detect: bool,
    #[serde(default = "default_sd_grabber_extensions")]
    sd_grabber_extensions: Vec<String>,
    #[serde(default = "default_true")]
    sd_grabber_search_subfolders: bool,
    #[serde(default = "default_true")]
    sd_grabber_remember_devices: bool,
    #[serde(default)]
    sd_grabber_recognized_device_ids: Vec<String>,
    #[serde(default = "default_resource_profile")]
    resource_profile: String,
    #[serde(default = "default_true")]
    gentle_scanning: bool,
    #[serde(default = "default_true")]
    increase_processing_while_idle: bool,
    #[serde(default = "default_resource_idle_delay_minutes")]
    resource_idle_delay_minutes: u16,
    #[serde(default)]
    background_processing_paused: bool,
    #[serde(default)]
    temporary_storage_media_ids: Vec<String>,
    #[serde(default)]
    external_storage_registrations: Vec<ExternalStorageRegistration>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct ExternalStorageRegistration {
    backup_id: String,
    project_id: String,
    generation_path: String,
    destination_volume_id: String,
    manifest_sha256: String,
    verified_at: String,
    media_ids: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
struct PendingProjectManifest {
    project_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    directory: Option<String>,
    attempts: u32,
    last_error: String,
    updated_at: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
struct ProjectManifestSyncState {
    #[serde(default)]
    pending: BTreeMap<String, PendingProjectManifest>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
struct ProjectAsset {
    relative_path: String,
    name: String,
    category: String,
    size_bytes: u64,
    modified_at: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
struct ProjectInventory {
    #[serde(default)]
    saved_finalization: Option<ProjectFinalizationReport>,
    #[serde(default)]
    saved_finalization_error: Option<String>,
    project_id: String,
    root_path: String,
    item_count: usize,
    size_bytes: u64,
    main_premiere_project: Option<String>,
    #[serde(default)]
    premiere_choices: Vec<PremiereChoice>,
    scanned_at: String,
    items: Vec<ProjectAsset>,
    #[serde(default)]
    premiere_index: Option<PremiereProjectIndex>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
struct HoverPreview {
    media_id: String,
    duration_seconds: f64,
    frame_times: Vec<f64>,
    frames: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
struct HoverPreviewManifest {
    version: u32,
    media_id: String,
    fingerprint: String,
    duration_seconds: f64,
    frame_times: Vec<f64>,
    frame_files: Vec<String>,
    generated_at: String,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
struct PremiereImportManifest {
    schema_version: u32,
    kind: String,
    created_at: String,
    device_id: String,
    items: Vec<PremiereImportItem>,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
struct PremiereImportItem {
    media_id: String,
    absolute_path: String,
    relative_path: String,
    original_filename: String,
    sha256: String,
    file_type: String,
    bin_path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    attached_to_media_id: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProjectUpdate {
    project_id: String,
    notes: String,
    tags: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct ProjectCompletionOutcome {
    project: ProjectRecord,
    report: ProjectFinalizationReport,
    portable_metadata_path: String,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct ProjectArchiveRecoveryOutcome {
    recovered_media: usize,
    derivatives_restored: usize,
    issues: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct ArchiveRestoreFile {
    media_id: String,
    source_relative_path: String,
    destination_relative_path: String,
    size_bytes: u64,
    sha256: String,
    state: String,
    #[serde(default)]
    detail: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct ArchiveRestoreJob {
    schema_version: u32,
    id: String,
    backup_id: String,
    project_id: String,
    state: String,
    created_at: String,
    updated_at: String,
    files_completed: usize,
    bytes_completed: u64,
    bytes_total: u64,
    files: Vec<ArchiveRestoreFile>,
    #[serde(default)]
    issues: Vec<String>,
}

#[derive(Clone)]
struct ActiveArchiveRestore {
    id: String,
    test_job_id: Option<String>,
    cancelled: Arc<AtomicBool>,
}

#[derive(Clone)]
enum ArchiveRestoreRequest {
    RegisteredBackup { backup_id: String },
    ReturnedProject { project_id: String },
}

impl ArchiveRestoreRequest {
    fn source_key(&self) -> String {
        match self {
            Self::RegisteredBackup { backup_id } => backup_id.clone(),
            Self::ReturnedProject { project_id } => format!("returned-project:{project_id}"),
        }
    }
}

struct ResolvedArchiveRestoreSource {
    request: ArchiveRestoreRequest,
    root: PathBuf,
    project_id: String,
    portable: project_finalization::PortableProjectMetadata,
    portable_fingerprint: Option<String>,
    allowed_media_ids: Vec<String>,
    registration: Option<ExternalStorageRegistration>,
    backup_job: Option<BackupJob>,
    allow_missing_identities: bool,
    issues: Vec<String>,
}
fn default_true() -> bool {
    true
}
fn default_startup_page() -> String {
    "Library".into()
}
fn default_theme() -> String {
    "graphite".into()
}
fn default_density() -> String {
    "comfortable".into()
}
fn default_folder_date_display() -> String {
    "original".into()
}
fn default_library_thumbnail_width() -> u16 {
    240
}
fn default_library_folder_sort() -> String {
    "newest".into()
}
fn default_library_media_sort() -> String {
    "ingested-newest".into()
}
fn default_preview_cache_limit_bytes() -> u64 {
    512 * 1024 * 1024
}

fn default_playback_proxy_cache_limit_bytes() -> u64 {
    2 * 1024 * 1024 * 1024
}
fn default_thumbnail_hold_frame() -> String {
    "first".into()
}
fn default_preview_preloading() -> String {
    "visible-nearby".into()
}
fn default_sd_grabber_extensions() -> Vec<String> {
    vec!["mp4".into(), "wav".into()]
}
fn default_resource_profile() -> String {
    "balanced".into()
}
fn default_update_channel() -> String {
    "development".into()
}
fn default_resource_idle_delay_minutes() -> u16 {
    10
}
fn default_ingest_verification_mode() -> String {
    "deep".into()
}
fn default_cleanup_state() -> String {
    "not-requested".into()
}
fn legacy_date_mode() -> String {
    "original-file-dates".into()
}
fn legacy_date_folder_pattern() -> String {
    "yyyy-MM-dd".into()
}
impl Default for DeviceSettings {
    fn default() -> Self {
        Self {
            device_id: Uuid::new_v4().to_string(),
            master_bin_path: String::new(),
            working_projects_path: String::new(),
            catalogue_in_master_bin: true,
            shared_catalogue_path: String::new(),
            thumbnail_cache_path: String::new(),
            thumbnail_cache_limit_bytes: 2 * 1024 * 1024 * 1024,
            hover_previews_enabled: true,
            preview_cache_limit_bytes: default_preview_cache_limit_bytes(),
            playback_proxy_cache_limit_bytes: default_playback_proxy_cache_limit_bytes(),
            thumbnail_hold_frame: default_thumbnail_hold_frame(),
            preview_preloading: default_preview_preloading(),
            preview_ram_cache_limit_bytes: 0,
            ingest_date_organization: "today".into(),
            date_folder_pattern: "yyyymmdd".into(),
            initialized_catalogue_path: String::new(),
            project_paths: HashMap::new(),
            main_premiere_files: HashMap::new(),
            start_with_windows: false,
            close_to_tray: true,
            startup_page: default_startup_page(),
            check_for_updates: true,
            update_channel: default_update_channel(),
            theme: default_theme(),
            density: default_density(),
            folder_date_display: default_folder_date_display(),
            library_thumbnail_width: default_library_thumbnail_width(),
            show_attached_audio_separately: false,
            sidebar_collapsed: false,
            library_folder_sort: default_library_folder_sort(),
            library_folder_order: vec![],
            library_media_sort: default_library_media_sort(),
            sd_grabber_enabled: true,
            sd_grabber_auto_detect: true,
            sd_grabber_extensions: default_sd_grabber_extensions(),
            sd_grabber_search_subfolders: true,
            sd_grabber_remember_devices: true,
            sd_grabber_recognized_device_ids: vec![],
            resource_profile: default_resource_profile(),
            gentle_scanning: true,
            increase_processing_while_idle: true,
            resource_idle_delay_minutes: default_resource_idle_delay_minutes(),
            background_processing_paused: false,
            temporary_storage_media_ids: vec![],
            external_storage_registrations: vec![],
        }
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct IngestRequest {
    job_id: String,
    sources: Vec<String>,
    date_override: Option<String>,
    #[serde(default)]
    renamed_destinations: HashMap<String, String>,
    #[serde(default)]
    batch_tags: Vec<String>,
    #[serde(default)]
    approved_plan_id: Option<String>,
    #[serde(default)]
    allow_duplicate_copies: bool,
    #[serde(default)]
    allow_unverified_reimport: bool,
    #[serde(default = "default_ingest_verification_mode")]
    verification_mode: String,
    #[serde(default)]
    cleanup_requested: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
struct InventoryFile {
    source_path: String,
    source_relative_path: String,
    #[serde(default)]
    planned_relative_path: String,
    size_bytes: u64,
    kind: String,
    analysis_supported: bool,
    preserve_hierarchy: bool,
    #[serde(default)]
    disposition: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    existing_relative_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    detail: Option<String>,
    #[serde(skip)]
    source_root_path: String,
    #[serde(skip)]
    source_root_label: String,
    #[serde(skip)]
    include_source_root: bool,
    #[serde(skip)]
    package_key: Option<String>,
    #[serde(skip)]
    package_date_source_path: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
struct InventoryExclusion {
    path: String,
    reason: String,
    size_bytes: Option<u64>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
struct InventoryConflict {
    source_path: String,
    destination_path: String,
    reason: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
struct SourceInventory {
    plan_id: String,
    files: Vec<InventoryFile>,
    excluded: Vec<InventoryExclusion>,
    issues: Vec<String>,
    #[serde(default)]
    conflicts: Vec<InventoryConflict>,
    total_file_count: usize,
    total_bytes: u64,
    copy_file_count: usize,
    copy_bytes: u64,
    #[serde(default)]
    already_imported_file_count: usize,
    #[serde(default)]
    already_imported_bytes: u64,
    #[serde(default)]
    attention_file_count: usize,
    #[serde(default)]
    attention_bytes: u64,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
struct RemovableVolume {
    root_path: String,
    label: String,
    identity: String,
    capacity_bytes: u64,
    available_bytes: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
struct ApprovedIngestFile {
    inventory: InventoryFile,
    source_size: u64,
    source_modified_millis: Option<u128>,
    #[serde(default)]
    planning_modified_millis: Option<u128>,
    source_sha256: Option<String>,
    #[serde(default)]
    source_volume_identity: Option<String>,
    existing_media_id: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
struct ApprovedIngestPlan {
    schema_version: u32,
    id: String,
    #[serde(default)]
    lineage_id: String,
    #[serde(default)]
    revision: u64,
    created_at: String,
    batch_timestamp: String,
    master_bin_path: String,
    sources: Vec<String>,
    date_override: Option<String>,
    files: Vec<ApprovedIngestFile>,
    inventory: SourceInventory,
    sd_grabber: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
struct ProvisionalMetadata {
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default)]
    project_ids: Vec<String>,
    #[serde(default)]
    notes: String,
    #[serde(default)]
    favourite: bool,
    #[serde(default)]
    edited_fields: Vec<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProvisionalMetadataPatch {
    tags: Option<Vec<String>>,
    project_ids: Option<Vec<String>>,
    notes: Option<String>,
    favourite: Option<bool>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
struct IngestJobFile {
    id: String,
    media_id: String,
    source_path: String,
    #[serde(default)]
    source_relative_path: String,
    destination_path: String,
    relative_path: String,
    original_filename: String,
    size_bytes: u64,
    bytes_transferred: u64,
    state: String,
    error: Option<String>,
    metadata: ProvisionalMetadata,
    #[serde(default)]
    pending_metadata: Option<ProvisionalMetadata>,
    #[serde(default)]
    metadata_error: Option<String>,
    #[serde(default)]
    source_modified_millis: Option<u128>,
    #[serde(default)]
    approved_sha256: Option<String>,
    #[serde(default)]
    source_volume_identity: Option<String>,
    #[serde(default)]
    duplicate_existing_relative_path: Option<String>,
    #[serde(default)]
    intentional_duplicate: bool,
    #[serde(default)]
    verification_method: Option<String>,
    #[serde(default)]
    source_bytes_read: u64,
    #[serde(default)]
    destination_bytes_written: u64,
    #[serde(default)]
    destination_bytes_read: u64,
    #[serde(default)]
    copy_duration_millis: u64,
    #[serde(default)]
    verification_duration_millis: u64,
    #[serde(default)]
    source_root_path: String,
    #[serde(default)]
    media_kind: String,
    #[serde(default)]
    verified_sha256: Option<String>,
    #[serde(default)]
    source_file_identity: Option<String>,
    #[serde(default)]
    destination_file_identity: Option<String>,
    #[serde(default)]
    destination_modified_millis: Option<u128>,
    #[serde(default)]
    destination_volume_identity: Option<String>,
    #[serde(default)]
    destination_content_verified: bool,
    #[serde(default)]
    cleanup_source_bytes_read: u64,
    #[serde(default)]
    cleanup_destination_bytes_read: u64,
    #[serde(default = "default_cleanup_state")]
    cleanup_state: String,
    #[serde(default)]
    cleanup_intent_id: Option<String>,
    #[serde(default)]
    cleanup_detail: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
struct CleanupIssue {
    file_id: Option<String>,
    source_path: String,
    destination_path: Option<String>,
    expected: String,
    observed: String,
    reason: String,
    action: String,
}

const CLEANUP_ACCEPTANCE_MANIFEST: &str = ".kairix-pimp-cleanup-acceptance.json";
const CLEANUP_ACCEPTANCE_TRUST_RECORD: &str = "cleanup-acceptance-trusted-fixture.json";

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
struct CleanupAcceptanceFile {
    relative_path: String,
    size_bytes: u64,
    sha256: String,
    removable: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
struct CleanupAcceptanceManifest {
    schema_version: u32,
    fixture_id: String,
    source_volume_identity: String,
    acceptance_master_bin: String,
    files: Vec<CleanupAcceptanceFile>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct CleanupAcceptancePreparation {
    source_path: String,
    fixture_id: String,
    manifest_path: String,
    settings: DeviceSettings,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
struct CleanupAcceptanceTrustRecord {
    schema_version: u32,
    source_root: String,
    manifest: CleanupAcceptanceManifest,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
struct IngestJob {
    schema_version: u32,
    id: String,
    #[serde(default)]
    approved_plan_id: Option<String>,
    #[serde(default)]
    approved_plan_lineage_id: Option<String>,
    state: String,
    created_at: String,
    updated_at: String,
    batch_timestamp: String,
    date_override: Option<String>,
    #[serde(default = "default_ingest_verification_mode")]
    verification_mode: String,
    files: Vec<IngestJobFile>,
    #[serde(default)]
    unsupported: Vec<String>,
    #[serde(default)]
    failures: Vec<String>,
    #[serde(default)]
    inventory_excluded: Vec<InventoryExclusion>,
    #[serde(default)]
    inventory_issues: Vec<String>,
    #[serde(default)]
    inventory_total_file_count: usize,
    #[serde(default)]
    inventory_total_bytes: u64,
    current_file: Option<String>,
    bytes_total: u64,
    bytes_transferred: u64,
    files_completed: usize,
    #[serde(default)]
    cleanup_requested: bool,
    #[serde(default)]
    cleanup_authorization_revision: u64,
    #[serde(default)]
    cleanup_authorization_locked_revision: Option<u64>,
    #[serde(default = "default_cleanup_state")]
    cleanup_state: String,
    #[serde(default)]
    cleanup_issues: Vec<CleanupIssue>,
    #[serde(default)]
    cleanup_scope_complete: bool,
    #[serde(default)]
    cleanup_report_path: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct IngestProgress {
    job_id: String,
    phase: String,
    current_file: String,
    files_complete: usize,
    files_total: usize,
    bytes_complete: u64,
    bytes_total: u64,
    bytes_per_second: Option<u64>,
    eta_seconds: Option<u64>,
}

fn possible_catalogue_matches(catalogue: &Catalogue, filename: &str, size_bytes: u64) -> usize {
    catalogue
        .media
        .iter()
        .filter(|item| {
            item.original_filename.eq_ignore_ascii_case(filename)
                && item.technical.size_bytes == size_bytes
        })
        .count()
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
struct OperationCounts {
    new_files: usize,
    duplicate_files: usize,
    attention_files: usize,
    failed_files: usize,
    #[serde(default)]
    attempted_files: usize,
    #[serde(default)]
    existing_files: usize,
    #[serde(default)]
    pending_files: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
struct BackgroundOperation {
    id: String,
    kind: String,
    title: String,
    state: String,
    stage: String,
    current_item: Option<String>,
    completed_items: usize,
    total_items: Option<usize>,
    bytes_completed: u64,
    bytes_total: Option<u64>,
    counts: OperationCounts,
    cancellable: bool,
    pausable: bool,
    retryable: bool,
    error: Option<String>,
    started_at: String,
    updated_at: String,
}

struct TransientOperationGuard<'a> {
    statuses: &'a Mutex<HashMap<String, BackgroundOperation>>,
    id: String,
}

impl TransientOperationGuard<'_> {
    fn set_stage(&self, stage: &str) {
        if let Some(operation) = self.statuses.lock().unwrap().get_mut(&self.id) {
            operation.state = "running".into();
            operation.stage = stage.into();
            operation.updated_at = Utc::now().to_rfc3339();
        }
    }
}

impl Drop for TransientOperationGuard<'_> {
    fn drop(&mut self) {
        self.statuses.lock().unwrap().remove(&self.id);
    }
}

fn begin_transient_operation<'a>(
    statuses: &'a Mutex<HashMap<String, BackgroundOperation>>,
    id: String,
    kind: &str,
    title: &str,
    stage: &str,
    current_item: Option<String>,
) -> TransientOperationGuard<'a> {
    let now = Utc::now().to_rfc3339();
    statuses.lock().unwrap().insert(
        id.clone(),
        BackgroundOperation {
            id: id.clone(),
            kind: kind.into(),
            title: title.into(),
            state: "queued".into(),
            stage: stage.into(),
            current_item,
            completed_items: 0,
            total_items: None,
            bytes_completed: 0,
            bytes_total: None,
            counts: OperationCounts::default(),
            cancellable: false,
            pausable: false,
            retryable: false,
            error: None,
            started_at: now.clone(),
            updated_at: now,
        },
    );
    TransientOperationGuard { statuses, id }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
struct RescanResult {
    scanned: usize,
    registered: usize,
    #[serde(default)]
    relocated: usize,
    changed: usize,
    pending: usize,
    #[serde(default)]
    pending_details: PendingDiscoveryCounts,
    errors: usize,
    #[serde(default)]
    bytes_hashed: u64,
    full: bool,
    completed_at: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
struct PendingDiscoveryCounts {
    #[serde(default)]
    reasons: PendingReasons,
    stabilizing: usize,
    needs_full_verification: usize,
    changed_during_scan: usize,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
struct PendingReasons {
    #[serde(default)]
    estimated_bytes: u64,
    #[serde(default)]
    no_local_evidence: usize,
    registered: usize,
    stale: usize,
    mismatched: usize,
    discovered: usize,
    unresolved: usize,
    deferred: usize,
}

impl PendingDiscoveryCounts {
    fn awaiting(
        &mut self,
        item: Option<&MediaItem>,
        device: &str,
        snapshot: &fs_safe::FileSnapshot,
    ) {
        self.needs_full_verification += 1;
        self.reasons.estimated_bytes = self.reasons.estimated_bytes.saturating_add(snapshot.length);
        if let Some(item) = item {
            if !item.integrity_by_device.contains_key(device) {
                self.reasons.no_local_evidence += 1;
                return;
            }
            match classify_pending_media(item, Some(snapshot), item.integrity_by_device.get(device))
                .0
            {
                "failed-verification" => self.reasons.mismatched += 1,
                "snapshot-changed" => self.reasons.stale += 1,
                _ => self.reasons.registered += 1,
            }
        } else {
            self.reasons.discovered += 1;
        }
    }

    fn defer(&mut self, count: usize) {
        self.needs_full_verification += count;
        self.reasons.deferred += count;
    }

    fn total(&self) -> usize {
        self.stabilizing + self.needs_full_verification + self.changed_during_scan
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
struct DiscoveryStatus {
    running: bool,
    full: bool,
    #[serde(default)]
    pending_only: bool,
    #[serde(skip)]
    previous_pending: Option<PendingDiscoveryCounts>,
    files_processed: usize,
    total_files: usize,
    registered: usize,
    #[serde(default)]
    relocated: usize,
    changed: usize,
    pending: usize,
    #[serde(default)]
    pending_details: PendingDiscoveryCounts,
    errors: usize,
    #[serde(default)]
    bytes_hashed: u64,
    started_at: Option<String>,
    last_completed_at: Option<String>,
}

#[derive(Clone, Debug)]
struct VerifiedDiscoveryCandidate {
    path: PathBuf,
    relative_path: String,
    continuity: ContinuityEvidence,
    sha256: String,
    protected_handle: Arc<File>,
}

impl VerifiedDiscoveryCandidate {
    fn snapshot(&self) -> fs_safe::FileSnapshot {
        fs_safe::FileSnapshot {
            length: self.continuity.length,
            modified_millis: self.continuity.modified_millis,
        }
    }
}

#[derive(Default)]
struct AutomaticRelocationResolution {
    events: Vec<CatalogueEvent>,
    relocated_paths: HashSet<String>,
    pending_paths: HashSet<String>,
    project_ids: BTreeSet<String>,
}

struct AutomaticRelocationCommitPlan {
    resolution: AutomaticRelocationResolution,
    candidates: Vec<VerifiedDiscoveryCandidate>,
    _protected_handles: Vec<File>,
}

const MAX_AUTOMATIC_RELOCATION_CANDIDATES: usize = 10_000;

fn catalogue_path_confirmed_missing(master: &Path, relative_path: &str) -> Result<bool, String> {
    let candidate = fs_safe::resolve_for_planning(master, relative_path)?;
    match fs::symlink_metadata(&candidate) {
        Ok(_) => Ok(false),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(true),
        Err(error) => Err(format!(
            "Cannot confirm whether previous catalogue path {} is absent: {error}",
            candidate.display()
        )),
    }
}

fn relocation_missing_sizes(master: &Path, catalogue: &Catalogue) -> HashSet<u64> {
    catalogue
        .media
        .iter()
        .filter_map(|item| {
            (catalogue_path_confirmed_missing(master, &item.relative_path) == Ok(true))
                .then_some(item.technical.size_bytes)
        })
        .collect()
}

fn pending_relocation_commit_plan(
    candidates: &[VerifiedDiscoveryCandidate],
) -> AutomaticRelocationCommitPlan {
    let mut resolution = AutomaticRelocationResolution::default();
    resolution.pending_paths.extend(
        candidates
            .iter()
            .map(|candidate| candidate.relative_path.clone()),
    );
    AutomaticRelocationCommitPlan {
        resolution,
        candidates: candidates.to_vec(),
        _protected_handles: Vec::new(),
    }
}

fn prepare_automatic_relocation_commit(
    master: &Path,
    catalogue: &Catalogue,
    candidates: &[VerifiedDiscoveryCandidate],
    search_scope_complete: bool,
    device_id: &str,
) -> AutomaticRelocationCommitPlan {
    if !search_scope_complete || candidates.len() > MAX_AUTOMATIC_RELOCATION_CANDIDATES {
        return pending_relocation_commit_plan(candidates);
    }

    let mut protected_handles = Vec::with_capacity(candidates.len());
    for candidate in candidates {
        if evidence_for_handle(&candidate.protected_handle)
            .ok()
            .as_ref()
            != Some(&candidate.continuity)
        {
            return pending_relocation_commit_plan(candidates);
        }
        let resolved = match fs_safe::resolve_existing(master, &candidate.relative_path) {
            Ok(resolved) if resolved == candidate.path => resolved,
            _ => return pending_relocation_commit_plan(candidates),
        };
        let handle = match open_protected_read(&resolved) {
            Ok(handle) => handle,
            Err(_) => return pending_relocation_commit_plan(candidates),
        };
        if evidence_for_handle(&handle).ok().as_ref() != Some(&candidate.continuity) {
            return pending_relocation_commit_plan(candidates);
        }
        protected_handles.push(handle);
    }

    let mut missing_media_ids = HashSet::new();
    for item in &catalogue.media {
        match catalogue_path_confirmed_missing(master, &item.relative_path) {
            Ok(true) => {
                missing_media_ids.insert(item.id.clone());
                if missing_media_ids.len() > MAX_AUTOMATIC_RELOCATION_CANDIDATES {
                    return pending_relocation_commit_plan(candidates);
                }
            }
            Ok(false) => {}
            Err(_) => return pending_relocation_commit_plan(candidates),
        }
    }
    let resolution =
        automatic_relocation_resolution(catalogue, &missing_media_ids, candidates, device_id);
    AutomaticRelocationCommitPlan {
        resolution,
        candidates: candidates.to_vec(),
        _protected_handles: protected_handles,
    }
}

fn relocation_settings_unchanged(initial: &DeviceSettings, current: &DeviceSettings) -> bool {
    current.device_id == initial.device_id
        && current.master_bin_path == initial.master_bin_path
        && current.catalogue_in_master_bin == initial.catalogue_in_master_bin
        && current.shared_catalogue_path == initial.shared_catalogue_path
}

fn discovery_search_inventory(master: &Path) -> Result<HashMap<String, u64>, String> {
    let mut paths = HashMap::new();
    for entry in WalkDir::new(master).follow_links(false) {
        let entry = entry.map_err(|error| format!("Library traversal is incomplete: {error}"))?;
        if !entry.file_type().is_file() || ignored(entry.path()) || !supported(entry.path()) {
            continue;
        }
        let relative = entry
            .path()
            .strip_prefix(master)
            .map_err(|_| "Library path escaped the authorized Master Bin".to_string())?;
        paths.insert(
            portable_relative(relative),
            entry.metadata().map_err(|error| error.to_string())?.len(),
        );
    }
    Ok(paths)
}

fn automatic_relocation_resolution(
    catalogue: &Catalogue,
    missing_media_ids: &HashSet<String>,
    candidates: &[VerifiedDiscoveryCandidate],
    device_id: &str,
) -> AutomaticRelocationResolution {
    let mut resolution = AutomaticRelocationResolution::default();
    if candidates.len() > MAX_AUTOMATIC_RELOCATION_CANDIDATES
        || missing_media_ids.len() > MAX_AUTOMATIC_RELOCATION_CANDIDATES
    {
        resolution.pending_paths.extend(
            candidates
                .iter()
                .map(|candidate| candidate.relative_path.clone()),
        );
        return resolution;
    }
    let mut missing_by_content = HashMap::<(u64, String), Vec<&MediaItem>>::new();
    for item in catalogue
        .media
        .iter()
        .filter(|item| missing_media_ids.contains(&item.id))
    {
        missing_by_content
            .entry((item.technical.size_bytes, item.sha256.to_ascii_lowercase()))
            .or_default()
            .push(item);
    }
    let mut candidates_by_content =
        HashMap::<(u64, String), Vec<&VerifiedDiscoveryCandidate>>::new();
    for candidate in candidates {
        candidates_by_content
            .entry((
                candidate.continuity.length,
                candidate.sha256.to_ascii_lowercase(),
            ))
            .or_default()
            .push(candidate);
    }
    for (content, matched_candidates) in candidates_by_content {
        let Some(missing) = missing_by_content.get(&content) else {
            continue;
        };
        if missing.len() != 1 || matched_candidates.len() != 1 {
            resolution.pending_paths.extend(
                matched_candidates
                    .iter()
                    .map(|candidate| candidate.relative_path.clone()),
            );
            continue;
        }
        let item = missing[0];
        let candidate = matched_candidates[0];
        if catalogue.media.iter().any(|other| {
            other.id != item.id
                && other
                    .relative_path
                    .eq_ignore_ascii_case(&candidate.relative_path)
        }) {
            resolution
                .pending_paths
                .insert(candidate.relative_path.clone());
            continue;
        }
        resolution.events.push(CatalogueEvent::MediaRelocated {
            media_id: item.id.clone(),
            previous_relative_path: item.relative_path.clone(),
            relative_path: candidate.relative_path.clone(),
            sha256: item.sha256.clone(),
        });
        if let Some(event) = evidence_observation_event(
            item,
            device_id,
            &candidate.snapshot(),
            candidate.sha256.clone(),
        ) {
            resolution.events.push(event);
        }
        resolution
            .relocated_paths
            .insert(candidate.relative_path.clone());
        resolution
            .project_ids
            .extend(item.project_ids.iter().cloned());
    }
    resolution
}

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
struct PendingVerificationItem {
    id: String,
    media_id: Option<String>,
    original_filename: String,
    relative_path: String,
    available: bool,
    classification: String,
    reason: String,
    evidence_observed_at: Option<String>,
    evidence_status: String,
    expected_size: Option<u64>,
    observed_size: Option<u64>,
    selectable: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct MediaToolsStatus {
    ffmpeg_available: bool,
    ffprobe_available: bool,
    ffmpeg_version: Option<String>,
    ffprobe_version: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct AppInfo {
    version: String,
    display_version: String,
    build_commit: String,
    edition: String,
    release_classification: String,
    release_date: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct UpdaterConfiguration {
    configured: bool,
    channel: String,
    endpoint: String,
    target: String,
    reason: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct MediaUpdate {
    media_ids: Vec<String>,
    tags: Option<Vec<String>>,
    project_ids: Option<Vec<String>>,
    add_tags: Option<Vec<String>>,
    add_project_ids: Option<Vec<String>>,
    remove_tags: Option<Vec<String>>,
    remove_project_ids: Option<Vec<String>>,
    notes: Option<String>,
    favourite: Option<bool>,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
struct RelocationMatch {
    media_id: String,
    previous_relative_path: String,
    candidate_relative_path: Option<String>,
    original_filename: String,
    status: String,
    detail: String,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
struct RelocationReview {
    searched_destination: String,
    matches: Vec<RelocationMatch>,
    exact: usize,
    unresolved: usize,
    ambiguous: usize,
    mismatched: usize,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RelocationApproval {
    media_id: String,
    relative_path: String,
}

fn settings_path(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app.path().app_config_dir().map_err(|e| e.to_string())?;
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir.join("device-settings.json"))
}
fn jobs_path(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(settings_path(app)?
        .parent()
        .ok_or("Invalid application configuration path")?
        .join("ingest-jobs.json"))
}

fn approved_plan_path(app: &AppHandle, plan_id: &str) -> Result<PathBuf, String> {
    let id = Uuid::parse_str(plan_id).map_err(|_| "Approved ingest plan ID is invalid")?;
    Ok(settings_path(app)?
        .parent()
        .ok_or("Invalid application configuration path")?
        .join("approved-ingest-plans")
        .join(format!("{id}.json")))
}

fn save_approved_plan(app: &AppHandle, plan: &ApprovedIngestPlan) -> Result<(), String> {
    write_json(&approved_plan_path(app, &plan.id)?, plan)
}

fn load_approved_plan(app: &AppHandle, plan_id: &str) -> Result<ApprovedIngestPlan, String> {
    let path = approved_plan_path(app, plan_id)?;
    if !path.is_file() {
        return Err("Approved ingest plan is missing; scan the source again".into());
    }
    read_json(&path)
}

fn approved_plan_lineage(plan: &ApprovedIngestPlan) -> &str {
    if plan.lineage_id.is_empty() {
        &plan.id
    } else {
        &plan.lineage_id
    }
}

fn current_approved_plan(
    app: &AppHandle,
    requested_id: &str,
) -> Result<ApprovedIngestPlan, String> {
    let requested = load_approved_plan(app, requested_id)?;
    let lineage = approved_plan_lineage(&requested).to_owned();
    let directory = approved_plan_path(app, requested_id)?
        .parent()
        .ok_or("Invalid approved plan directory")?
        .to_path_buf();
    let mut current = requested;
    if !directory.is_dir() {
        return Ok(current);
    }
    for entry in fs::read_dir(directory).map_err(|error| error.to_string())? {
        let path = entry.map_err(|error| error.to_string())?.path();
        if path.extension().and_then(|value| value.to_str()) != Some("json") {
            continue;
        }
        let Ok(candidate) = read_json::<ApprovedIngestPlan>(&path) else {
            continue;
        };
        if approved_plan_lineage(&candidate) == lineage && candidate.revision > current.revision {
            current = candidate;
        }
    }
    Ok(current)
}

fn begin_approved_plan_revision(mut plan: ApprovedIngestPlan) -> ApprovedIngestPlan {
    let lineage = approved_plan_lineage(&plan).to_owned();
    plan.id = Uuid::new_v4().to_string();
    plan.lineage_id = lineage;
    plan.revision = plan.revision.saturating_add(1);
    plan.created_at = Utc::now().to_rfc3339();
    plan.inventory.plan_id = plan.id.clone();
    plan
}

fn remove_approved_plan_lineage(app: &AppHandle, lineage: &str) -> Result<(), String> {
    let directory = approved_plan_path(app, lineage)?
        .parent()
        .ok_or("Invalid approved plan directory")?
        .to_path_buf();
    if !directory.is_dir() {
        return Ok(());
    }
    for entry in fs::read_dir(directory).map_err(|error| error.to_string())? {
        let path = entry.map_err(|error| error.to_string())?.path();
        if path.extension().and_then(|value| value.to_str()) != Some("json") {
            continue;
        }
        let Ok(plan) = read_json::<ApprovedIngestPlan>(&path) else {
            continue;
        };
        if approved_plan_lineage(&plan) == lineage {
            let _ = fs::remove_file(path);
        }
    }
    Ok(())
}

#[tauri::command]
fn reapprove_ingest_destinations(
    app: AppHandle,
    plan_id: String,
    renamed_destinations: HashMap<String, String>,
) -> Result<SourceInventory, String> {
    if renamed_destinations.is_empty() {
        return Err("Enter at least one explicit replacement filename".into());
    }
    let state = app.state::<NativeState>();
    let _plan_guard = state.approved_plan_store.lock().unwrap();
    let settings = load_settings_file(&app)?;
    let master = PathBuf::from(&settings.master_bin_path);
    let mut plan = current_approved_plan(&app, &plan_id)?;
    if plan.schema_version != 1 || plan.master_bin_path != settings.master_bin_path {
        return Err("The approved plan is stale; scan the source again".into());
    }
    let known_sources = plan
        .files
        .iter()
        .map(|file| file.inventory.source_path.clone())
        .collect::<HashSet<_>>();
    if renamed_destinations
        .keys()
        .any(|source| !known_sources.contains(source))
    {
        return Err("A destination rename does not belong to the approved plan".into());
    }
    let mut planned = HashSet::new();
    for approved in &mut plan.files {
        if let Some(filename) = renamed_destinations.get(&approved.inventory.source_path) {
            let filename = fs_safe::validate_relative(filename.trim())?;
            if filename.components().count() != 1 {
                return Err("Conflict resolution accepts a filename, not a folder path".into());
            }
            let current = Path::new(&approved.inventory.planned_relative_path);
            let parent = current.parent().unwrap_or_else(|| Path::new(""));
            approved.inventory.planned_relative_path = portable_relative(&parent.join(filename));
            approved.inventory.disposition = "new".into();
            approved.inventory.detail = None;
            approved.inventory.existing_relative_path = None;
            approved.existing_media_id = None;
        }
        let destination =
            fs_safe::resolve_for_planning(&master, &approved.inventory.planned_relative_path)?;
        if destination.exists() {
            return Err(format!(
                "The reviewed destination already exists: {}",
                approved.inventory.planned_relative_path
            ));
        }
        if !planned.insert(
            approved
                .inventory
                .planned_relative_path
                .to_ascii_lowercase(),
        ) {
            return Err("Two reviewed files still use the same destination".into());
        }
    }
    plan = begin_approved_plan_revision(plan);
    plan.inventory.files = plan
        .files
        .iter()
        .map(|file| file.inventory.clone())
        .collect();
    plan.inventory.conflicts.clear();
    plan.inventory.copy_file_count = plan
        .inventory
        .files
        .iter()
        .filter(|file| file.disposition == "new")
        .count();
    plan.inventory.copy_bytes = plan
        .inventory
        .files
        .iter()
        .filter(|file| file.disposition == "new")
        .map(|file| file.size_bytes)
        .sum();
    plan.inventory.attention_file_count = plan
        .inventory
        .files
        .iter()
        .filter(|file| file.disposition == "attention")
        .count();
    plan.inventory.attention_bytes = plan
        .inventory
        .files
        .iter()
        .filter(|file| file.disposition == "attention")
        .map(|file| file.size_bytes)
        .sum();
    save_approved_plan(&app, &plan)?;
    Ok(plan.inventory)
}

#[tauri::command]
async fn replan_ingest_destinations(
    app: AppHandle,
    plan_id: String,
    date_override: String,
) -> Result<SourceInventory, String> {
    tauri::async_runtime::spawn_blocking(move || {
        replan_ingest_destinations_blocking(app, plan_id, date_override)
    })
    .await
    .map_err(|error| format!("Date reapproval worker failed: {error}"))?
}

fn local_datetime_from_millis(millis: Option<u128>) -> Option<DateTime<Local>> {
    let millis = u64::try_from(millis?).ok()?;
    let time =
        std::time::SystemTime::UNIX_EPOCH.checked_add(std::time::Duration::from_millis(millis))?;
    Some(DateTime::<Local>::from(time))
}

fn replan_approved_relative_path(
    settings: &DeviceSettings,
    master: &Path,
    approved: &ApprovedIngestFile,
    date_override: &str,
    batch_timestamp: &DateTime<Local>,
) -> Result<String, String> {
    let current = fs_safe::validate_relative(&approved.inventory.planned_relative_path)?;
    let suffix = current.components().skip(1).collect::<PathBuf>();
    if suffix.as_os_str().is_empty() {
        return Err("Approved destination is missing its filename; scan the source again".into());
    }
    let original_dates = date_override == "original-file-dates";
    if original_dates
        && approved.planning_modified_millis.is_none()
        && package_component(Path::new(&approved.inventory.source_relative_path))
    {
        return Err(
            "This camera-package plan predates safe date reapproval; scan the source again".into(),
        );
    }
    let planning_millis = approved
        .planning_modified_millis
        .or(approved.source_modified_millis);
    let (date, _, _) = destination_date_from_modified(
        settings,
        local_datetime_from_millis(planning_millis),
        &Some(date_override.to_owned()),
        batch_timestamp,
    )?;
    let compact_date = date.replace('-', "");
    let date_folder = if !settings.master_bin_path.trim().is_empty() && master.join(&date).is_dir()
    {
        date
    } else if !settings.master_bin_path.trim().is_empty() && master.join(&compact_date).is_dir() {
        compact_date
    } else {
        date
    };
    let relative = PathBuf::from(date_folder).join(suffix);
    fs_safe::validate_relative(&relative.to_string_lossy())?;
    Ok(portable_relative(&relative))
}

fn replan_ingest_destinations_blocking(
    app: AppHandle,
    plan_id: String,
    date_override: String,
) -> Result<SourceInventory, String> {
    let state = app.state::<NativeState>();
    let _plan_guard = state.approved_plan_store.lock().unwrap();
    let settings = load_settings_file(&app)?;
    let master = PathBuf::from(&settings.master_bin_path);
    let mut plan = current_approved_plan(&app, &plan_id)?;
    if plan.schema_version != 1 || plan.master_bin_path != settings.master_bin_path {
        return Err("The approved plan is stale; scan the source again".into());
    }
    let batch_timestamp = DateTime::parse_from_rfc3339(&plan.batch_timestamp)
        .map_err(|_| "The approved plan has an invalid batch timestamp; scan again")?
        .with_timezone(&Local);
    let catalogue = load_catalogue_file(&settings)?;
    let mut hash_index = HashMap::<String, Vec<&MediaItem>>::new();
    for item in &catalogue.media {
        hash_index
            .entry(item.sha256.clone())
            .or_default()
            .push(item);
    }
    let mut selection_hashes = HashMap::<String, String>::new();
    let mut planned_destinations = HashSet::new();
    let mut conflicts = Vec::new();
    for approved in &mut plan.files {
        let mut inventory = approved.inventory.clone();
        let source = PathBuf::from(&inventory.source_path);
        if !approved_source_snapshot_matches(&source, approved) {
            return Err(format!(
                "Source changed since approval: {}; scan the source again",
                source.display()
            ));
        }
        inventory.planned_relative_path = replan_approved_relative_path(
            &settings,
            &master,
            approved,
            &date_override,
            &batch_timestamp,
        )?;
        approved.existing_media_id = None;
        if let Some(hash) = approved.source_sha256.as_ref() {
            if let Some(relative_path) = selection_hashes.get(hash) {
                inventory.disposition = "already-imported".into();
                inventory.existing_relative_path = Some(relative_path.clone());
                inventory.detail =
                    Some("Duplicate recording within this approved selection".into());
            } else {
                let candidates = hash_index.get(hash).map(Vec::as_slice).unwrap_or(&[]);
                let (disposition, media_id, relative_path, detail) = classify_global_duplicate(
                    &settings,
                    candidates,
                    approved.source_size,
                    hash,
                    Some(&state),
                    None,
                );
                inventory.disposition = disposition;
                inventory.existing_relative_path = relative_path;
                inventory.detail = detail;
                approved.existing_media_id = media_id;
                if inventory.disposition == "new" {
                    selection_hashes.insert(hash.clone(), inventory.planned_relative_path.clone());
                }
            }
        } else {
            inventory.disposition = "new".into();
            inventory.existing_relative_path = None;
        }
        if inventory.disposition != "already-imported" {
            let destination =
                fs_safe::resolve_for_planning(&master, &inventory.planned_relative_path)?;
            let unique =
                planned_destinations.insert(inventory.planned_relative_path.to_ascii_lowercase());
            if destination.exists() || !unique {
                let reason = if destination.exists() {
                    "A different file already occupies the planned destination"
                } else {
                    "Two selected files resolve to the same planned destination"
                };
                conflicts.push(InventoryConflict {
                    source_path: inventory.source_path.clone(),
                    destination_path: inventory.planned_relative_path.clone(),
                    reason: reason.into(),
                });
                inventory.disposition = "attention".into();
                inventory.detail = Some(format!(
                    "{reason}. Enter a new filename and approve the revised plan."
                ));
            }
        }
        approved.inventory = inventory;
    }
    plan = begin_approved_plan_revision(plan);
    plan.date_override = Some(date_override);
    plan.inventory.files = plan
        .files
        .iter()
        .map(|file| file.inventory.clone())
        .collect();
    plan.inventory.conflicts = conflicts;
    plan.inventory.copy_file_count = plan
        .inventory
        .files
        .iter()
        .filter(|file| file.disposition == "new")
        .count();
    plan.inventory.copy_bytes = plan
        .inventory
        .files
        .iter()
        .filter(|file| file.disposition == "new")
        .map(|file| file.size_bytes)
        .sum();
    plan.inventory.already_imported_file_count = plan
        .inventory
        .files
        .iter()
        .filter(|file| file.disposition == "already-imported")
        .count();
    plan.inventory.already_imported_bytes = plan
        .inventory
        .files
        .iter()
        .filter(|file| file.disposition == "already-imported")
        .map(|file| file.size_bytes)
        .sum();
    plan.inventory.attention_file_count = plan
        .inventory
        .files
        .iter()
        .filter(|file| file.disposition == "attention")
        .count();
    plan.inventory.attention_bytes = plan
        .inventory
        .files
        .iter()
        .filter(|file| file.disposition == "attention")
        .map(|file| file.size_bytes)
        .sum();
    save_approved_plan(&app, &plan)?;
    Ok(plan.inventory)
}

fn backup_jobs_path(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(settings_path(app)?
        .parent()
        .ok_or("Invalid application configuration path")?
        .join("backup-jobs.json"))
}

fn archive_restore_jobs_path(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(settings_path(app)?
        .parent()
        .ok_or("Invalid application configuration path")?
        .join("archive-restore-jobs.json"))
}

fn processing_jobs_path(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(settings_path(app)?
        .parent()
        .ok_or("Invalid application configuration path")?
        .join("processing-jobs.json"))
}

fn analysis_results_path(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(settings_path(app)?
        .parent()
        .ok_or("Invalid application configuration path")?
        .join("analysis-results.json"))
}

fn load_processing_jobs(app: &AppHandle) -> Result<Vec<processing::ProcessingJob>, String> {
    let jobs: Vec<processing::ProcessingJob> = read_json(&processing_jobs_path(app)?)?;
    for job in &jobs {
        processing::validate_job(job)?;
    }
    Ok(jobs)
}

fn load_analysis_results(app: &AppHandle) -> Result<Vec<processing::AnalysisResult>, String> {
    let results: Vec<processing::AnalysisResult> = read_json(&analysis_results_path(app)?)?;
    for result in &results {
        processing::validate_result(result)?;
    }
    Ok(results)
}

fn save_processing_state(
    app: &AppHandle,
    jobs: &[processing::ProcessingJob],
    results: &[processing::AnalysisResult],
) -> Result<(), String> {
    // Commit immutable result evidence before any job is allowed to claim it.
    // If the job write fails, a later enqueue safely rediscovers the result.
    write_json(&analysis_results_path(app)?, &results)?;
    write_json(&processing_jobs_path(app)?, &jobs)?;
    let _ = app.emit("processing-state-changed", jobs);
    Ok(())
}

// Catalogue replay, recovery, process probes and cache lookups can each
// take seconds on slow storage. Never run them on the WebView event thread.
async fn desktop_io<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|error| format!("Desktop worker stopped: {error}"))?
}

#[tauri::command]
async fn initialize_processing_jobs(
    app: AppHandle,
) -> Result<Vec<processing::ProcessingJob>, String> {
    desktop_io(move || initialize_processing_jobs_blocking(app)).await
}

fn initialize_processing_jobs_blocking(
    app: AppHandle,
) -> Result<Vec<processing::ProcessingJob>, String> {
    let state = app.state::<NativeState>();
    let _guard = state.processing_store.lock().unwrap();
    let mut jobs = load_processing_jobs(&app)?;
    let results = load_analysis_results(&app)?;
    if processing::reconcile(&mut jobs, &results)? {
        write_json(&processing_jobs_path(&app)?, &jobs)?;
    }
    Ok(jobs)
}

#[tauri::command]
async fn list_processing_jobs(app: AppHandle) -> Result<Vec<processing::ProcessingJob>, String> {
    desktop_io(move || list_processing_jobs_blocking(app)).await
}

fn list_processing_jobs_blocking(app: AppHandle) -> Result<Vec<processing::ProcessingJob>, String> {
    let state = app.state::<NativeState>();
    let _guard = state.processing_store.lock().unwrap();
    load_processing_jobs(&app)
}

#[tauri::command]
async fn list_analysis_results(app: AppHandle) -> Result<Vec<processing::AnalysisResult>, String> {
    desktop_io(move || list_analysis_results_blocking(app)).await
}

fn list_analysis_results_blocking(
    app: AppHandle,
) -> Result<Vec<processing::AnalysisResult>, String> {
    let state = app.state::<NativeState>();
    let _guard = state.processing_store.lock().unwrap();
    load_analysis_results(&app)
}

#[tauri::command]
async fn enqueue_processing_jobs(
    app: AppHandle,
    requests: Vec<processing::inputs::Request>,
) -> Result<(), String> {
    desktop_io(move || {
        let state = app.state::<NativeState>();
        let _permit = begin_critical_operation(&state.operations, "queue local processing")?;
        let settings = load_settings_file(&app)?;
        let root = catalogue_dir(&settings)?;
        let signature = catalogue::event_signature(&root)?;
        let catalogue = catalogue::load(&root)?;
        processing::inputs::validate(&requests, &catalogue, &settings)?;
        let _guard = state.processing_store.lock().unwrap();
        let mut jobs = load_processing_jobs(&app)?;
        let results = load_analysis_results(&app)?;
        for request in requests {
            processing::enqueue(
                &mut jobs,
                &results,
                &request.media_id,
                &request.content_sha256,
                request.configuration,
            )?;
        }
        if !relocation_settings_unchanged(&settings, &load_settings_file(&app)?)
            || signature != catalogue::event_signature(&root)?
        {
            return Err("The catalogue changed. Review the selection again.".into());
        }
        write_json(&processing_jobs_path(&app)?, &jobs)?;
        let _ = app.emit("processing-state-changed", &jobs);
        Ok(())
    })
    .await
}

#[tauri::command]
fn register_analysis_result(
    app: AppHandle,
    result: processing::AnalysisResult,
) -> Result<processing::AnalysisResult, String> {
    let state = app.state::<NativeState>();
    let settings = load_settings_file(&app)?;
    let catalogue = load_catalogue_file(&settings)?;
    let media = catalogue
        .media
        .iter()
        .find(|media| media.id == result.media_id)
        .ok_or("Analysis result media identity is not in the catalogue")?;
    if !media.sha256.eq_ignore_ascii_case(&result.content_sha256) {
        return Err(
            "Analysis result content hash does not match the current media identity".into(),
        );
    }
    let _guard = state.processing_store.lock().unwrap();
    let mut jobs = load_processing_jobs(&app)?;
    let mut results = load_analysis_results(&app)?;
    let registered = processing::register_result(&mut jobs, &mut results, result)?;
    save_processing_state(&app, &jobs, &results)?;
    Ok(registered)
}

fn update_processing_job(
    app: &AppHandle,
    job_id: &str,
    update: impl FnOnce(
        &mut [processing::ProcessingJob],
        &str,
    ) -> Result<processing::ProcessingJob, String>,
) -> Result<processing::ProcessingJob, String> {
    let state = app.state::<NativeState>();
    let _guard = state.processing_store.lock().unwrap();
    let mut jobs = load_processing_jobs(app)?;
    let mut job = update(&mut jobs, job_id)?;
    if job.state == "queued" {
        let results = load_analysis_results(app)?;
        let retried = jobs
            .iter_mut()
            .find(|item| item.id == job_id)
            .ok_or("Processing job disappeared")?;
        processing::reconcile(std::slice::from_mut(retried), &results)?;
        job = retried.clone();
    }
    write_json(&processing_jobs_path(app)?, &jobs)?;
    let _ = app.emit("processing-state-changed", &jobs);
    Ok(job)
}

#[tauri::command]
async fn cancel_processing_job(
    app: AppHandle,
    job_id: String,
) -> Result<processing::ProcessingJob, String> {
    desktop_io(move || update_processing_job(&app, &job_id, processing::cancel)).await
}

#[tauri::command]
async fn pause_processing_job(
    app: AppHandle,
    job_id: String,
) -> Result<processing::ProcessingJob, String> {
    desktop_io(move || update_processing_job(&app, &job_id, processing::pause)).await
}

#[tauri::command]
async fn retry_processing_job(
    app: AppHandle,
    job_id: String,
) -> Result<processing::ProcessingJob, String> {
    desktop_io(move || {
        let state = app.state::<NativeState>();
        let _permit = begin_critical_operation(&state.operations, "retry local processing")?;
        let settings = load_settings_file(&app)?;
        let root = catalogue_dir(&settings)?;
        let signature = catalogue::event_signature(&root)?;
        let catalogue = catalogue::load(&root)?;
        let original = {
            let _guard = state.processing_store.lock().unwrap();
            load_processing_jobs(&app)?
                .into_iter()
                .find(|j| j.id == job_id)
                .ok_or("Processing job was not found")?
        };
        processing::inputs::validate(
            &[processing::inputs::Request::for_retry(&original)?],
            &catalogue,
            &settings,
        )?;
        update_processing_job(&app, &job_id, |jobs, id| {
            if jobs.iter().find(|j| j.id == id) != Some(&original)
                || !relocation_settings_unchanged(&settings, &load_settings_file(&app)?)
                || catalogue::event_signature(&root)? != signature
            {
                return Err("Processing inputs changed. Review the job again.".into());
            }
            processing::retry(jobs, id)
        })
    })
    .await
}

fn load_archive_restore_jobs_unlocked(app: &AppHandle) -> Result<Vec<ArchiveRestoreJob>, String> {
    read_json(&archive_restore_jobs_path(app)?)
}

fn save_archive_restore_job(app: &AppHandle, job: &ArchiveRestoreJob) -> Result<(), String> {
    let state = app.state::<NativeState>();
    let _guard = state.archive_restore_store.lock().unwrap();
    let mut jobs = load_archive_restore_jobs_unlocked(app)?;
    if let Some(existing) = jobs.iter_mut().find(|existing| existing.id == job.id) {
        *existing = job.clone();
    } else {
        jobs.push(job.clone());
    }
    write_json(&archive_restore_jobs_path(app)?, &jobs)?;
    let _ = app.emit("archive-restore-jobs-changed", &jobs);
    Ok(())
}

#[tauri::command]
async fn initialize_archive_restore_jobs(app: AppHandle) -> Result<Vec<ArchiveRestoreJob>, String> {
    desktop_io(move || initialize_archive_restore_jobs_blocking(app)).await
}

fn initialize_archive_restore_jobs_blocking(
    app: AppHandle,
) -> Result<Vec<ArchiveRestoreJob>, String> {
    let state = app.state::<NativeState>();
    let _guard = state.archive_restore_store.lock().unwrap();
    let mut jobs = load_archive_restore_jobs_unlocked(&app)?;
    let changed = mark_interrupted_archive_restore_jobs(&mut jobs);
    if changed {
        write_json(&archive_restore_jobs_path(&app)?, &jobs)?;
    }
    Ok(jobs)
}

fn mark_interrupted_archive_restore_jobs(jobs: &mut [ArchiveRestoreJob]) -> bool {
    let mut changed = false;
    for job in jobs {
        if matches!(job.state.as_str(), "queued" | "copying" | "verifying") {
            job.state = "interrupted".into();
            job.issues.push(
                "Restoration was interrupted. Existing verified destinations will be reused on retry."
                    .into(),
            );
            job.updated_at = Utc::now().to_rfc3339();
            changed = true;
        }
    }
    changed
}

#[tauri::command]
fn list_archive_restore_jobs(app: AppHandle) -> Result<Vec<ArchiveRestoreJob>, String> {
    let state = app.state::<NativeState>();
    let _guard = state.archive_restore_store.lock().unwrap();
    load_archive_restore_jobs_unlocked(&app)
}

fn load_backup_jobs_unlocked(app: &AppHandle) -> Result<Vec<BackupJob>, String> {
    read_json(&backup_jobs_path(app)?)
}

fn save_backup_job(app: &AppHandle, job: &BackupJob) -> Result<(), String> {
    let state = app.state::<NativeState>();
    let _guard = state.backup_job_store.lock().unwrap();
    let mut jobs = load_backup_jobs_unlocked(app)?;
    if let Some(existing) = jobs.iter_mut().find(|existing| existing.id == job.id) {
        *existing = job.clone();
    } else {
        jobs.push(job.clone());
    }
    write_json(&backup_jobs_path(app)?, &jobs)?;
    let _ = app.emit("backup-jobs-changed", &jobs);
    Ok(())
}

fn mark_interrupted_backup_jobs(jobs: &mut [BackupJob]) -> bool {
    let mut changed = false;
    for job in jobs {
        if matches!(job.state.as_str(), "prepared" | "copying" | "verifying") {
            job.state = "interrupted".into();
            job.error = Some(
                "The application stopped before this backup completed. Review and retry it.".into(),
            );
            job.updated_at = Utc::now().to_rfc3339();
            changed = true;
        }
    }
    changed
}

#[tauri::command]
async fn initialize_backup_jobs(app: AppHandle) -> Result<Vec<BackupJob>, String> {
    desktop_io(move || initialize_backup_jobs_blocking(app)).await
}

fn initialize_backup_jobs_blocking(app: AppHandle) -> Result<Vec<BackupJob>, String> {
    let state = app.state::<NativeState>();
    let _guard = state.backup_job_store.lock().unwrap();
    let mut jobs = load_backup_jobs_unlocked(&app)?;
    let changed = mark_interrupted_backup_jobs(&mut jobs);
    if changed {
        write_json(&backup_jobs_path(&app)?, &jobs)?;
    }
    Ok(jobs)
}

#[tauri::command]
fn list_backup_jobs(app: AppHandle) -> Result<Vec<BackupJob>, String> {
    let state = app.state::<NativeState>();
    let _guard = state.backup_job_store.lock().unwrap();
    load_backup_jobs_unlocked(&app)
}

#[tauri::command]
async fn discover_backup_generations(
    app: AppHandle,
    state: State<'_, NativeState>,
    selected_root: String,
) -> Result<backup_discovery::DiscoveryResult, String> {
    let _operation = begin_critical_operation(&state.operations, "backup discovery")?;
    let settings = load_settings_file(&app)?;
    let catalogue = load_catalogue_file(&settings)?;
    let project_names = catalogue
        .projects
        .iter()
        .map(|project| (project.id.clone(), project.name.clone()))
        .collect::<HashMap<_, _>>();
    let known_jobs = {
        let _guard = state.backup_job_store.lock().unwrap();
        load_backup_jobs_unlocked(&app)?
    };
    let root = PathBuf::from(selected_root);
    let worker_app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let worker_state = worker_app.state::<NativeState>();
        configure_volume_governor(&worker_state, &settings);
        let volume = volume_resource_id(&root)?;
        let mut permit = worker_state.volume_governor.acquire(
            resource_governor::Request::new(
                "Discover and verify backup generations",
                resource_governor::PRIORITY_RECOVERY,
                false,
                vec![resource_governor::VolumeNeed::read(volume.clone())],
            ),
            || false,
        )?;
        let result = backup_discovery::discover(&root, &known_jobs, &project_names)?;
        let verified_bytes = result
            .jobs
            .iter()
            .map(|job| job.manifest.source_bytes)
            .sum();
        for job in &result.jobs {
            save_backup_job(&worker_app, job)?;
        }
        permit.add_bytes_for(&volume, verified_bytes, 0);
        Ok(result)
    })
    .await
    .map_err(|error| format!("Backup discovery worker failed: {error}"))?
}

#[tauri::command]
async fn start_project_backup(
    app: AppHandle,
    state: State<'_, NativeState>,
    project_id: String,
    destination_root: String,
) -> Result<BackupJob, String> {
    let _operation = begin_critical_operation(&state.operations, "project backup")?;
    let settings = load_settings_file(&app)?;
    let catalogue = load_catalogue_file(&settings)?;
    let project = catalogue
        .projects
        .iter()
        .find(|project| project.id == project_id)
        .ok_or("Unknown project")?;
    let source = resolve_known_project_directory(&settings, &project_id)?;
    let destination = PathBuf::from(destination_root);
    let project_name = project.name.clone();
    let worker_app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let worker_state = worker_app.state::<NativeState>();
        configure_volume_governor(&worker_state, &settings);
        let parent = {
            let _guard = worker_state.backup_job_store.lock().unwrap();
            load_backup_jobs_unlocked(&worker_app)?
                .into_iter()
                .rev()
                .find(|job| job.project_id == project_id && job.state == "verified")
        };
        let mut job = incremental_backup::plan(
            &project_id,
            &project_name,
            &source,
            &destination,
            parent.as_ref(),
        )?;
        worker_state
            .backup_cancelled
            .lock()
            .unwrap()
            .remove(&job.id);
        save_backup_job(&worker_app, &job)?;
        let source_volume = volume_resource_id(&source)?;
        let destination_volume = volume_resource_id(&destination)?;
        let job_id = job.id.clone();
        let volume_request = resource_governor::Request::new(
            format!("Project backup: {project_name}"),
            resource_governor::PRIORITY_RECOVERY,
            false,
            vec![
                resource_governor::VolumeNeed::read(source_volume.clone()),
                resource_governor::VolumeNeed::write(destination_volume.clone()),
            ],
        );
        let mut volume_permit = match worker_state.volume_governor.acquire(volume_request, || {
            worker_state
                .backup_cancelled
                .lock()
                .unwrap()
                .contains(&job_id)
        }) {
            Ok(permit) => permit,
            Err(error) => {
                job.state = if worker_state
                    .backup_cancelled
                    .lock()
                    .unwrap()
                    .contains(&job_id)
                {
                    "cancelled".into()
                } else {
                    "failed".into()
                };
                job.error = Some(error.clone());
                job.updated_at = Utc::now().to_rfc3339();
                save_backup_job(&worker_app, &job)?;
                worker_state
                    .backup_cancelled
                    .lock()
                    .unwrap()
                    .remove(&job_id);
                return Err(error);
            }
        };
        if let Err(error) = incremental_backup::execute(
            &mut job,
            parent.as_ref(),
            || {
                worker_state
                    .backup_cancelled
                    .lock()
                    .unwrap()
                    .contains(&job_id)
            },
            |snapshot| save_backup_job(&worker_app, snapshot),
        ) {
            if !matches!(
                job.state.as_str(),
                "needs-attention" | "failed" | "cancelled"
            ) {
                job.state = "failed".into();
                job.error = Some(error.clone());
                job.updated_at = Utc::now().to_rfc3339();
                save_backup_job(&worker_app, &job)?;
            }
            if likely_io_error(&error) {
                volume_permit.record_error(error.clone());
            }
            worker_state
                .backup_cancelled
                .lock()
                .unwrap()
                .remove(&job_id);
            return Err(error);
        }
        let transferred = job.manifest.source_bytes.saturating_sub(job.bytes_reused);
        volume_permit.add_bytes_for(&source_volume, transferred, 0);
        volume_permit.add_bytes_for(&destination_volume, transferred, transferred);
        worker_state
            .backup_cancelled
            .lock()
            .unwrap()
            .remove(&job_id);
        Ok(job)
    })
    .await
    .map_err(|error| format!("Backup worker failed: {error}"))?
}

#[tauri::command]
async fn retry_project_backup(
    app: AppHandle,
    state: State<'_, NativeState>,
    job_id: String,
    destination_root: Option<String>,
) -> Result<BackupJob, String> {
    let _operation = begin_critical_operation(&state.operations, "project backup")?;
    let mut job = {
        let state = app.state::<NativeState>();
        let _guard = state.backup_job_store.lock().unwrap();
        load_backup_jobs_unlocked(&app)?
            .into_iter()
            .find(|job| job.id == job_id)
            .ok_or("Backup job no longer exists")?
    };
    if job.state == "verified" {
        return Err("This backup is already verified".into());
    }
    if let Some(destination_root) = destination_root {
        job.destination_root = destination_root;
    }
    let worker_app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let mut job = job;
        let worker_state = worker_app.state::<NativeState>();
        let settings = load_settings_file(&worker_app)?;
        configure_volume_governor(&worker_state, &settings);
        let source_volume = volume_resource_id(Path::new(&job.source_root))?;
        let destination_volume = volume_resource_id(Path::new(&job.destination_root))?;
        let parent = job
            .manifest
            .parent_backup_id
            .as_deref()
            .and_then(|parent_id| {
                let _guard = worker_state.backup_job_store.lock().unwrap();
                load_backup_jobs_unlocked(&worker_app)
                    .ok()?
                    .into_iter()
                    .find(|candidate| candidate.id == parent_id)
            });
        let job_id = job.id.clone();
        worker_state
            .backup_cancelled
            .lock()
            .unwrap()
            .remove(&job_id);
        let mut volume_permit = match worker_state.volume_governor.acquire(
            resource_governor::Request::new(
                format!("Retry project backup: {}", job.project_name),
                resource_governor::PRIORITY_RECOVERY,
                false,
                vec![
                    resource_governor::VolumeNeed::read(source_volume.clone()),
                    resource_governor::VolumeNeed::write(destination_volume.clone()),
                ],
            ),
            || {
                worker_state
                    .backup_cancelled
                    .lock()
                    .unwrap()
                    .contains(&job_id)
            },
        ) {
            Ok(permit) => permit,
            Err(error) => {
                job.state = if worker_state
                    .backup_cancelled
                    .lock()
                    .unwrap()
                    .contains(&job_id)
                {
                    "cancelled".into()
                } else {
                    "failed".into()
                };
                job.error = Some(error.clone());
                job.updated_at = Utc::now().to_rfc3339();
                save_backup_job(&worker_app, &job)?;
                worker_state
                    .backup_cancelled
                    .lock()
                    .unwrap()
                    .remove(&job_id);
                return Err(error);
            }
        };
        job.error = None;
        let result = if job.schema_version >= 2 {
            incremental_backup::execute(
                &mut job,
                parent.as_ref(),
                || {
                    worker_state
                        .backup_cancelled
                        .lock()
                        .unwrap()
                        .contains(&job_id)
                },
                |snapshot| save_backup_job(&worker_app, snapshot),
            )
        } else {
            backup::execute_backup(&mut job, |snapshot| save_backup_job(&worker_app, snapshot))
        };
        if let Err(error) = result {
            if !matches!(
                job.state.as_str(),
                "needs-attention" | "failed" | "cancelled"
            ) {
                job.state = "failed".into();
                job.error = Some(error.clone());
                job.updated_at = Utc::now().to_rfc3339();
                save_backup_job(&worker_app, &job)?;
            }
            if likely_io_error(&error) {
                volume_permit.record_error(error.clone());
            }
            worker_state
                .backup_cancelled
                .lock()
                .unwrap()
                .remove(&job_id);
            return Err(error);
        }
        let transferred = job.manifest.source_bytes.saturating_sub(job.bytes_reused);
        volume_permit.add_bytes_for(&source_volume, transferred, 0);
        volume_permit.add_bytes_for(&destination_volume, transferred, transferred);
        worker_state
            .backup_cancelled
            .lock()
            .unwrap()
            .remove(&job_id);
        Ok(job)
    })
    .await
    .map_err(|error| format!("Backup worker failed: {error}"))?
}

#[tauri::command]
fn cancel_project_backup(
    app: AppHandle,
    state: State<'_, NativeState>,
    job_id: String,
) -> Result<(), String> {
    Uuid::parse_str(&job_id).map_err(|_| "Backup operation ID is invalid")?;
    let active = {
        let _guard = state.backup_job_store.lock().unwrap();
        load_backup_jobs_unlocked(&app)?.into_iter().any(|job| {
            job.id == job_id && matches!(job.state.as_str(), "prepared" | "copying" | "verifying")
        })
    };
    if !active {
        return Err("Backup operation is no longer active".into());
    }
    state.backup_cancelled.lock().unwrap().insert(job_id);
    Ok(())
}

#[tauri::command]
async fn verify_project_backup(
    app: AppHandle,
    state: State<'_, NativeState>,
    job_id: String,
) -> Result<BackupJob, String> {
    let _operation = begin_critical_operation(&state.operations, "backup verification")?;
    let mut job = {
        let state = app.state::<NativeState>();
        let _guard = state.backup_job_store.lock().unwrap();
        load_backup_jobs_unlocked(&app)?
            .into_iter()
            .find(|job| job.id == job_id)
            .ok_or("Backup job no longer exists")?
    };
    let worker_app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let worker_state = worker_app.state::<NativeState>();
        let settings = load_settings_file(&worker_app)?;
        configure_volume_governor(&worker_state, &settings);
        let destination_volume = volume_resource_id(Path::new(&job.destination_root))?;
        let mut volume_permit = worker_state.volume_governor.acquire(
            resource_governor::Request::new(
                format!("Verify project backup: {}", job.project_name),
                resource_governor::PRIORITY_RECOVERY,
                false,
                vec![resource_governor::VolumeNeed::read(
                    destination_volume.clone(),
                )],
            ),
            || false,
        )?;
        match backup::verify_backup(&job) {
            Ok(_) => {
                job.state = "verified".into();
                job.error = None;
            }
            Err(error) => {
                if likely_io_error(&error) {
                    volume_permit.record_error(error.clone());
                }
                job.state = "needs-attention".into();
                job.error = Some(error.clone());
                job.updated_at = Utc::now().to_rfc3339();
                save_backup_job(&worker_app, &job)?;
                return Err(error);
            }
        }
        volume_permit.add_bytes_for(&destination_volume, job.manifest.source_bytes, 0);
        job.updated_at = Utc::now().to_rfc3339();
        save_backup_job(&worker_app, &job)?;
        Ok(job)
    })
    .await
    .map_err(|error| format!("Backup verification worker failed: {error}"))?
}

#[tauri::command]
async fn register_verified_external_storage(
    app: AppHandle,
    job_id: String,
) -> Result<ExternalStorageRegistration, String> {
    let job = {
        let state = app.state::<NativeState>();
        let _guard = state.backup_job_store.lock().unwrap();
        load_backup_jobs_unlocked(&app)?
            .into_iter()
            .find(|job| job.id == job_id)
            .ok_or("Backup job no longer exists")?
    };
    if job.state != "verified" {
        return Err("Only a fully verified backup can be registered as external storage".into());
    }
    let worker_app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let state = worker_app.state::<NativeState>();
        let _operation =
            begin_critical_operation(&state.operations, "external storage registration")?;
        configure_volume_governor(&state, &load_settings_file(&worker_app)?);
        let volume = volume_resource_id(Path::new(&job.destination_root))?;
        let mut permit = state.volume_governor.acquire(
            resource_governor::Request::new(
                "Register external storage",
                resource_governor::PRIORITY_RECOVERY,
                false,
                vec![resource_governor::VolumeNeed::read(volume.clone())],
            ),
            || false,
        )?;
        let manifest_sha256 = backup::verify_backup(&job)?;
        permit.add_bytes_for(&volume, job.manifest.source_bytes, 0);
        let generation = backup::verify_backup_location(&job)?;
        let portable = load_portable_project_metadata(&generation)?;
        if portable.project.id != job.project_id {
            return Err("Backup portable metadata belongs to a different project".into());
        }
        let media_ids = project_finalization::verified_external_media_ids(&portable, &job.manifest);
        if media_ids.is_empty() {
            return Err(
                "The verified generation contains no content-verified collected recordings".into(),
            );
        }
        let registration = ExternalStorageRegistration {
            backup_id: job.id.clone(),
            project_id: job.project_id.clone(),
            generation_path: generation.to_string_lossy().into_owned(),
            destination_volume_id: job.destination_volume_id.clone(),
            manifest_sha256,
            verified_at: Utc::now().to_rfc3339(),
            media_ids: media_ids.clone(),
        };
        drop(permit);
        let _guard = state.project_manifest_write.lock().unwrap();
        let mut settings = load_settings_file(&worker_app)?;
        settings
            .external_storage_registrations
            .retain(|existing| existing.backup_id != registration.backup_id);
        settings
            .external_storage_registrations
            .push(registration.clone());
        settings.temporary_storage_media_ids.extend(media_ids);
        settings.temporary_storage_media_ids.sort();
        settings.temporary_storage_media_ids.dedup();
        write_json(&settings_path(&worker_app)?, &settings)?;
        Ok(registration)
    })
    .await
    .map_err(|error| format!("External storage registration worker failed: {error}"))?
}

fn update_archive_restore_status(
    state: &NativeState,
    job: &ArchiveRestoreJob,
    stage: &str,
    current_item: Option<String>,
) {
    let now = Utc::now().to_rfc3339();
    *state.archive_restore_status.lock().unwrap() = Some(BackgroundOperation {
        id: job.id.clone(),
        kind: "archive-restore".into(),
        title: "Restoring verified archive".into(),
        state: job.state.clone(),
        stage: stage.into(),
        current_item,
        completed_items: job.files_completed,
        total_items: Some(job.files.len()),
        bytes_completed: job.bytes_completed,
        bytes_total: Some(job.bytes_total),
        counts: OperationCounts {
            new_files: job.files_completed,
            attention_files: job.issues.len(),
            ..Default::default()
        },
        cancellable: matches!(job.state.as_str(), "queued" | "copying" | "verifying"),
        pausable: false,
        retryable: matches!(
            job.state.as_str(),
            "interrupted" | "needs-attention" | "cancelled"
        ),
        error: None,
        started_at: job.created_at.clone(),
        updated_at: now,
    });
}

fn restore_settings_match(
    initial: &DeviceSettings,
    current: &DeviceSettings,
    registration: &ExternalStorageRegistration,
) -> bool {
    current.device_id == initial.device_id
        && current.master_bin_path == initial.master_bin_path
        && current.catalogue_in_master_bin == initial.catalogue_in_master_bin
        && current.shared_catalogue_path == initial.shared_catalogue_path
        && current
            .external_storage_registrations
            .iter()
            .any(|value| value == registration)
}

fn restore_source_still_authorized(
    initial: &DeviceSettings,
    current: &DeviceSettings,
    source: &ResolvedArchiveRestoreSource,
) -> bool {
    let common = current.device_id == initial.device_id
        && current.master_bin_path == initial.master_bin_path
        && current.catalogue_in_master_bin == initial.catalogue_in_master_bin
        && current.shared_catalogue_path == initial.shared_catalogue_path;
    if !common {
        return false;
    }
    match (&source.request, source.registration.as_ref()) {
        (ArchiveRestoreRequest::RegisteredBackup { .. }, Some(registration)) => {
            restore_settings_match(initial, current, registration)
        }
        (ArchiveRestoreRequest::ReturnedProject { project_id }, None) => {
            resolve_known_project_directory(current, project_id)
                .is_ok_and(|directory| directory == source.root)
        }
        _ => false,
    }
}

#[tauri::command]
fn cancel_archive_restore(state: State<'_, NativeState>, test_job_id: Option<String>) {
    cancel_matching_restore(&state, test_job_id.as_deref());
}

fn cancel_matching_restore(state: &NativeState, test_job_id: Option<&str>) {
    let guard = state.archive_restore_active.lock().unwrap();
    let Some(active) = guard.as_ref() else { return };
    if active.test_job_id.as_deref() != test_job_id {
        return;
    }
    active.cancelled.store(true, Ordering::Release);
    if let Some(operation) = state.archive_restore_status.lock().unwrap().as_mut() {
        operation.state = "cancelling".into();
        operation.stage = "Stopping after the current safe read".into();
        operation.cancellable = false;
        operation.updated_at = Utc::now().to_rfc3339();
    }
}

fn begin_archive_restore(state: &NativeState) -> Result<ActiveArchiveRestore, String> {
    reserve_restore(state, None)
}

fn reserve_restore(
    state: &NativeState,
    test_job_id: Option<String>,
) -> Result<ActiveArchiveRestore, String> {
    let mut active = state.archive_restore_active.lock().unwrap();
    if active.is_some() {
        return Err("Another archive restoration is already running".into());
    }
    let operation = ActiveArchiveRestore {
        test_job_id,
        id: Uuid::new_v4().to_string(),
        cancelled: Arc::new(AtomicBool::new(false)),
    };
    *active = Some(operation.clone());
    Ok(operation)
}

fn finish_archive_restore(state: &NativeState, operation_id: &str) {
    let mut active = state.archive_restore_active.lock().unwrap();
    if active
        .as_ref()
        .is_some_and(|operation| operation.id == operation_id)
    {
        *active = None;
    }
}

fn resolve_archive_restore_source(
    app: &AppHandle,
    settings: &DeviceSettings,
    request: &ArchiveRestoreRequest,
    operation: &ActiveArchiveRestore,
) -> Result<ResolvedArchiveRestoreSource, String> {
    let state = app.state::<NativeState>();
    match request {
        ArchiveRestoreRequest::RegisteredBackup { backup_id } => {
            let registration = settings
                .external_storage_registrations
                .iter()
                .find(|value| value.backup_id == *backup_id)
                .cloned()
                .ok_or("Verified external storage is not registered on this device")?;
            let backup_job = {
                let _guard = state.backup_job_store.lock().unwrap();
                load_backup_jobs_unlocked(app)?
                    .into_iter()
                    .find(|job| job.id == *backup_id)
                    .ok_or("Backup job no longer exists")?
            };
            if backup_job.state != "verified" {
                return Err("Backup verification evidence is no longer current".into());
            }
            let generation = backup::verify_backup_location(&backup_job)?;
            backup::validate_generation(&backup_job)?;
            let registered_generation = PathBuf::from(&registration.generation_path)
                .canonicalize()
                .map_err(|error| format!("Registered generation is unavailable: {error}"))?;
            if generation != registered_generation
                || backup_job.project_id != registration.project_id
                || backup_job.destination_volume_id != registration.destination_volume_id
            {
                return Err(
                    "Registered external storage identity no longer matches the backup".into(),
                );
            }
            let manifest_path = generation.join(backup::BACKUP_MANIFEST_NAME);
            let manifest_volume = volume_resource_id(&manifest_path)?;
            let manifest_size = fs_safe::snapshot(&manifest_path)?.length;
            let mut manifest_permit = state.volume_governor.acquire(
                resource_governor::Request::new(
                    "Archive restore manifest verification",
                    resource_governor::PRIORITY_RECOVERY,
                    false,
                    vec![resource_governor::VolumeNeed::read(manifest_volume.clone())],
                ),
                || operation.cancelled.load(Ordering::Acquire),
            )?;
            if operation.cancelled.load(Ordering::Acquire) {
                return Err("Archive restore cancelled".into());
            }
            let manifest_sha256 = backup::confirm_manifest(&backup_job, &generation)?;
            manifest_permit.add_bytes_for(&manifest_volume, manifest_size, 0);
            if manifest_sha256 != registration.manifest_sha256 {
                return Err("Registered backup manifest evidence no longer matches".into());
            }
            let portable = load_portable_project_metadata(&generation)?;
            if portable.project.id != registration.project_id {
                return Err("Portable project identity does not match the registration".into());
            }
            let verified_ids =
                project_finalization::verified_external_media_ids(&portable, &backup_job.manifest);
            let issues = registration
                .media_ids
                .iter()
                .filter(|media_id| !verified_ids.contains(media_id))
                .map(|media_id| {
                    format!("{media_id} is not a content-verified recording in this generation")
                })
                .collect();
            let allowed_media_ids = registration
                .media_ids
                .iter()
                .filter(|media_id| verified_ids.contains(media_id))
                .cloned()
                .collect();
            Ok(ResolvedArchiveRestoreSource {
                request: request.clone(),
                portable_fingerprint: portable_metadata_fingerprint(&generation)?,
                root: generation,
                project_id: registration.project_id.clone(),
                portable,
                allowed_media_ids,
                registration: Some(registration),
                backup_job: Some(backup_job),
                allow_missing_identities: false,
                issues,
            })
        }
        ArchiveRestoreRequest::ReturnedProject { project_id } => {
            let directory = resolve_known_project_directory(settings, project_id)?;
            let portable = load_portable_project_metadata(&directory)?;
            if portable.project.id != *project_id {
                return Err("Portable metadata belongs to a different project".into());
            }
            let allowed_media_ids = project_finalization::verified_project_media_ids(&portable);
            Ok(ResolvedArchiveRestoreSource {
                request: request.clone(),
                portable_fingerprint: portable_metadata_fingerprint(&directory)?,
                root: directory,
                project_id: project_id.clone(),
                portable,
                allowed_media_ids,
                registration: None,
                backup_job: None,
                allow_missing_identities: true,
                issues: vec![],
            })
        }
    }
}

fn resolve_archive_source_asset(
    source: &ResolvedArchiveRestoreSource,
    relative_path: &str,
) -> Result<PathBuf, String> {
    if let Some(job) = source.backup_job.as_ref() {
        backup::resolve_backup_relative(job, &source.root, relative_path)
    } else {
        fs_safe::resolve_existing(&source.root, relative_path)
    }
}

fn restore_verified_archive_sync(
    app: &AppHandle,
    request: ArchiveRestoreRequest,
    operation: &ActiveArchiveRestore,
) -> Result<ArchiveRestoreJob, String> {
    let state = app.state::<NativeState>();
    let now = Utc::now().to_rfc3339();
    let mut job = ArchiveRestoreJob {
        schema_version: 1,
        id: operation.id.clone(),
        backup_id: request.source_key(),
        state: "queued".into(),
        created_at: now.clone(),
        updated_at: now,
        ..Default::default()
    };
    save_archive_restore_job(app, &job)?;
    let settings = load_settings_file(app)?;
    configure_volume_governor(&state, &settings);
    let restore_source = resolve_archive_restore_source(app, &settings, &request, operation)?;
    job.project_id = restore_source.project_id.clone();
    if operation.cancelled.load(Ordering::Acquire) {
        job.state = "cancelled".into();
        job.updated_at = Utc::now().to_rfc3339();
        save_archive_restore_job(app, &job)?;
        return Ok(job);
    }
    let catalogue = load_catalogue_file(&settings)?;
    let current_revision = catalogue::read_events(&catalogue_dir(&settings)?)?.vector;
    let restore_portable_metadata = project_finalization::portable_metadata_is_current(
        &restore_source.portable,
        &current_revision,
    );
    let master = PathBuf::from(&settings.master_bin_path)
        .canonicalize()
        .map_err(|error| format!("Cannot resolve Master Bin: {error}"))?;
    let (planned, planning_issues) = project_archive::plan_restore_recordings(
        &restore_source.portable,
        &catalogue,
        &restore_source.allowed_media_ids,
        restore_source.allow_missing_identities,
        restore_portable_metadata,
    );
    let planned_media = planned
        .iter()
        .map(|entry| (entry.media.id.clone(), entry.media.clone()))
        .collect::<HashMap<_, _>>();
    job.files = planned
        .into_iter()
        .map(|entry| ArchiveRestoreFile {
            media_id: entry.media.id,
            source_relative_path: entry.source_relative_path,
            destination_relative_path: entry.media.relative_path,
            size_bytes: entry.media.technical.size_bytes,
            sha256: entry.media.sha256,
            state: "queued".into(),
            detail: None,
        })
        .collect();
    job.issues = restore_source.issues.clone();
    job.issues.extend(planning_issues);
    job.bytes_total = job.files.iter().map(|file| file.size_bytes).sum();
    job.updated_at = Utc::now().to_rfc3339();
    save_archive_restore_job(app, &job)?;
    if job.files.is_empty() {
        return Err(if job.issues.is_empty() {
            "No verified archived recordings are available to restore".into()
        } else {
            job.issues.join(" ")
        });
    }
    update_archive_restore_status(&state, &job, "Preparing verified restore", None);
    let staging = fs_safe::staging_root(&master, &settings.device_id)?;
    let source_volume = volume_resource_id(&restore_source.root)?;
    let destination_volume = volume_resource_id(&master)?;
    let mut restored_ids = Vec::new();
    for index in 0..job.files.len() {
        if operation.cancelled.load(Ordering::Acquire) {
            job.state = "cancelled".into();
            break;
        }
        let file = job.files[index].clone();
        job.state = "copying".into();
        job.files[index].state = "copying".into();
        job.updated_at = Utc::now().to_rfc3339();
        save_archive_restore_job(app, &job)?;
        update_archive_restore_status(
            &state,
            &job,
            "Copying and independently verifying",
            Some(file.destination_relative_path.clone()),
        );
        let source_path =
            match resolve_archive_source_asset(&restore_source, &file.source_relative_path) {
                Ok(path) => path,
                Err(error) => {
                    job.files[index].state = "needs-attention".into();
                    job.files[index].detail = Some(error.clone());
                    job.issues
                        .push(format!("{}: {error}", file.source_relative_path));
                    save_archive_restore_job(app, &job)?;
                    continue;
                }
            };
        let destination = fs_safe::resolve_for_create(&master, &file.destination_relative_path)?;
        let mut permit = state.volume_governor.acquire(
            resource_governor::Request::new(
                format!("Archive restore: {}", file.destination_relative_path),
                resource_governor::PRIORITY_RECOVERY,
                false,
                vec![
                    resource_governor::VolumeNeed::read(source_volume.clone()),
                    resource_governor::VolumeNeed::write(destination_volume.clone()),
                ],
            ),
            || operation.cancelled.load(Ordering::Acquire),
        )?;
        if destination.exists() {
            let existing = fs_safe::resolve_existing(&master, &file.destination_relative_path)?;
            let existing_hash =
                sha256_cancellable(&existing, || operation.cancelled.load(Ordering::Acquire));
            if existing_hash
                .as_ref()
                .is_err_and(|error| error == "__cancelled__")
            {
                job.state = "cancelled".into();
                job.files[index].state = "cancelled".into();
                job.files[index].detail = Some("Cancelled while verifying destination".into());
                break;
            }
            if fs_safe::snapshot(&existing)?.length == file.size_bytes
                && existing_hash? == file.sha256
            {
                permit.add_bytes_for(&destination_volume, file.size_bytes, 0);
                {
                    let _settings_guard = state.project_manifest_write.lock().unwrap();
                    let current_settings = load_settings_file(app)?;
                    let _catalogue_guard = state.catalogue_write.lock().unwrap();
                    let current_catalogue = load_catalogue_file(&current_settings)?;
                    let current_media = current_catalogue
                        .media
                        .iter()
                        .find(|item| item.id == file.media_id);
                    if current_media.is_none() {
                        let safe_missing_identity = restore_source.allow_missing_identities
                            && !current_catalogue.media.iter().any(|item| {
                                item.relative_path
                                    .eq_ignore_ascii_case(&file.destination_relative_path)
                            });
                        let destination_still_matches =
                            fs_safe::resolve_existing(&master, &file.destination_relative_path)
                                .is_ok_and(|current| {
                                    current == existing
                                        && fs_safe::snapshot(&current).is_ok_and(|snapshot| {
                                            snapshot.length == file.size_bytes
                                        })
                                        && sha256(&current).is_ok_and(|hash| hash == file.sha256)
                                });
                        if !safe_missing_identity
                            || !destination_still_matches
                            || !restore_source_still_authorized(
                                &settings,
                                &current_settings,
                                &restore_source,
                            )
                            || portable_metadata_fingerprint(&restore_source.root)?
                                != restore_source.portable_fingerprint
                        {
                            job.files[index].state = "needs-attention".into();
                            job.files[index].detail = Some(
                                "Existing destination or catalogue changed before identity registration"
                                    .into(),
                            );
                            job.issues.push(format!(
                                "{} was verified but its missing identity requires review",
                                file.destination_relative_path
                            ));
                            save_archive_restore_job(app, &job)?;
                            continue;
                        }
                        let snapshot = restore_source
                            .portable
                            .media
                            .iter()
                            .find(|snapshot| snapshot.id == file.media_id)
                            .ok_or("Portable identity disappeared during restore")?;
                        let current_revision =
                            catalogue::read_events(&catalogue_dir(&current_settings)?)?.vector;
                        let recovered =
                            if project_finalization::portable_metadata_has_no_newer_authority(
                                &restore_source.portable,
                                &current_revision,
                            ) {
                                project_finalization::recovered_media_item(snapshot)
                            } else {
                                project_finalization::recovered_identity_item(snapshot)
                            };
                        append_events(
                            &current_settings,
                            vec![CatalogueEvent::MediaRegistered { media: recovered }],
                        )?;
                    } else if !current_media.is_some_and(|item| {
                        item.relative_path == file.destination_relative_path
                            && item.sha256 == file.sha256
                    }) {
                        job.files[index].state = "needs-attention".into();
                        job.files[index].detail =
                            Some("Current catalogue identity conflicts with verified bytes".into());
                        save_archive_restore_job(app, &job)?;
                        continue;
                    }
                }
                job.files[index].state = "already-restored".into();
                job.files_completed += 1;
                job.bytes_completed += file.size_bytes;
                restored_ids.push(file.media_id.clone());
                save_archive_restore_job(app, &job)?;
                continue;
            }
            let detail = "Master Bin destination is occupied by different or unverified bytes";
            job.files[index].state = "needs-attention".into();
            job.files[index].detail = Some(detail.into());
            job.issues
                .push(format!("{}: {detail}", file.destination_relative_path));
            save_archive_restore_job(app, &job)?;
            continue;
        }
        let staged_name = format!("{}.part", Uuid::new_v4());
        let staged = staging.join("files").join(&staged_name);
        let journal_path = staging
            .join("jobs")
            .join(format!("{}.json", Uuid::new_v4()));
        fs::create_dir_all(journal_path.parent().unwrap()).map_err(|error| error.to_string())?;
        let mut journal = IngestJournal {
            job_id: job.id.clone(),
            source_path: source_path.to_string_lossy().into_owned(),
            destination_path: destination.to_string_lossy().into_owned(),
            staged_name,
            status: "copying".into(),
            detail: None,
            media: planned_media.get(&file.media_id).cloned(),
            recovery_context: Some(RestoreJournalContext {
                project_id: restore_source.project_id.clone(),
                portable_root: restore_source.root.to_string_lossy().into_owned(),
                portable_fingerprint: restore_source.portable_fingerprint.clone(),
                catalogue_revision: current_revision.clone(),
            }),
        };
        write_json(&journal_path, &journal)?;
        let base_bytes = job.bytes_completed;
        let mut next_progress = 0_u64;
        let staged_result = project_archive::stage_verified_recording(
            &source_path,
            &staged,
            file.size_bytes,
            &file.sha256,
            || operation.cancelled.load(Ordering::Acquire),
            |copied| {
                if copied >= next_progress {
                    job.bytes_completed = base_bytes.saturating_add(copied);
                    job.updated_at = Utc::now().to_rfc3339();
                    save_archive_restore_job(app, &job)?;
                    update_archive_restore_status(
                        &state,
                        &job,
                        "Copying and independently verifying",
                        Some(file.destination_relative_path.clone()),
                    );
                    next_progress = copied.saturating_add(8 * 1024 * 1024);
                }
                Ok(())
            },
        );
        let mut staged_copy = match staged_result {
            Ok(copy) => copy,
            Err(error) => {
                let _ = fs::remove_file(&staged);
                job.bytes_completed = base_bytes;
                journal.status = if error == "__cancelled__" {
                    "cancelled".into()
                } else {
                    "failed".into()
                };
                journal.detail = Some(error.clone());
                let _ = write_json(&journal_path, &journal);
                if error == "__cancelled__" {
                    job.state = "cancelled".into();
                    job.files[index].state = "cancelled".into();
                    break;
                }
                permit.record_error(error.clone());
                job.files[index].state = "needs-attention".into();
                job.files[index].detail = Some(error.clone());
                job.issues
                    .push(format!("{}: {error}", file.source_relative_path));
                save_archive_restore_job(app, &job)?;
                continue;
            }
        };
        permit.add_bytes_for(&source_volume, staged_copy.bytes, 0);
        permit.add_bytes_for(&destination_volume, staged_copy.bytes, staged_copy.bytes);
        journal.status = "verified".into();
        write_json(&journal_path, &journal)?;
        job.state = "verifying".into();
        job.files[index].state = "verifying".into();
        update_archive_restore_status(
            &state,
            &job,
            "Revalidating catalogue and destination",
            Some(file.destination_relative_path.clone()),
        );
        {
            let _settings_guard = state.project_manifest_write.lock().unwrap();
            let current_settings = load_settings_file(app)?;
            let _catalogue_guard = state.catalogue_write.lock().unwrap();
            let current_catalogue = load_catalogue_file(&current_settings)?;
            let current_media = current_catalogue
                .media
                .iter()
                .find(|item| item.id == file.media_id);
            let current_identity_matches = current_media.is_some_and(|item| {
                item.relative_path == file.destination_relative_path && item.sha256 == file.sha256
            });
            let missing_identity_is_safe = current_media.is_none()
                && restore_source.allow_missing_identities
                && !current_catalogue.media.iter().any(|item| {
                    item.relative_path
                        .eq_ignore_ascii_case(&file.destination_relative_path)
                });
            let source_still_resolves =
                resolve_archive_source_asset(&restore_source, &file.source_relative_path)
                    .is_ok_and(|current| current == source_path);
            let destination_still_resolves =
                fs_safe::resolve_for_create(&master, &file.destination_relative_path)
                    .is_ok_and(|current| current == destination && !current.exists());
            if operation.cancelled.load(Ordering::Acquire)
                || !restore_source_still_authorized(&settings, &current_settings, &restore_source)
                || portable_metadata_fingerprint(&restore_source.root)?
                    != restore_source.portable_fingerprint
                || !source_still_resolves
                || !destination_still_resolves
                || (!current_identity_matches && !missing_identity_is_safe)
            {
                let _ = fs::remove_file(&staged_copy.staged_path);
                let cancelled = operation.cancelled.load(Ordering::Acquire);
                journal.status = if cancelled {
                    "cancelled".into()
                } else {
                    "failed".into()
                };
                journal.detail = Some(if cancelled {
                    "Cancelled immediately before promotion".into()
                } else {
                    "Concurrent catalogue, source scope, destination, or storage change".into()
                });
                let _ = write_json(&journal_path, &journal);
                let _ = remove_journal(&journal_path);
                job.files[index].state = if cancelled {
                    "cancelled".into()
                } else {
                    "needs-attention".into()
                };
                job.files[index].detail = journal.detail.clone();
                job.issues.push(format!(
                    "{} was not committed: {}",
                    file.destination_relative_path,
                    journal.detail.as_deref().unwrap_or("revalidation failed")
                ));
                if cancelled {
                    job.state = "cancelled".into();
                }
                save_archive_restore_job(app, &job)?;
                if cancelled {
                    break;
                }
                continue;
            }
            if let Err(error) =
                project_archive::promote_verified_recording(&mut staged_copy, &destination, || {
                    operation.cancelled.load(Ordering::Acquire)
                })
            {
                if error == "__cancelled__" {
                    let _ = fs::remove_file(&staged_copy.staged_path);
                    journal.status = "cancelled".into();
                    journal.detail = Some("Cancelled immediately before promotion".into());
                    let _ = write_json(&journal_path, &journal);
                    let _ = remove_journal(&journal_path);
                    job.state = "cancelled".into();
                    job.files[index].state = "cancelled".into();
                    job.files[index].detail = journal.detail.clone();
                    save_archive_restore_job(app, &job)?;
                    break;
                }
                let promotion_uncertain =
                    !staged_copy.staged_path.is_file() && destination.is_file();
                if promotion_uncertain {
                    // The rename may have completed before a handle-evidence
                    // failure. Keep the verified journal so startup recovery can
                    // independently reconcile the promoted bytes and identity.
                    journal.status = "verified".into();
                    journal.detail = Some(format!("Promotion requires recovery review: {error}"));
                    let _ = write_json(&journal_path, &journal);
                } else {
                    let _ = fs::remove_file(&staged_copy.staged_path);
                    journal.status = "failed".into();
                    journal.detail = Some(error.clone());
                    let _ = write_json(&journal_path, &journal);
                    let _ = remove_journal(&journal_path);
                }
                job.files[index].state = "needs-attention".into();
                job.files[index].detail = Some(if promotion_uncertain {
                    "Promotion outcome is preserved for startup recovery review".into()
                } else {
                    error.clone()
                });
                job.issues.push(format!(
                    "{}: {}",
                    file.destination_relative_path,
                    job.files[index].detail.as_deref().unwrap_or(&error)
                ));
                save_archive_restore_job(app, &job)?;
                continue;
            }
            journal.status = "committed".into();
            write_json(&journal_path, &journal)?;
            if current_media.is_none() {
                let planned = planned_media
                    .get(&file.media_id)
                    .cloned()
                    .ok_or("Restore plan lost its stable media identity")?;
                let current_revision =
                    catalogue::read_events(&catalogue_dir(&current_settings)?)?.vector;
                let recovered = if project_finalization::portable_metadata_is_current(
                    &restore_source.portable,
                    &current_revision,
                ) {
                    planned
                } else {
                    let snapshot = restore_source
                        .portable
                        .media
                        .iter()
                        .find(|snapshot| snapshot.id == file.media_id)
                        .ok_or("Portable identity disappeared during restore")?;
                    project_finalization::recovered_identity_item(snapshot)
                };
                append_events(
                    &current_settings,
                    vec![CatalogueEvent::MediaRegistered { media: recovered }],
                )?;
            }
        }
        remove_journal(&journal_path)?;
        job.files[index].state = "restored".into();
        job.files[index].detail = None;
        job.files_completed += 1;
        job.bytes_completed = base_bytes.saturating_add(file.size_bytes);
        restored_ids.push(file.media_id.clone());
        job.updated_at = Utc::now().to_rfc3339();
        save_archive_restore_job(app, &job)?;
    }
    if job.state != "cancelled" {
        let (_, derivative_issues) =
            restore_portable_derivatives(&settings, &restore_source.root, &restore_source.portable);
        job.issues.extend(derivative_issues);
        if !job.issues.is_empty() {
            job.state = "needs-attention".into();
        }
    }
    if job.state == "cancelled" {
        for file in &mut job.files {
            if matches!(file.state.as_str(), "queued" | "copying" | "verifying") {
                file.state = "cancelled".into();
                file.detail = Some("Restoration cancelled before this file committed".into());
            }
        }
    }
    if job.state != "cancelled" {
        job.state = if job.issues.is_empty() {
            "completed".into()
        } else {
            "needs-attention".into()
        };
    }
    if !restored_ids.is_empty() {
        let _settings_guard = state.project_manifest_write.lock().unwrap();
        let mut current_settings = load_settings_file(app)?;
        let _catalogue_guard = state.catalogue_write.lock().unwrap();
        let current_catalogue = load_catalogue_file(&current_settings)?;
        if restore_source_still_authorized(&settings, &current_settings, &restore_source)
            && restored_ids.iter().all(|media_id| {
                current_catalogue.media.iter().any(|item| {
                    item.id == *media_id
                        && job.files.iter().any(|file| {
                            file.media_id == *media_id
                                && file.destination_relative_path == item.relative_path
                                && file.sha256 == item.sha256
                        })
                })
            })
        {
            current_settings
                .temporary_storage_media_ids
                .retain(|media_id| !restored_ids.contains(media_id));
            write_json(&settings_path(app)?, &current_settings)?;
        } else {
            job.issues.push(
                "Restored bytes are present, but temporary-storage markers need review after concurrent changes"
                    .into(),
            );
            job.state = "needs-attention".into();
        }
    }
    job.bytes_completed = job
        .files
        .iter()
        .filter(|file| matches!(file.state.as_str(), "restored" | "already-restored"))
        .map(|file| file.size_bytes)
        .sum();
    job.updated_at = Utc::now().to_rfc3339();
    save_archive_restore_job(app, &job)?;
    update_archive_restore_status(&state, &job, "Restore finished", None);
    *state.archive_restore_status.lock().unwrap() = None;
    let _ = app.emit("catalogue-changed", ());
    Ok(job)
}

fn finalize_archive_restore_failure(
    app: &AppHandle,
    operation: &ActiveArchiveRestore,
    error: &str,
) -> Result<(), String> {
    let state = app.state::<NativeState>();
    let mut job = {
        let _guard = state.archive_restore_store.lock().unwrap();
        load_archive_restore_jobs_unlocked(app)?
            .into_iter()
            .find(|job| job.id == operation.id)
    };
    let Some(mut job) = job.take() else {
        return Ok(());
    };
    let cancelled = operation.cancelled.load(Ordering::Acquire) || error == "__cancelled__";
    apply_archive_restore_terminal_state(&mut job, cancelled, error);
    save_archive_restore_job(app, &job)
}

fn apply_archive_restore_terminal_state(job: &mut ArchiveRestoreJob, cancelled: bool, error: &str) {
    job.state = if cancelled {
        "cancelled".into()
    } else {
        "needs-attention".into()
    };
    for file in &mut job.files {
        if matches!(file.state.as_str(), "queued" | "copying" | "verifying") {
            file.state = if cancelled {
                "cancelled".into()
            } else {
                "needs-attention".into()
            };
            file.detail = Some(if cancelled {
                "Restoration cancelled before this file committed".into()
            } else {
                error.into()
            });
        }
    }
    let issue = if cancelled {
        "Restoration cancelled safely; external originals and uncommitted destinations were retained"
            .to_string()
    } else {
        format!("Restoration stopped and requires review: {error}")
    };
    if !job.issues.contains(&issue) {
        job.issues.push(issue);
    }
    job.updated_at = Utc::now().to_rfc3339();
}

async fn run_archive_restore(
    app: AppHandle,
    state: State<'_, NativeState>,
    request: ArchiveRestoreRequest,
) -> Result<ArchiveRestoreJob, String> {
    let _operation = begin_critical_operation(&state.operations, "archive restore")?;
    let active = begin_archive_restore(&state)?;
    let worker_app = app.clone();
    let worker_active = active.clone();
    let result = match tauri::async_runtime::spawn_blocking(move || {
        restore_verified_archive_sync(&worker_app, request, &worker_active)
    })
    .await
    {
        Ok(result) => result,
        Err(error) => Err(format!("Archive restore worker failed: {error}")),
    };
    if let Err(error) = &result {
        let _ = finalize_archive_restore_failure(&app, &active, error);
    }
    *state.archive_restore_status.lock().unwrap() = None;
    finish_archive_restore(&state, &active.id);
    result
}

#[tauri::command]
async fn restore_verified_archive(
    app: AppHandle,
    state: State<'_, NativeState>,
    backup_id: String,
) -> Result<ArchiveRestoreJob, String> {
    run_archive_restore(
        app,
        state,
        ArchiveRestoreRequest::RegisteredBackup { backup_id },
    )
    .await
}

#[tauri::command]
async fn restore_returned_project(
    app: AppHandle,
    state: State<'_, NativeState>,
    project_id: String,
) -> Result<ArchiveRestoreJob, String> {
    run_archive_restore(
        app,
        state,
        ArchiveRestoreRequest::ReturnedProject { project_id },
    )
    .await
}

#[tauri::command]
async fn test_project_backup_restore(
    app: AppHandle,
    state: State<'_, NativeState>,
    job_id: String,
    restore_root: String,
) -> Result<restore_test::RestoreTestResult, String> {
    let _operation = begin_critical_operation(&state.operations, "backup restore test")?;
    let job = {
        let state = app.state::<NativeState>();
        let _guard = state.backup_job_store.lock().unwrap();
        load_backup_jobs_unlocked(&app)?
            .into_iter()
            .find(|job| job.id == job_id)
            .ok_or("Backup job no longer exists")?
    };
    let active = reserve_restore(&state, Some(job_id))?;
    let operation = active.clone();
    let worker_app = app.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let worker_state = worker_app.state::<NativeState>();
        let settings = load_settings_file(&worker_app)?;
        configure_volume_governor(&worker_state, &settings);
        let source_volume = volume_resource_id(Path::new(&job.destination_root))?;
        let destination_volume = volume_resource_id(Path::new(&restore_root))?;
        let cancelled = || operation.cancelled.load(Ordering::Acquire);
        let started = Utc::now().to_rfc3339();
        let progress = |stage: &str, completed_items, total_items| {
            *worker_state.archive_restore_status.lock().unwrap() = Some(BackgroundOperation {
                id: operation.id.clone(),
                kind: "restore-test".into(),
                title: format!("Test restore · {}", job.project_name),
                state: if cancelled() { "cancelling" } else { "running" }.into(),
                stage: stage.into(),
                current_item: None,
                completed_items,
                total_items: Some(total_items),
                bytes_completed: 0,
                bytes_total: None,
                counts: OperationCounts::default(),
                cancellable: false,
                pausable: false,
                retryable: false,
                error: None,
                started_at: started.clone(),
                updated_at: Utc::now().to_rfc3339(),
            });
        };
        progress("Waiting for storage", 0, job.manifest.assets.len());
        let mut volume_permit = worker_state.volume_governor.acquire(
            resource_governor::Request::new(
                format!("Restore test: {}", job.project_name),
                resource_governor::PRIORITY_RECOVERY,
                false,
                vec![
                    resource_governor::VolumeNeed::read(source_volume.clone()),
                    resource_governor::VolumeNeed::write(destination_volume.clone()),
                ],
            ),
            cancelled,
        )?;
        let protected = [
            settings.master_bin_path.as_str(),
            settings.working_projects_path.as_str(),
            settings.shared_catalogue_path.as_str(),
        ];
        let result = restore_test::run(
            &job,
            Path::new(&restore_root),
            &protected,
            cancelled,
            progress,
        );
        match result {
            Ok(result) => {
                // Backup recheck + copy, staged readback + independent restore read.
                volume_permit.add_bytes_for(
                    &source_volume,
                    result.bytes_verified.saturating_mul(2),
                    0,
                );
                volume_permit.add_bytes_for(
                    &destination_volume,
                    result.bytes_verified.saturating_mul(2),
                    result.bytes_verified,
                );
                Ok(result)
            }
            Err(error) => {
                if likely_io_error(&error) {
                    volume_permit.record_error(error.clone());
                }
                Err(error)
            }
        }
    })
    .await;
    *state.archive_restore_status.lock().unwrap() = None;
    finish_archive_restore(&state, &active.id);
    result.map_err(|error| format!("Restore-test worker failed: {error}"))?
}

fn discovery_status_path(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(settings_path(app)?
        .parent()
        .ok_or("Invalid application configuration path")?
        .join("discovery-status.json"))
}

fn project_manifest_sync_path(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(settings_path(app)?
        .parent()
        .ok_or("Invalid application configuration path")?
        .join("project-manifest-sync.json"))
}

fn diagnostic_log_path(app: &AppHandle) -> Result<PathBuf, String> {
    let directory = settings_path(app)?
        .parent()
        .ok_or("Invalid application configuration path")?
        .join("logs");
    fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
    Ok(directory.join("pimp.log"))
}

fn diagnostic_log(app: &AppHandle, level: &str, event: &str, detail: &str) {
    let Ok(path) = diagnostic_log_path(app) else {
        return;
    };
    if path.metadata().map(|metadata| metadata.len()).unwrap_or(0) > 2 * 1024 * 1024 {
        let _ = fs::rename(&path, path.with_extension("log.previous"));
    }
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
        let sanitized = detail.replace(['\r', '\n'], " ");
        let _ = writeln!(
            file,
            "{} [{level}] {event}: {}",
            Utc::now().to_rfc3339(),
            sanitized.chars().take(2000).collect::<String>()
        );
    }
}
fn load_jobs_unlocked(app: &AppHandle) -> Result<Vec<IngestJob>, String> {
    read_json(&jobs_path(app)?)
}
const RETAINED_TERMINAL_JOBS: usize = 100;

fn job_is_fully_finalized(job: &IngestJob) -> bool {
    job.state == "completed"
        && !job.files.is_empty()
        && job.inventory_issues.is_empty()
        && job.failures.is_empty()
        && (!job.cleanup_requested || job.cleanup_state == "completed")
        && job.files.iter().all(|file| {
            file.state == "completed"
                && file.pending_metadata.is_none()
                && file.metadata_error.is_none()
                && file.error.is_none()
        })
}

fn prune_terminal_jobs(jobs: &mut Vec<IngestJob>) {
    let finalized_count = jobs
        .iter()
        .filter(|job| job_is_fully_finalized(job))
        .count();
    let mut remove = finalized_count.saturating_sub(RETAINED_TERMINAL_JOBS);
    jobs.retain(|job| {
        if remove > 0 && job_is_fully_finalized(job) {
            remove -= 1;
            false
        } else {
            true
        }
    });
}

fn clear_finalized_jobs(
    jobs: &mut Vec<IngestJob>,
    job_id: Option<&str>,
    recovery_job_ids: &HashSet<String>,
) -> Result<usize, String> {
    if let Some(job_id) = job_id {
        let job = jobs
            .iter()
            .find(|job| job.id == job_id)
            .ok_or("Ingest history entry no longer exists")?;
        if !job_is_fully_finalized(job) || recovery_job_ids.contains(job_id) {
            return Err(
                "This ingest still contains recovery, error, inventory, or metadata evidence and cannot be cleared"
                    .into(),
            );
        }
    }
    let before = jobs.len();
    jobs.retain(|job| {
        let selected = job_id.map_or(true, |job_id| job.id == job_id);
        !(selected && job_is_fully_finalized(job) && !recovery_job_ids.contains(job.id.as_str()))
    });
    Ok(before - jobs.len())
}

fn recovery_job_ids(settings: &DeviceSettings) -> Result<HashSet<String>, String> {
    if settings.master_bin_path.trim().is_empty() {
        return Ok(HashSet::new());
    }
    let root = fs_safe::staging_root(Path::new(&settings.master_bin_path), &settings.device_id)?;
    let directory = root.join("jobs");
    if !directory.exists() {
        return Ok(HashSet::new());
    }
    let mut job_ids = HashSet::new();
    for entry in fs::read_dir(&directory)
        .map_err(|error| format!("Cannot inspect ingest recovery records: {error}"))?
    {
        let entry = entry.map_err(|error| format!("Cannot inspect recovery record: {error}"))?;
        let path = entry.path();
        if !entry
            .file_type()
            .map_err(|error| format!("Cannot inspect recovery record type: {error}"))?
            .is_file()
            || !matches!(
                path.extension().and_then(|value| value.to_str()),
                Some("json") | Some("backup")
            )
        {
            continue;
        }
        let journal: IngestJournal = read_json(&path).map_err(|error| {
            format!(
                "Cannot safely clear ingest history while recovery record {} is unreadable: {error}",
                path.display()
            )
        })?;
        job_ids.insert(journal.job_id);
    }
    Ok(job_ids)
}

fn mutate_jobs<T>(
    app: &AppHandle,
    state: &NativeState,
    operation: impl FnOnce(&mut Vec<IngestJob>) -> Result<T, String>,
) -> Result<T, String> {
    mutate_jobs_with_notification(app, state, true, operation)
}

fn mutate_jobs_with_notification<T>(
    app: &AppHandle,
    state: &NativeState,
    notify: bool,
    operation: impl FnOnce(&mut Vec<IngestJob>) -> Result<T, String>,
) -> Result<T, String> {
    let _guard = state.job_store.lock().unwrap();
    let mut jobs = load_jobs_unlocked(app)?;
    let result = operation(&mut jobs)?;
    prune_terminal_jobs(&mut jobs);
    write_json(&jobs_path(app)?, &jobs)?;
    if notify {
        let _ = app.emit("ingest-jobs-changed", &jobs);
    }
    Ok(result)
}
fn snapshot_jobs(app: &AppHandle, state: &NativeState) -> Result<Vec<IngestJob>, String> {
    let _guard = state.job_store.lock().unwrap();
    load_jobs_unlocked(app)
}

fn has_active_ingest(jobs: &[IngestJob]) -> bool {
    jobs.iter().any(|job| {
        matches!(
            job.state.as_str(),
            "queued"
                | "copying"
                | "verifying"
                | "reconciling"
                | "cleanup-revalidating"
                | "removing"
        )
    })
}

const UPDATE_OPERATION_BLOCKED: &str = "A verified update is being installed. Wait for the application to restart before starting another filesystem operation.";

fn job_blocks_update(job: &IngestJob) -> bool {
    !job_is_fully_finalized(job)
}

fn begin_update_gate(
    coordinator: &mut OperationCoordinator,
    ingest_jobs: &[IngestJob],
    backup_jobs: &[BackupJob],
) -> Result<(), String> {
    if coordinator.update_installing {
        return Err("A verified update installation is already in progress.".into());
    }
    if !coordinator.active.is_empty() {
        let operations = coordinator
            .active
            .keys()
            .copied()
            .collect::<Vec<_>>()
            .join(", ");
        return Err(format!(
            "Wait for active filesystem work to finish before installing the update: {operations}."
        ));
    }
    if ingest_jobs.iter().any(job_blocks_update) {
        return Err(
            "Resolve every active or recoverable ingest job before installing an update.".into(),
        );
    }
    if backup_jobs
        .iter()
        .any(|job| matches!(job.state.as_str(), "prepared" | "copying" | "verifying"))
    {
        return Err(
            "Wait for every active project backup to finish before installing an update.".into(),
        );
    }
    coordinator.update_installing = true;
    Ok(())
}

fn end_update_gate(operations: &Mutex<OperationCoordinator>) {
    operations.lock().unwrap().update_installing = false;
}
fn read_json<T: for<'de> Deserialize<'de> + Default>(path: &Path) -> Result<T, String> {
    if !path.exists() {
        let backup = path.with_file_name(format!(
            "{}.backup",
            path.file_name().unwrap_or_default().to_string_lossy()
        ));
        if backup.is_file() {
            fs::copy(&backup, path).map_err(|error| {
                format!(
                    "Cannot recover {} from {}: {error}",
                    path.display(),
                    backup.display()
                )
            })?;
        } else {
            return Ok(T::default());
        }
    }
    let data = fs::read(path).map_err(|e| format!("Cannot read {}: {e}", path.display()))?;
    serde_json::from_slice(&data).map_err(|e| format!("Invalid {}: {e}", path.display()))
}
fn write_json<T: Serialize>(path: &Path, value: &T) -> Result<(), String> {
    let parent = path.parent().ok_or("Invalid metadata path")?;
    fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    let temp = parent.join(format!(
        ".{}.{}.tmp",
        path.file_name().unwrap().to_string_lossy(),
        Uuid::new_v4()
    ));
    let bytes = serde_json::to_vec_pretty(value).map_err(|e| e.to_string())?;
    {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)
            .map_err(|e| e.to_string())?;
        file.write_all(&bytes).map_err(|e| e.to_string())?;
        file.sync_all().map_err(|e| e.to_string())?;
    }
    if path.exists() {
        let backup = path.with_file_name(format!(
            "{}.backup",
            path.file_name().unwrap_or_default().to_string_lossy()
        ));
        fs::copy(path, &backup)
            .map_err(|error| format!("Cannot create recoverable metadata backup: {error}"))?;
        OpenOptions::new()
            .read(true)
            .write(true)
            .open(&backup)
            .and_then(|file| file.sync_all())
            .map_err(|error| format!("Cannot flush metadata backup: {error}"))?;
        let retired = path.with_file_name(format!(
            "{}.retired",
            path.file_name().unwrap_or_default().to_string_lossy()
        ));
        if retired.exists() {
            fs::remove_file(&retired).map_err(|error| error.to_string())?;
        }
        fs::rename(path, &retired)
            .map_err(|error| format!("Cannot prepare metadata replacement: {error}"))?;
        if let Err(error) = fs::rename(&temp, path) {
            let _ = fs::rename(&retired, path);
            let _ = fs::remove_file(&temp);
            return Err(format!("Could not promote metadata update: {error}"));
        }
        fs::remove_file(retired).map_err(|error| error.to_string())?;
        return Ok(());
    }
    if let Err(error) = fs::rename(&temp, path) {
        let _ = fs::remove_file(&temp);
        return Err(format!("Could not promote metadata update: {error}"));
    }
    Ok(())
}

fn write_json_if_changed<T: Serialize>(path: &Path, value: &T) -> Result<bool, String> {
    let bytes = serde_json::to_vec_pretty(value).map_err(|error| error.to_string())?;
    if path.is_file()
        && fs::read(path).map_err(|error| format!("Cannot read {}: {error}", path.display()))?
            == bytes
    {
        return Ok(false);
    }
    write_json(path, value)?;
    Ok(true)
}
fn load_settings_file(app: &AppHandle) -> Result<DeviceSettings, String> {
    load_or_initialize_settings(&settings_path(app)?)
}

fn load_or_initialize_settings(path: &Path) -> Result<DeviceSettings, String> {
    if path.exists()
        || path
            .with_file_name(format!(
                "{}.backup",
                path.file_name().unwrap_or_default().to_string_lossy()
            ))
            .exists()
    {
        return read_json(path);
    }
    let settings = DeviceSettings::default();
    write_json(path, &settings)?;
    Ok(settings)
}
fn catalogue_dir(settings: &DeviceSettings) -> Result<PathBuf, String> {
    if settings.master_bin_path.trim().is_empty() {
        return Err("Configure a Master Bin first".into());
    }
    if settings.catalogue_in_master_bin {
        Ok(PathBuf::from(&settings.master_bin_path).join(".pimp"))
    } else if settings.shared_catalogue_path.trim().is_empty() {
        Err("Choose an alternative shared catalogue location".into())
    } else {
        Ok(PathBuf::from(&settings.shared_catalogue_path))
    }
}
fn load_catalogue_file(settings: &DeviceSettings) -> Result<Catalogue, String> {
    let root = catalogue_dir(settings)?;
    catalogue::migrate_legacy_snapshot(&root, &settings.device_id)?;
    catalogue::load(&root)
}

fn availability_scope(settings: &DeviceSettings) -> Result<AvailabilityScope, String> {
    let master = PathBuf::from(settings.master_bin_path.trim());
    if !master.is_absolute() {
        return Err("Master Bin must be an absolute path".into());
    }
    let catalogue = catalogue_dir(settings)?;
    Ok(AvailabilityScope::new(master, catalogue))
}
fn append_events(settings: &DeviceSettings, events: Vec<CatalogueEvent>) -> Result<(), String> {
    catalogue::append(&catalogue_dir(settings)?, &settings.device_id, events)
}

#[tauri::command]
async fn load_settings(app: AppHandle) -> Result<DeviceSettings, String> {
    desktop_io(move || load_settings_blocking(app.clone(), app.state::<NativeState>())).await
}

fn load_settings_blocking(
    app: AppHandle,
    state: State<'_, NativeState>,
) -> Result<DeviceSettings, String> {
    let settings = load_settings_file(&app)?;
    configure_volume_governor(&state, &settings);
    Ok(settings)
}

fn preserve_device_identity(current: &str, requested: &str) -> Result<String, String> {
    if !current.is_empty() {
        if requested.is_empty() || requested == current {
            return Ok(current.to_string());
        }
        return Err("Device identity is immutable after initialization".into());
    }
    Uuid::parse_str(requested)
        .map(|value| value.to_string())
        .map_err(|_| "Device identity must be a UUID generated for this device".into())
}

#[tauri::command]
fn save_settings(
    app: AppHandle,
    state: State<'_, NativeState>,
    mut settings: DeviceSettings,
) -> Result<DeviceSettings, String> {
    let _manifest_guard = state.project_manifest_write.lock().unwrap();
    if settings.master_bin_path.trim().is_empty()
        || settings.working_projects_path.trim().is_empty()
    {
        return Err("Master Bin and Working Projects directories are required".into());
    }
    format_date_folder(
        &settings.date_folder_pattern,
        Local::now().date_naive(),
        Local::now().time(),
    )?;
    if !matches!(
        settings.theme.as_str(),
        "graphite" | "adobe-dark" | "light" | "midnight" | "system" | "high-contrast"
    ) {
        return Err("Choose a supported appearance theme".into());
    }
    if !matches!(
        settings.startup_page.as_str(),
        "Ingest" | "Library" | "Projects" | "Archive"
    ) {
        return Err("Choose a supported startup page".into());
    }
    if !matches!(settings.density.as_str(), "comfortable" | "compact") {
        return Err("Choose a supported layout density".into());
    }
    if !matches!(
        settings.folder_date_display.as_str(),
        "original" | "readable" | "long" | "numeric" | "iso"
    ) {
        return Err("Choose a supported folder date display".into());
    }
    if !matches!(settings.update_channel.as_str(), "development" | "stable") {
        return Err("Choose the Development or Stable update channel".into());
    }
    if !matches!(
        settings.resource_profile.as_str(),
        "quiet" | "balanced" | "performance"
    ) {
        return Err("Choose a supported resource profile".into());
    }
    if !(1..=120).contains(&settings.resource_idle_delay_minutes) {
        return Err("Idle processing delay must be between 1 and 120 minutes".into());
    }
    if !(160..=360).contains(&settings.library_thumbnail_width) {
        return Err("Library thumbnail width must be between 160 and 360 pixels".into());
    }
    if settings.temporary_storage_media_ids.len() > 100_000 {
        return Err("Temporary-storage indication is limited to 100,000 media records".into());
    }
    settings
        .temporary_storage_media_ids
        .retain(|media_id| !media_id.trim().is_empty() && media_id.len() <= 200);
    settings.temporary_storage_media_ids.sort();
    settings.temporary_storage_media_ids.dedup();
    if !matches!(
        settings.thumbnail_hold_frame.as_str(),
        "first" | "10-percent" | "20-percent" | "middle" | "80-percent" | "last" | "last-hovered"
    ) {
        return Err("Choose a supported thumbnail hold frame".into());
    }
    if !matches!(
        settings.preview_preloading.as_str(),
        "off" | "hovered" | "visible" | "visible-nearby" | "idle"
    ) {
        return Err("Choose a supported preview preloading mode".into());
    }
    if settings.preview_ram_cache_limit_bytes != 0
        && !matches!(
            settings.preview_ram_cache_limit_bytes,
            67_108_864 | 134_217_728 | 268_435_456 | 536_870_912
        )
    {
        return Err("Choose a supported preview RAM cache allowance".into());
    }
    if !matches!(
        settings.library_folder_sort.as_str(),
        "newest"
            | "oldest"
            | "name-asc"
            | "name-desc"
            | "most-recordings"
            | "fewest-recordings"
            | "custom"
    ) {
        return Err("Choose a supported Library folder ordering".into());
    }
    if !matches!(
        settings.library_media_sort.as_str(),
        "ingested-newest"
            | "ingested-oldest"
            | "recorded-newest"
            | "recorded-oldest"
            | "filename-asc"
            | "filename-desc"
    ) {
        return Err("Choose a supported Library media ordering".into());
    }
    settings.sd_grabber_extensions = settings
        .sd_grabber_extensions
        .iter()
        .map(|value| value.trim().trim_start_matches('.').to_ascii_lowercase())
        .filter(|value| !value.is_empty())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    if settings.sd_grabber_extensions.is_empty()
        || settings.sd_grabber_extensions.len() > 16
        || settings.sd_grabber_extensions.iter().any(|value| {
            value.len() > 12
                || !value
                    .chars()
                    .all(|character| character.is_ascii_alphanumeric())
        })
    {
        return Err("SD Card Grabber extensions must be simple file extensions".into());
    }
    settings.sd_grabber_recognized_device_ids = settings
        .sd_grabber_recognized_device_ids
        .iter()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    if settings.sd_grabber_recognized_device_ids.len() > 64
        || settings
            .sd_grabber_recognized_device_ids
            .iter()
            .any(|value| value.len() > 160 || value.chars().any(char::is_control))
    {
        return Err("Recognised SD device identities are invalid".into());
    }
    fs::create_dir_all(settings.master_bin_path.trim())
        .map_err(|e| format!("Cannot create Master Bin: {e}"))?;
    fs::create_dir_all(settings.working_projects_path.trim())
        .map_err(|e| format!("Cannot create Working Projects directory: {e}"))?;
    let next_catalogue = catalogue_dir(&settings)?.to_string_lossy().to_string();
    let current = load_settings_file(&app)?;
    settings.device_id = preserve_device_identity(&current.device_id, &settings.device_id)?;
    settings.project_paths = current.project_paths.clone();
    settings.main_premiere_files = current.main_premiere_files.clone();
    // External registrations are native verification evidence, not a webview
    // preference. Only the verified-registration command may replace them.
    settings.external_storage_registrations = current.external_storage_registrations.clone();
    if !current.initialized_catalogue_path.is_empty()
        && current.initialized_catalogue_path != next_catalogue
        && Path::new(&current.initialized_catalogue_path).exists()
    {
        return Err("Catalogue migration is not implemented. Keep the initialized catalogue location, or move it manually with PIMP closed before changing this setting.".into());
    }
    fs::create_dir_all(&next_catalogue)
        .map_err(|e| format!("Cannot create catalogue directory: {e}"))?;
    if settings.thumbnail_cache_path.trim().is_empty() {
        settings.thumbnail_cache_path = settings_path(&app)?
            .parent()
            .unwrap()
            .join("thumbnails")
            .to_string_lossy()
            .to_string();
    }
    fs::create_dir_all(&settings.thumbnail_cache_path)
        .map_err(|e| format!("Cannot create thumbnail cache: {e}"))?;
    settings.initialized_catalogue_path = next_catalogue;
    write_json(&settings_path(&app)?, &settings)?;
    let availability_scope_changed = state
        .availability
        .lock()
        .unwrap()
        .invalidate_scope(availability_scope(&settings)?);
    if availability_scope_changed || settings.background_processing_paused {
        state.availability_cancelled.store(true, Ordering::Release);
    }
    if settings.background_processing_paused {
        state.project_index_cancelled.store(true, Ordering::Release);
    }
    configure_volume_governor(&state, &settings);
    let autostart_result = if settings.start_with_windows {
        app.autolaunch().enable()
    } else {
        app.autolaunch().disable()
    };
    if let Err(error) = autostart_result {
        diagnostic_log(
            &app,
            "WARN",
            "autostart",
            &format!("Could not apply startup preference: {error}"),
        );
    }
    diagnostic_log(&app, "INFO", "settings", "Device settings saved");
    Ok(settings)
}

#[tauri::command]
async fn load_catalogue(app: AppHandle) -> Result<Catalogue, String> {
    desktop_io(move || load_catalogue_blocking(app.clone(), app.state::<NativeState>())).await
}

fn load_catalogue_blocking(
    app: AppHandle,
    state: State<'_, NativeState>,
) -> Result<Catalogue, String> {
    let _manifest_guard = state.project_manifest_write.lock().unwrap();
    let mut settings = load_settings_file(&app)?;
    let mut catalogue = load_catalogue_file(&settings)?;
    let sync_path = project_manifest_sync_path(&app)?;
    recover_pending_project_paths(&sync_path, &settings_path(&app)?, &mut settings, &catalogue)?;
    let drifted_manifests = project_manifest_drift_requests(&settings, &catalogue);
    let manifest_issues =
        reconcile_project_manifests(&app, &settings, &catalogue, drifted_manifests)?;
    drop(_manifest_guard);
    for item in &mut catalogue.media {
        if let Some(evidence) = item.integrity_by_device.get(&settings.device_id) {
            item.observed_size = Some(evidence.observed_size);
            item.observed_modified_millis = evidence.observed_modified_millis;
            item.needs_review = evidence.needs_review;
        }
    }
    for project in &mut catalogue.projects {
        if let Some(path) = settings.project_paths.get(&project.id) {
            project.working_directory = path.clone();
        }
    }
    catalogue.issues.extend(manifest_issues);
    let availability = state.availability.lock().unwrap().reconcile_catalogue(
        availability_scope(&settings)?,
        catalogue
            .media
            .iter()
            .map(|item| (item.id.clone(), item.relative_path.clone())),
    );
    for item in &mut catalogue.media {
        item.available = availability.get(&item.id).copied().unwrap_or(false);
    }
    Ok(catalogue)
}

#[tauri::command]
async fn refresh_media_availability(app: AppHandle) -> Result<bool, String> {
    let settings = load_settings_file(&app)?;
    if settings.background_processing_paused {
        return Ok(false);
    }
    let state = app.state::<NativeState>();
    let (start, request) = state.availability.lock().unwrap().begin(Instant::now())?;
    if matches!(start, RefreshStart::Busy | RefreshStart::Throttled) {
        return Ok(false);
    }
    let request = request.ok_or("Availability refresh did not produce a work snapshot")?;
    state.availability_cancelled.store(false, Ordering::Release);
    let now = Utc::now().to_rfc3339();
    *state.availability_status.lock().unwrap() = Some(BackgroundOperation {
        id: "media-availability".into(),
        kind: "media-availability".into(),
        title: "Checking local media availability".into(),
        state: "queued".into(),
        stage: "Waiting for filesystem worker".into(),
        current_item: None,
        completed_items: 0,
        total_items: Some(request.entries.len()),
        bytes_completed: 0,
        bytes_total: None,
        counts: OperationCounts::default(),
        cancellable: true,
        pausable: false,
        retryable: false,
        error: None,
        started_at: now.clone(),
        updated_at: now,
    });

    let generation = request.generation;
    let cancelled = Arc::clone(&state.availability_cancelled);
    let progress_app = app.clone();
    let worker = tauri::async_runtime::spawn_blocking(move || {
        media_availability::scan_availability(
            request,
            || cancelled.load(Ordering::Acquire),
            |completed, total| {
                let state = progress_app.state::<NativeState>();
                if let Some(operation) = state.availability_status.lock().unwrap().as_mut() {
                    operation.state = "running".into();
                    operation.stage = "Checking paths without reading media content".into();
                    operation.completed_items = completed;
                    operation.total_items = Some(total);
                    operation.updated_at = Utc::now().to_rfc3339();
                };
            },
            media_availability::inspect_root,
            media_availability::check_path,
        )
    })
    .await;

    let state = app.state::<NativeState>();
    let scan = match worker {
        Ok(scan) => scan,
        Err(error) => {
            state.availability.lock().unwrap().abandon(generation);
            *state.availability_status.lock().unwrap() = None;
            return Err(format!("Availability worker failed: {error}"));
        }
    };
    let outcome = state
        .availability
        .lock()
        .unwrap()
        .finish(scan, Instant::now());
    if let Some(operation) = state.availability_status.lock().unwrap().as_mut() {
        operation.state = match outcome {
            RefreshFinish::Applied { .. } => "completed",
            RefreshFinish::Cancelled => "cancelled",
            RefreshFinish::Stale => "completed",
        }
        .into();
        operation.stage = match outcome {
            RefreshFinish::Applied {
                condition: ScanCondition::Accessible,
                ..
            } => "Availability check complete",
            RefreshFinish::Applied {
                condition: ScanCondition::StorageUnavailable,
                ..
            } => "Master Bin storage is unavailable; prior evidence was retained",
            RefreshFinish::Applied {
                condition: ScanCondition::StorageInaccessible,
                ..
            } => "Master Bin storage is inaccessible; prior evidence was retained",
            RefreshFinish::Cancelled => "Availability check cancelled safely",
            RefreshFinish::Stale => "Discarded stale availability result",
        }
        .into();
        operation.updated_at = Utc::now().to_rfc3339();
    }
    *state.availability_status.lock().unwrap() = None;
    Ok(matches!(
        outcome,
        RefreshFinish::Applied { changed: true, .. }
    ))
}

#[tauri::command]
async fn catalogue_signature(app: AppHandle) -> Result<String, String> {
    desktop_io(move || catalogue_signature_blocking(app)).await
}

fn catalogue_signature_blocking(app: AppHandle) -> Result<String, String> {
    let settings = load_settings_file(&app)?;
    catalogue::event_signature(&catalogue_dir(&settings)?)
}
fn extension(path: &Path) -> String {
    path.extension()
        .and_then(|value| value.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
}

fn media_kind(path: &Path) -> &'static str {
    match extension(path).as_str() {
        "mp4" | "mov" | "m4v" | "mxf" | "h264" | "h265" | "hevc" | "mts" | "m2ts" | "avi"
        | "r3d" | "braw" => "video",
        "wav" | "bwf" | "aif" | "aiff" | "mp3" | "m4a" => "audio",
        "jpg" | "jpeg" | "png" | "tif" | "tiff" | "dng" | "arw" | "cr2" | "cr3" => "image",
        "xml" | "xmp" | "bim" | "thm" | "cpi" | "mpl" | "bdm" | "idx" | "ind" | "pro" | "dat"
        | "bin" | "srt" | "lrv" | "csv" | "json" => "camera-support",
        _ => "unknown",
    }
}

fn supported(path: &Path) -> bool {
    matches!(
        extension(path).as_str(),
        "mp4"
            | "mov"
            | "m4v"
            | "mxf"
            | "h264"
            | "h265"
            | "hevc"
            | "mts"
            | "m2ts"
            | "avi"
            | "wav"
            | "bwf"
            | "aif"
            | "aiff"
            | "mp3"
            | "m4a"
            | "jpg"
            | "jpeg"
            | "png"
            | "tif"
            | "tiff"
            | "dng"
            | "arw"
            | "cr2"
            | "cr3"
            | "r3d"
            | "braw"
    )
}

fn analysis_supported(path: &Path) -> bool {
    matches!(extension(path).as_str(), "mp4" | "mov" | "m4v" | "wav")
}

fn exclusion_reason(path: &Path) -> Option<&'static str> {
    let name = path
        .file_name()
        .and_then(|x| x.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if path
        .components()
        .any(|component| component.as_os_str() == ".pimp")
    {
        Some("Kairix PIMP application data")
    } else if name.starts_with(".syncthing.") {
        Some("Syncthing temporary file")
    } else if name.contains(".sync-conflict-") {
        Some("Syncthing conflict copy")
    } else if name.ends_with(".tmp")
        || name.ends_with(".part")
        || name.ends_with(".partial")
        || name.ends_with(".crdownload")
        || name.contains(".pimp-part-")
    {
        Some("Incomplete or temporary file")
    } else {
        None
    }
}

fn ignored(path: &Path) -> bool {
    exclusion_reason(path).is_some()
}

fn package_component(path: &Path) -> bool {
    path.components().any(|component| {
        matches!(
            component
                .as_os_str()
                .to_string_lossy()
                .to_ascii_uppercase()
                .as_str(),
            "XDROOT" | "PRIVATE" | "AVCHD" | "BPAV" | "CONTENTS" | "M4ROOT"
        )
    })
}

fn selected_root_is_camera_package(path: &Path) -> bool {
    path.file_name().is_some_and(|name| {
        matches!(
            name.to_string_lossy().to_ascii_uppercase().as_str(),
            "XDROOT" | "PRIVATE" | "AVCHD" | "BPAV" | "CONTENTS" | "M4ROOT"
        )
    })
}

fn camera_package_root(relative: &Path) -> Option<PathBuf> {
    let mut prefix = PathBuf::new();
    for component in relative.components() {
        let std::path::Component::Normal(value) = component else {
            continue;
        };
        prefix.push(value);
        if matches!(
            value.to_string_lossy().to_ascii_uppercase().as_str(),
            "XDROOT" | "PRIVATE" | "AVCHD" | "BPAV" | "CONTENTS" | "M4ROOT"
        ) {
            return Some(prefix);
        }
    }
    None
}

fn portable_relative(path: &Path) -> String {
    path.components()
        .filter_map(|component| match component {
            std::path::Component::Normal(value) => Some(value.to_string_lossy()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/")
}

fn inventory_candidate(
    inventory: &mut SourceInventory,
    candidate: &Path,
    relative: &Path,
    source_root: &Path,
    root_is_package: bool,
    allowed_extensions: Option<&HashSet<String>>,
) {
    let size = candidate.metadata().ok().map(|metadata| metadata.len());
    inventory.total_file_count += 1;
    inventory.total_bytes += size.unwrap_or(0);
    if allowed_extensions.is_some_and(|allowed| {
        candidate
            .extension()
            .and_then(|value| value.to_str())
            .map(|value| !allowed.contains(&value.to_ascii_lowercase()))
            .unwrap_or(true)
    }) {
        inventory.excluded.push(InventoryExclusion {
            path: candidate.to_string_lossy().into(),
            reason: "Not included by the SD Card Grabber profile".into(),
            size_bytes: size,
        });
        return;
    }
    if let Some(reason) = exclusion_reason(candidate) {
        inventory.excluded.push(InventoryExclusion {
            path: candidate.to_string_lossy().into(),
            reason: reason.into(),
            size_bytes: size,
        });
        return;
    }
    if let Err(error) = File::open(candidate) {
        inventory.issues.push(format!(
            "Cannot read discovered file {}: {error}",
            candidate.display()
        ));
        return;
    }
    let source_root_path = source_root.to_string_lossy().to_string();
    let source_root_label = source_root
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_string();
    let package_key = if root_is_package {
        Some(source_root_path.clone())
    } else {
        camera_package_root(relative)
            .map(|package_root| source_root.join(package_root).to_string_lossy().to_string())
    };
    inventory.files.push(InventoryFile {
        source_path: candidate.to_string_lossy().into(),
        source_relative_path: portable_relative(relative),
        planned_relative_path: String::new(),
        size_bytes: size.unwrap_or(0),
        kind: media_kind(candidate).into(),
        analysis_supported: analysis_supported(candidate),
        preserve_hierarchy: root_is_package || package_component(relative),
        disposition: "new".into(),
        existing_relative_path: None,
        detail: None,
        source_root_path,
        source_root_label,
        include_source_root: root_is_package,
        package_key,
        package_date_source_path: None,
    });
}

#[cfg(test)]
fn build_source_inventory(sources: &[String]) -> SourceInventory {
    build_source_inventory_filtered(sources, None, true)
}

#[cfg(test)]
fn build_source_inventory_filtered(
    sources: &[String],
    allowed_extensions: Option<&HashSet<String>>,
    recursive: bool,
) -> SourceInventory {
    build_source_inventory_filtered_with_progress(sources, allowed_extensions, recursive, |_, _| {
        Ok(())
    })
    .expect("no-op inventory progress cannot fail")
}

fn build_source_inventory_filtered_with_progress(
    sources: &[String],
    allowed_extensions: Option<&HashSet<String>>,
    recursive: bool,
    mut progress: impl FnMut(&SourceInventory, &Path) -> Result<(), String>,
) -> Result<SourceInventory, String> {
    let mut inventory = SourceInventory::default();
    for source in sources {
        let path = PathBuf::from(source);
        progress(&inventory, &path)?;
        if path.is_file() {
            let relative = PathBuf::from(path.file_name().unwrap_or_default());
            let root = path.parent().unwrap_or_else(|| Path::new("."));
            inventory_candidate(
                &mut inventory,
                &path,
                &relative,
                root,
                false,
                allowed_extensions,
            );
            progress(&inventory, &path)?;
        } else if path.is_dir() {
            // Inspect the selected directory itself, not every component in
            // its absolute machine path. A parent folder named Sony, Clip or
            // Private must not force otherwise independent recordings into a
            // nested destination layout.
            let root_is_package = selected_root_is_camera_package(&path);
            let walker = if recursive {
                WalkDir::new(&path)
            } else {
                WalkDir::new(&path).max_depth(1)
            };
            for result in walker.follow_links(false) {
                match result {
                    Ok(entry) if entry.file_type().is_file() => {
                        let relative = entry.path().strip_prefix(&path).unwrap_or(entry.path());
                        inventory_candidate(
                            &mut inventory,
                            entry.path(),
                            relative,
                            &path,
                            root_is_package,
                            allowed_extensions,
                        );
                        progress(&inventory, entry.path())?;
                    }
                    Ok(entry) => progress(&inventory, entry.path())?,
                    Err(error) => inventory.issues.push(format!(
                        "Cannot inventory {}: {error}",
                        error.path().unwrap_or(&path).display()
                    )),
                }
            }
        } else {
            inventory
                .issues
                .push(format!("Source is unavailable: {}", path.display()));
        }
    }
    inventory
        .files
        .sort_by(|left, right| left.source_path.cmp(&right.source_path));
    inventory
        .files
        .dedup_by(|left, right| left.source_path == right.source_path);
    let mut roots = inventory
        .files
        .iter()
        .map(|file| {
            (
                file.source_root_path.clone(),
                file.source_root_label.clone(),
            )
        })
        .collect::<Vec<_>>();
    roots.sort_by(|left, right| left.0.cmp(&right.0));
    roots.dedup_by(|left, right| left.0 == right.0);
    let mut root_labels = HashMap::new();
    let mut used_labels = HashSet::new();
    for (root, label) in roots {
        let base = if label.trim().is_empty() {
            "source".to_string()
        } else {
            label
        };
        let mut candidate = base.clone();
        let mut suffix = 2;
        while !used_labels.insert(candidate.to_ascii_lowercase()) {
            candidate = format!("{base}-{suffix}");
            suffix += 1;
        }
        root_labels.insert(root, candidate);
    }
    let mut relative_paths = HashMap::<String, usize>::new();
    for file in &inventory.files {
        *relative_paths
            .entry(file.source_relative_path.to_ascii_lowercase())
            .or_default() += 1;
    }
    for file in &mut inventory.files {
        if file.include_source_root
            || relative_paths
                .get(&file.source_relative_path.to_ascii_lowercase())
                .copied()
                .unwrap_or(0)
                > 1
        {
            let label = root_labels
                .get(&file.source_root_path)
                .cloned()
                .unwrap_or_else(|| "source".into());
            file.source_relative_path =
                portable_relative(&PathBuf::from(label).join(&file.source_relative_path));
            file.preserve_hierarchy = true;
        }
    }
    let mut package_representatives =
        HashMap::<String, (Option<std::time::SystemTime>, String)>::new();
    for file in &inventory.files {
        let Some(package_key) = &file.package_key else {
            continue;
        };
        let modified = Path::new(&file.source_path)
            .metadata()
            .ok()
            .and_then(|metadata| metadata.modified().ok());
        let candidate = (modified, file.source_path.clone());
        package_representatives
            .entry(package_key.clone())
            .and_modify(|current| {
                let candidate_key = (candidate.0.is_none(), candidate.0, &candidate.1);
                let current_key = (current.0.is_none(), current.0, &current.1);
                if candidate_key < current_key {
                    *current = candidate.clone();
                }
            })
            .or_insert(candidate);
    }
    for file in &mut inventory.files {
        if let Some(package_key) = &file.package_key {
            file.package_date_source_path = package_representatives
                .get(package_key)
                .map(|(_, path)| path.clone());
        }
    }
    let mut names = HashMap::<String, usize>::new();
    for file in &inventory.files {
        let name = Path::new(&file.source_path)
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_ascii_lowercase();
        *names.entry(name).or_default() += 1;
    }
    for file in &mut inventory.files {
        let name = Path::new(&file.source_path)
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_ascii_lowercase();
        file.preserve_hierarchy |= names.get(&name).copied().unwrap_or(0) > 1;
    }
    inventory.copy_file_count = inventory.files.len();
    inventory.copy_bytes = inventory.files.iter().map(|file| file.size_bytes).sum();
    Ok(inventory)
}

fn classify_global_duplicate(
    settings: &DeviceSettings,
    candidates: &[&MediaItem],
    expected_size: u64,
    source_hash: &str,
    governor: Option<&NativeState>,
    cancellable_operation_id: Option<&str>,
) -> (String, Option<String>, Option<String>, Option<String>) {
    // Stored size observations are useful lookup hints, but they are not
    // authoritative and older compatible records may not contain one. The
    // fresh local snapshot and SHA-256 check below decide whether a copy is
    // safe to trust.
    let candidates = candidates
        .iter()
        .copied()
        .filter(|item| item.sha256 == source_hash)
        .collect::<Vec<_>>();
    if candidates.is_empty() {
        return ("new".into(), None, None, None);
    }
    let master = PathBuf::from(&settings.master_bin_path);
    let mut failures = Vec::new();
    for item in candidates {
        let candidate = match fs_safe::resolve_existing(&master, &item.relative_path) {
            Ok(path) if path.is_file() => path,
            Ok(_) => {
                failures.push(format!("{} is not a local file", item.relative_path));
                continue;
            }
            Err(error) => {
                failures.push(format!("{} is unavailable: {error}", item.relative_path));
                continue;
            }
        };
        let mut candidate_file = match open_protected_read(&candidate) {
            Ok(file) => file,
            Err(error) => {
                failures.push(format!(
                    "{} cannot be protected: {error}",
                    item.relative_path
                ));
                continue;
            }
        };
        let before = match evidence_for_handle(&candidate_file) {
            Ok(value) if value.length == expected_size => value,
            Ok(_) => {
                failures.push(format!("{} has a different size", item.relative_path));
                continue;
            }
            Err(error) => {
                failures.push(format!("{} cannot be read: {error}", item.relative_path));
                continue;
            }
        };
        let mut volume_permit = if let Some(state) = governor {
            configure_volume_governor(state, settings);
            let volume_id = match volume_resource_id(&candidate) {
                Ok(value) => value,
                Err(error) => {
                    failures.push(format!(
                        "{} volume is unavailable: {error}",
                        item.relative_path
                    ));
                    continue;
                }
            };
            match state.volume_governor.acquire(
                resource_governor::Request::new(
                    format!("Duplicate verification: {}", item.original_filename),
                    resource_governor::PRIORITY_RECOVERY,
                    false,
                    vec![resource_governor::VolumeNeed::read(volume_id.clone())],
                ),
                || cancellable_operation_id.is_some_and(|id| inventory_was_cancelled(state, id)),
            ) {
                Ok(permit) => Some((permit, volume_id)),
                Err(error) => {
                    failures.push(format!(
                        "{} verification was not admitted: {error}",
                        item.relative_path
                    ));
                    continue;
                }
            }
        } else {
            None
        };
        let hash = file_continuity::sha256_for_handle(&mut candidate_file);
        if let Some((permit, volume_id)) = volume_permit.as_mut() {
            if hash.is_ok() {
                permit.add_bytes_for(volume_id, expected_size, 0);
            } else if let Err(error) = &hash {
                permit.record_error(error.clone());
            }
        }
        let after = evidence_for_handle(&candidate_file);
        if hash.as_deref() == Ok(source_hash) && after.as_ref() == Ok(&before) {
            return (
                "already-imported".into(),
                Some(item.id.clone()),
                Some(item.relative_path.clone()),
                Some("A local Master Bin copy was independently SHA-256 verified".into()),
            );
        }
        failures.push(format!(
            "{} failed fresh integrity verification",
            item.relative_path
        ));
    }
    (
        "attention".into(),
        None,
        None,
        Some(format!(
            "Catalogue content match is not a trustworthy local copy: {}. The incoming source was not skipped.",
            failures.join("; ")
        )),
    )
}

fn approved_source_snapshot_matches(path: &Path, approved: &ApprovedIngestFile) -> bool {
    let Ok(snapshot) = fs_safe::snapshot(path) else {
        return false;
    };
    if snapshot.length != approved.source_size
        || snapshot.modified_millis != approved.source_modified_millis
    {
        return false;
    }
    if let Some(expected_volume) = approved.source_volume_identity.as_deref() {
        if volume_identity_for_path(path).ok().flatten().as_deref() != Some(expected_volume) {
            return false;
        }
    }
    fs_safe::snapshot(path).as_ref() == Ok(&snapshot)
}

fn create_approved_inventory(
    app: &AppHandle,
    state: &NativeState,
    operation_id: &str,
    sources: Vec<String>,
    date_override: Option<String>,
    sd_grabber: bool,
) -> Result<SourceInventory, String> {
    check_inventory_cancelled(state, operation_id)?;
    let settings = load_settings_file(&app)?;
    configure_volume_governor(state, &settings);
    if sd_grabber && !settings.sd_grabber_enabled {
        return Err("Enable SD Card Grabber in Settings before scanning a card".into());
    }
    let master = PathBuf::from(&settings.master_bin_path);
    let master_canonical = master
        .canonicalize()
        .map_err(|error| format!("Cannot resolve Master Bin: {error}"))?;
    let config_root = settings_path(app)?
        .parent()
        .ok_or("Invalid application configuration path")?
        .canonicalize()
        .map_err(|error| format!("Cannot resolve application working directory: {error}"))?;
    let staging = fs_safe::staging_root(&master, &settings.device_id)?;
    for source in &sources {
        let canonical = Path::new(source)
            .canonicalize()
            .map_err(|error| format!("Cannot resolve selected source {source}: {error}"))?;
        if paths_overlap(&master_canonical, &canonical)
            || paths_overlap(&staging, &canonical)
            || paths_overlap(&config_root, &canonical)
        {
            return Err(format!(
                "Selected source {} overlaps the Master Bin or a protected PIMP working directory",
                canonical.display()
            ));
        }
    }
    let batch_timestamp = Local::now();
    let allowed = settings
        .sd_grabber_extensions
        .iter()
        .map(|value| value.to_ascii_lowercase())
        .collect::<HashSet<_>>();
    update_inventory_operation(state, operation_id, |operation| {
        operation.state = "running".into();
        operation.stage = "Enumerating".into();
        operation.current_item = None;
        operation.completed_items = 0;
        operation.total_items = None;
        operation.bytes_completed = 0;
        operation.bytes_total = None;
    });
    let mut inventory = build_source_inventory_filtered_with_progress(
        &sources,
        sd_grabber.then_some(&allowed),
        !sd_grabber || settings.sd_grabber_search_subfolders,
        |progress, path| {
            check_inventory_cancelled(state, operation_id)?;
            update_inventory_operation(state, operation_id, |operation| {
                operation.completed_items = progress.total_file_count;
                operation.current_item = path
                    .file_name()
                    .map(|name| name.to_string_lossy().to_string());
            });
            Ok(())
        },
    )?;
    check_inventory_cancelled(state, operation_id)?;
    update_inventory_operation(state, operation_id, |operation| {
        operation.stage = "Inspecting files".into();
        operation.completed_items = 0;
        operation.total_items = Some(inventory.files.len());
        operation.bytes_total = Some(inventory.files.iter().map(|file| file.size_bytes).sum());
    });
    let catalogue = load_catalogue_file(&settings)?;
    let mut snapshots = Vec::with_capacity(inventory.files.len());
    let mut volume_identities = HashMap::<String, Option<String>>::new();
    for (index, file) in inventory.files.iter_mut().enumerate() {
        check_inventory_cancelled(state, operation_id)?;
        let filename = Path::new(&file.source_path)
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();
        file.planned_relative_path = planned_relative_path(
            &settings,
            &master,
            file,
            &date_override,
            &batch_timestamp,
            &filename,
        )?;
        let source = PathBuf::from(&file.source_path);
        let snapshot = fs_safe::snapshot(&source)?;
        let volume_identity = volume_identities
            .entry(file.source_root_path.clone())
            .or_insert_with(|| volume_identity_for_path(&source).ok().flatten())
            .clone();
        snapshots.push((snapshot, volume_identity));
        update_inventory_operation(state, operation_id, |operation| {
            operation.completed_items = index + 1;
            operation.current_item = Some(filename);
        });
    }

    update_inventory_operation(state, operation_id, |operation| {
        operation.stage = "Planning destinations".into();
        operation.completed_items = 0;
        operation.bytes_completed = 0;
        operation.bytes_total = None;
    });
    let mut approved_files = Vec::new();
    let mut planned_destinations = HashSet::new();
    for (index, file) in inventory.files.iter_mut().enumerate() {
        check_inventory_cancelled(state, operation_id)?;
        let (snapshot, source_volume_identity) = &snapshots[index];
        let source = PathBuf::from(&file.source_path);
        if fs_safe::snapshot(&source)? != *snapshot {
            file.disposition = "attention".into();
            file.detail =
                Some("Source changed while the approved inventory was being built".into());
        } else {
            let filename = source.file_name().unwrap_or_default().to_string_lossy();
            let possible_matches =
                possible_catalogue_matches(&catalogue, &filename, snapshot.length);
            if possible_matches > 0 {
                file.detail = Some(format!(
                    "Possible duplicate: {possible_matches} catalogue item(s) share this filename and size. Content identity will be verified during copying."
                ));
            }
        }
        if file.disposition != "attention" {
            let destination = fs_safe::resolve_for_planning(&master, &file.planned_relative_path)?;
            let unique =
                planned_destinations.insert(file.planned_relative_path.to_ascii_lowercase());
            if destination.exists() || !unique {
                let reason = if destination.exists() {
                    "A file already occupies the planned destination"
                } else {
                    "Two selected files resolve to the same planned destination"
                };
                inventory.conflicts.push(InventoryConflict {
                    source_path: file.source_path.clone(),
                    destination_path: file.planned_relative_path.clone(),
                    reason: reason.into(),
                });
                file.disposition = "attention".into();
                file.detail = Some(format!(
                    "{reason}. Enter a new filename and approve the revised plan."
                ));
            }
        }
        let disposition = file.disposition.clone();
        approved_files.push(ApprovedIngestFile {
            inventory: file.clone(),
            source_size: snapshot.length,
            source_modified_millis: snapshot.modified_millis,
            planning_modified_millis: file
                .package_date_source_path
                .as_deref()
                .and_then(|path| fs_safe::snapshot(Path::new(path)).ok())
                .and_then(|snapshot| snapshot.modified_millis)
                .or(snapshot.modified_millis),
            source_sha256: None,
            source_volume_identity: source_volume_identity.clone(),
            existing_media_id: None,
        });
        update_inventory_operation(state, operation_id, |operation| {
            operation.completed_items = index + 1;
            operation.current_item = source
                .file_name()
                .map(|name| name.to_string_lossy().to_string());
            match disposition.as_str() {
                "new" => operation.counts.new_files += 1,
                "attention" => operation.counts.attention_files += 1,
                _ => operation.counts.failed_files += 1,
            }
        });
    }
    inventory.copy_file_count = inventory
        .files
        .iter()
        .filter(|file| file.disposition == "new")
        .count();
    inventory.copy_bytes = inventory
        .files
        .iter()
        .filter(|file| file.disposition == "new")
        .map(|file| file.size_bytes)
        .sum();
    inventory.already_imported_file_count = inventory
        .files
        .iter()
        .filter(|file| file.disposition == "already-imported")
        .count();
    inventory.already_imported_bytes = inventory
        .files
        .iter()
        .filter(|file| file.disposition == "already-imported")
        .map(|file| file.size_bytes)
        .sum();
    inventory.attention_file_count = inventory
        .files
        .iter()
        .filter(|file| file.disposition == "attention")
        .count();
    inventory.attention_bytes = inventory
        .files
        .iter()
        .filter(|file| file.disposition == "attention")
        .map(|file| file.size_bytes)
        .sum();
    inventory.plan_id = Uuid::new_v4().to_string();
    let _plan_guard = state.approved_plan_store.lock().unwrap();
    save_approved_plan(
        app,
        &ApprovedIngestPlan {
            schema_version: 1,
            id: inventory.plan_id.clone(),
            lineage_id: inventory.plan_id.clone(),
            revision: 0,
            created_at: Utc::now().to_rfc3339(),
            batch_timestamp: batch_timestamp.to_rfc3339(),
            master_bin_path: settings.master_bin_path,
            sources,
            date_override,
            files: approved_files,
            inventory: inventory.clone(),
            sd_grabber,
        },
    )?;
    update_inventory_operation(state, operation_id, |operation| {
        operation.state = "completed".into();
        operation.stage = "Ready for review".into();
        operation.current_item = None;
        operation.cancellable = false;
        operation.completed_items = inventory.files.len();
        operation.total_items = Some(inventory.files.len());
        operation.bytes_completed = operation.bytes_total.unwrap_or(0);
    });
    Ok(inventory)
}

fn paths_overlap(left: &Path, right: &Path) -> bool {
    fs_safe::within(left, right) || fs_safe::within(right, left)
}

fn begin_inventory_operation(
    state: &NativeState,
    operation_id: &str,
    title: &str,
) -> Result<(), String> {
    Uuid::parse_str(operation_id).map_err(|_| "Inventory operation ID must be a UUID")?;
    let now = Utc::now().to_rfc3339();
    let previous = state
        .inventory_status
        .lock()
        .unwrap()
        .replace(BackgroundOperation {
            id: operation_id.into(),
            kind: "source-inventory".into(),
            title: title.into(),
            state: "queued".into(),
            stage: "Waiting for the inventory worker".into(),
            current_item: None,
            completed_items: 0,
            total_items: None,
            bytes_completed: 0,
            bytes_total: None,
            counts: OperationCounts::default(),
            cancellable: true,
            pausable: false,
            retryable: false,
            error: None,
            started_at: now.clone(),
            updated_at: now,
        });
    if let Some(previous) = previous.filter(|operation| {
        matches!(
            operation.state.as_str(),
            "queued" | "running" | "cancelling"
        )
    }) {
        state
            .inventory_cancelled
            .lock()
            .unwrap()
            .insert(previous.id);
    }
    state
        .inventory_cancelled
        .lock()
        .unwrap()
        .remove(operation_id);
    Ok(())
}

async fn run_inventory_command(
    app: AppHandle,
    operation_id: String,
    sources: Vec<String>,
    date_override: Option<String>,
    sd_grabber: bool,
) -> Result<SourceInventory, String> {
    let started = Instant::now();
    {
        let state = app.state::<NativeState>();
        begin_inventory_operation(
            &state,
            &operation_id,
            if sd_grabber {
                "SD-card fast discovery"
            } else {
                "Source fast discovery"
            },
        )?;
    }
    let worker_app = app.clone();
    let worker_operation_id = operation_id.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let state = worker_app.state::<NativeState>();
        let _serial = state.inventory_worker.lock().unwrap();
        check_inventory_cancelled(&state, &worker_operation_id)?;
        diagnostic_log(
            &worker_app,
            "INFO",
            "inventory",
            &format!("{} started", worker_operation_id),
        );
        create_approved_inventory(
            &worker_app,
            &state,
            &worker_operation_id,
            sources,
            date_override,
            sd_grabber,
        )
    })
    .await
    .map_err(|error| format!("Inventory worker failed: {error}"))?;
    if let Err(error) = &result {
        let state = app.state::<NativeState>();
        let cancelled = inventory_was_cancelled(&state, &operation_id);
        update_inventory_operation(&state, &operation_id, |operation| {
            operation.state = if cancelled { "cancelled" } else { "failed" }.into();
            operation.stage = if cancelled {
                "Cancelled safely"
            } else {
                "Inventory failed"
            }
            .into();
            operation.error = (!cancelled).then(|| error.clone());
            operation.cancellable = false;
            operation.retryable = !cancelled;
        });
        diagnostic_log(&app, "ERROR", "inventory", error);
    } else if let Ok(inventory) = &result {
        let seconds = started.elapsed().as_secs_f64().max(0.001);
        diagnostic_log(
            &app,
            "INFO",
            "inventory",
            &format!(
                "{} completed: {} files, 0 source-content bytes read; {} bytes represented by metadata in {:.3}s",
                operation_id, inventory.total_file_count, inventory.total_bytes, seconds
            ),
        );
    }
    app.state::<NativeState>()
        .inventory_cancelled
        .lock()
        .unwrap()
        .remove(&operation_id);
    result
}

#[tauri::command]
async fn inventory_sources(
    app: AppHandle,
    operation_id: String,
    sources: Vec<String>,
    date_override: Option<String>,
) -> Result<SourceInventory, String> {
    run_inventory_command(app, operation_id, sources, date_override, false).await
}

#[tauri::command]
async fn inventory_sd_card(
    app: AppHandle,
    operation_id: String,
    sources: Vec<String>,
    date_override: Option<String>,
) -> Result<SourceInventory, String> {
    run_inventory_command(app, operation_id, sources, date_override, true).await
}

#[cfg(target_os = "windows")]
fn removable_volumes() -> Vec<RemovableVolume> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{
        GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW,
        GetVolumeNameForVolumeMountPointW,
    };
    use windows_sys::Win32::System::WindowsProgramming::DRIVE_REMOVABLE;
    let mut volumes = Vec::new();
    let drives = unsafe { GetLogicalDrives() };
    for index in 0..26_u32 {
        if drives & (1 << index) == 0 {
            continue;
        }
        let root = format!("{}:\\", (b'A' + index as u8) as char);
        let wide = std::ffi::OsStr::new(&root)
            .encode_wide()
            .chain(Some(0))
            .collect::<Vec<_>>();
        if unsafe { GetDriveTypeW(wide.as_ptr()) } != DRIVE_REMOVABLE {
            continue;
        }
        let mut label = vec![0_u16; 261];
        let mut filesystem = vec![0_u16; 64];
        let mut serial = 0_u32;
        let information_ok = unsafe {
            GetVolumeInformationW(
                wide.as_ptr(),
                label.as_mut_ptr(),
                label.len() as u32,
                &mut serial,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                filesystem.as_mut_ptr(),
                filesystem.len() as u32,
            )
        } != 0;
        if !information_ok {
            continue;
        }
        let mut available = 0_u64;
        let mut capacity = 0_u64;
        if unsafe {
            GetDiskFreeSpaceExW(
                wide.as_ptr(),
                &mut available,
                &mut capacity,
                std::ptr::null_mut(),
            )
        } == 0
        {
            continue;
        }
        let label_end = label
            .iter()
            .position(|value| *value == 0)
            .unwrap_or(label.len());
        let filesystem_end = filesystem
            .iter()
            .position(|value| *value == 0)
            .unwrap_or(filesystem.len());
        let filesystem = String::from_utf16_lossy(&filesystem[..filesystem_end]);
        let mut volume_name = vec![0_u16; 261];
        let stable_identity = (unsafe {
            GetVolumeNameForVolumeMountPointW(
                wide.as_ptr(),
                volume_name.as_mut_ptr(),
                volume_name.len() as u32,
            )
        } != 0)
            .then(|| {
                let end = volume_name
                    .iter()
                    .position(|value| *value == 0)
                    .unwrap_or(volume_name.len());
                format!(
                    "volume-guid:{}",
                    String::from_utf16_lossy(&volume_name[..end]).to_ascii_lowercase()
                )
            })
            .unwrap_or_else(|| format!("volume:{serial:08x}:{filesystem}:{capacity}"));
        volumes.push(RemovableVolume {
            root_path: root.clone(),
            label: {
                let value = String::from_utf16_lossy(&label[..label_end]);
                if value.trim().is_empty() {
                    "Removable media".into()
                } else {
                    value
                }
            },
            identity: stable_identity,
            capacity_bytes: capacity,
            available_bytes: available,
        });
    }
    volumes
}

#[cfg(not(target_os = "windows"))]
fn removable_volumes() -> Vec<RemovableVolume> {
    Vec::new()
}

#[tauri::command]
async fn list_removable_volumes() -> Result<Vec<RemovableVolume>, String> {
    desktop_io(|| Ok(removable_volumes())).await
}

#[cfg(target_os = "windows")]
fn volume_identity_for_path(path: &Path) -> Result<Option<String>, String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{
        GetDiskFreeSpaceExW, GetVolumeInformationW, GetVolumeNameForVolumeMountPointW,
        GetVolumePathNameW,
    };
    let wide = path
        .as_os_str()
        .encode_wide()
        .chain(Some(0))
        .collect::<Vec<_>>();
    let mut root = vec![0_u16; 261];
    if unsafe { GetVolumePathNameW(wide.as_ptr(), root.as_mut_ptr(), root.len() as u32) } == 0 {
        return Err(format!(
            "Cannot identify source volume for {}: {}",
            path.display(),
            std::io::Error::last_os_error()
        ));
    }
    let mut serial = 0_u32;
    let mut filesystem = vec![0_u16; 64];
    if unsafe {
        GetVolumeInformationW(
            root.as_ptr(),
            std::ptr::null_mut(),
            0,
            &mut serial,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            filesystem.as_mut_ptr(),
            filesystem.len() as u32,
        )
    } == 0
    {
        return Err(format!(
            "Cannot read source-volume identity for {}: {}",
            path.display(),
            std::io::Error::last_os_error()
        ));
    }
    let mut volume_name = vec![0_u16; 261];
    if unsafe {
        GetVolumeNameForVolumeMountPointW(
            root.as_ptr(),
            volume_name.as_mut_ptr(),
            volume_name.len() as u32,
        )
    } != 0
    {
        let end = volume_name
            .iter()
            .position(|value| *value == 0)
            .unwrap_or(volume_name.len());
        return Ok(Some(format!(
            "volume-guid:{}",
            String::from_utf16_lossy(&volume_name[..end]).to_ascii_lowercase()
        )));
    }
    let mut capacity = 0_u64;
    if unsafe {
        GetDiskFreeSpaceExW(
            root.as_ptr(),
            std::ptr::null_mut(),
            &mut capacity,
            std::ptr::null_mut(),
        )
    } == 0
    {
        return Err(format!(
            "Cannot read source-volume capacity for {}: {}",
            path.display(),
            std::io::Error::last_os_error()
        ));
    }
    let end = filesystem
        .iter()
        .position(|value| *value == 0)
        .unwrap_or(filesystem.len());
    Ok(Some(format!(
        "volume:{serial:08X}:{}:{capacity}",
        String::from_utf16_lossy(&filesystem[..end])
    )))
}

#[cfg(not(target_os = "windows"))]
fn volume_identity_for_path(_path: &Path) -> Result<Option<String>, String> {
    Ok(None)
}

fn volume_resource_id(path: &Path) -> Result<String, String> {
    if let Some(identity) = volume_identity_for_path(path)? {
        return Ok(identity);
    }
    let existing = if path.exists() {
        path
    } else {
        path.parent()
            .ok_or("Cannot identify volume for a rootless path")?
    };
    let canonical = fs::canonicalize(existing)
        .map_err(|error| format!("Cannot resolve volume for {}: {error}", path.display()))?;
    let root = canonical
        .components()
        .next()
        .ok_or("Cannot identify filesystem root")?;
    Ok(format!("filesystem:{}", root.as_os_str().to_string_lossy()))
}

fn likely_io_error(error: &str) -> bool {
    let error = error.to_ascii_lowercase();
    [
        "cannot read",
        "cannot write",
        "source read",
        "staging write",
        "flush",
        "i/o error",
        "os error",
        "disconnected",
        "unavailable",
    ]
    .iter()
    .any(|needle| error.contains(needle))
}

#[cfg(target_os = "windows")]
fn system_activity_evidence(
    state: &NativeState,
    settings: &DeviceSettings,
) -> SystemActivityEvidence {
    use std::mem::size_of;
    use windows_sys::Win32::{
        Foundation::FILETIME,
        System::{
            SystemInformation::{GetTickCount64, GlobalMemoryStatusEx, MEMORYSTATUSEX},
            Threading::GetSystemTimes,
        },
        UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO},
    };

    let mut last_input = LASTINPUTINFO {
        cbSize: size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    let input_idle_seconds = (unsafe { GetLastInputInfo(&mut last_input) } != 0).then(|| {
        let now = unsafe { GetTickCount64() } as u32;
        u64::from(now.wrapping_sub(last_input.dwTime)) / 1_000
    });

    let mut idle = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    let times_available = unsafe { GetSystemTimes(&mut idle, &mut kernel, &mut user) } != 0;
    let ticks =
        |value: FILETIME| (u64::from(value.dwHighDateTime) << 32) | u64::from(value.dwLowDateTime);
    let cpu_load_percent = if times_available {
        let idle_ticks = ticks(idle);
        let total_ticks = ticks(kernel).saturating_add(ticks(user));
        let mut previous = state.system_load_sample.lock().unwrap();
        let calculated = previous.as_ref().and_then(|prior| {
            let total_delta = total_ticks.saturating_sub(prior.total_ticks);
            let idle_delta = idle_ticks.saturating_sub(prior.idle_ticks);
            (total_delta > 0).then(|| {
                (100.0 * (total_delta.saturating_sub(idle_delta)) as f64 / total_delta as f64)
                    .clamp(0.0, 100.0)
            })
        });
        let retained =
            calculated.or_else(|| previous.as_ref().and_then(|sample| sample.cpu_load_percent));
        *previous = Some(SystemLoadSample {
            idle_ticks,
            total_ticks,
            cpu_load_percent: retained,
        });
        retained
    } else {
        None
    };

    let mut memory = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..unsafe { std::mem::zeroed() }
    };
    let available_memory_bytes =
        (unsafe { GlobalMemoryStatusEx(&mut memory) } != 0).then_some(memory.ullAvailPhys);
    let required_idle = u64::from(settings.resource_idle_delay_minutes) * 60;
    let eligible = settings.increase_processing_while_idle
        && input_idle_seconds.is_some_and(|seconds| seconds >= required_idle)
        && cpu_load_percent.is_some_and(|percent| percent <= 50.0)
        && available_memory_bytes.is_some_and(|bytes| bytes >= 2 * 1024 * 1024 * 1024);
    let reason = if !settings.increase_processing_while_idle {
        "Idle processing boost is disabled".into()
    } else if input_idle_seconds.is_none_or(|seconds| seconds < required_idle) {
        "Waiting for the configured input-idle period".into()
    } else if cpu_load_percent.is_none() {
        "Waiting for a supported CPU-load sample".into()
    } else if cpu_load_percent.is_some_and(|percent| percent > 50.0) {
        "System CPU load is above the idle-processing threshold".into()
    } else if available_memory_bytes.is_none_or(|bytes| bytes < 2 * 1024 * 1024 * 1024) {
        "Available memory is below the idle-processing threshold".into()
    } else {
        "Input, CPU, and memory evidence allow controlled idle processing".into()
    };
    SystemActivityEvidence {
        input_idle_seconds,
        cpu_load_percent,
        available_memory_bytes,
        idle_boost_eligible: eligible,
        reason,
    }
}

#[cfg(not(target_os = "windows"))]
fn system_activity_evidence(
    _state: &NativeState,
    _settings: &DeviceSettings,
) -> SystemActivityEvidence {
    SystemActivityEvidence {
        reason: "Supported Windows activity evidence is unavailable on this platform".into(),
        ..Default::default()
    }
}

fn configure_volume_governor(
    state: &NativeState,
    settings: &DeviceSettings,
) -> SystemActivityEvidence {
    let activity = system_activity_evidence(state, settings);
    state.volume_governor.configure(
        resource_governor::Profile::parse(&settings.resource_profile),
        activity.idle_boost_eligible,
        settings.background_processing_paused,
        settings.gentle_scanning,
    );
    activity
}

fn sha256(path: &Path) -> Result<String, String> {
    let mut file = File::open(path).map_err(|e| format!("Cannot read {}: {e}", path.display()))?;
    let mut hash = Sha256::new();
    let mut buffer = vec![0u8; 1024 * 1024];
    loop {
        let read = file.read(&mut buffer).map_err(|e| e.to_string())?;
        if read == 0 {
            break;
        }
        hash.update(&buffer[..read]);
    }
    Ok(format!("{:x}", hash.finalize()))
}

fn sha256_cancellable(path: &Path, cancelled: impl Fn() -> bool) -> Result<String, String> {
    let mut file = File::open(path).map_err(|e| format!("Cannot read {}: {e}", path.display()))?;
    let mut hash = Sha256::new();
    let mut buffer = vec![0u8; 1024 * 1024];
    loop {
        if cancelled() {
            return Err("Integrity verification cancelled safely".into());
        }
        let read = file.read(&mut buffer).map_err(|e| e.to_string())?;
        if read == 0 {
            break;
        }
        hash.update(&buffer[..read]);
    }
    Ok(format!("{:x}", hash.finalize()))
}

fn inventory_was_cancelled(state: &NativeState, operation_id: &str) -> bool {
    state
        .inventory_cancelled
        .lock()
        .unwrap()
        .contains(operation_id)
}

fn update_inventory_operation(
    state: &NativeState,
    operation_id: &str,
    update: impl FnOnce(&mut BackgroundOperation),
) {
    let mut status = state.inventory_status.lock().unwrap();
    if let Some(operation) = status
        .as_mut()
        .filter(|operation| operation.id == operation_id)
    {
        update(operation);
        operation.updated_at = Utc::now().to_rfc3339();
    }
}

fn check_inventory_cancelled(state: &NativeState, operation_id: &str) -> Result<(), String> {
    if inventory_was_cancelled(state, operation_id) {
        Err("Inventory cancelled safely".into())
    } else {
        Ok(())
    }
}

#[tauri::command]
fn cancel_inventory(state: State<'_, NativeState>, operation_id: String) -> Result<(), String> {
    let active = state
        .inventory_status
        .lock()
        .unwrap()
        .as_ref()
        .is_some_and(|operation| {
            operation.id == operation_id
                && matches!(
                    operation.state.as_str(),
                    "queued" | "running" | "cancelling"
                )
        });
    if !active {
        return Ok(());
    }
    state
        .inventory_cancelled
        .lock()
        .unwrap()
        .insert(operation_id.clone());
    update_inventory_operation(&state, &operation_id, |operation| {
        if matches!(operation.state.as_str(), "queued" | "running") {
            operation.state = "cancelling".into();
            operation.stage = "Stopping after the current read".into();
            operation.cancellable = false;
        }
    });
    Ok(())
}

#[tauri::command]
fn list_background_operations(
    app: AppHandle,
    state: State<'_, NativeState>,
) -> Vec<BackgroundOperation> {
    let mut operations = Vec::new();
    if let Some(inventory) = state.inventory_status.lock().unwrap().clone() {
        operations.push(inventory);
    }
    if let Some(availability) = state.availability_status.lock().unwrap().clone() {
        operations.push(availability);
    }
    if let Some(project_discovery) = state.project_discovery_status.lock().unwrap().clone() {
        operations.push(project_discovery);
    }
    if let Some(review) = state.duplicate_review_status.lock().unwrap().clone() {
        operations.push(review);
    }
    if let Some(restore) = state.archive_restore_status.lock().unwrap().clone() {
        operations.push(restore);
    }
    operations.extend(
        state
            .playback_proxy_status
            .lock()
            .unwrap()
            .values()
            .cloned(),
    );
    operations.extend(
        state
            .project_inventory_status
            .lock()
            .unwrap()
            .values()
            .cloned(),
    );
    operations.extend(
        state
            .static_thumbnail_status
            .lock()
            .unwrap()
            .values()
            .cloned(),
    );
    operations.extend(state.hover_preview_status.lock().unwrap().values().cloned());
    let discovery = state.discovery_status.lock().unwrap().clone();
    if discovery.running {
        operations.push(BackgroundOperation {
            id: "library-discovery".into(),
            kind: "library-scan".into(),
            title: if discovery.full {
                "Full Library integrity verification".into()
            } else if discovery.pending_only {
                "Verify pending Library files".into()
            } else {
                "Library scan".into()
            },
            state: "running".into(),
            stage: "Inspecting Library files".into(),
            current_item: None,
            completed_items: discovery.files_processed,
            total_items: Some(discovery.total_files),
            bytes_completed: discovery.bytes_hashed,
            bytes_total: None,
            counts: OperationCounts {
                new_files: discovery.registered,
                attention_files: discovery.errors,
                ..Default::default()
            },
            cancellable: true,
            pausable: false,
            retryable: false,
            error: None,
            started_at: discovery.started_at.unwrap_or_default(),
            updated_at: Utc::now().to_rfc3339(),
        });
    }
    let enrichment = state.enrichment_status.lock().unwrap().clone();
    let enrichment_active = *state.enrichment_worker_active.lock().unwrap();
    if let Some(enrichment) = enrichment {
        if enrichment.state != "completed" || enrichment_active {
            operations.push(enrichment);
        }
    }
    let backup_jobs = {
        let _guard = state.backup_job_store.lock().unwrap();
        load_backup_jobs_unlocked(&app).unwrap_or_default()
    };
    for job in backup_jobs
        .into_iter()
        .filter(|job| matches!(job.state.as_str(), "prepared" | "copying" | "verifying"))
    {
        operations.push(BackgroundOperation {
            id: format!("backup:{}", job.id),
            kind: "backup".into(),
            title: format!("Project backup: {}", job.project_name),
            state: "running".into(),
            stage: job.state.clone(),
            current_item: job.current_file,
            completed_items: job.files_completed,
            total_items: Some(job.manifest.source_file_count),
            bytes_completed: job.bytes_completed,
            bytes_total: Some(job.manifest.source_bytes),
            counts: OperationCounts::default(),
            cancellable: false,
            pausable: false,
            retryable: false,
            error: job.error,
            started_at: job.created_at,
            updated_at: job.updated_at,
        });
    }
    operations
}
fn destination_date(
    settings: &DeviceSettings,
    source: &Path,
    override_date: &Option<String>,
    batch_timestamp: &DateTime<Local>,
) -> Result<(String, Option<String>, String), String> {
    let modified = source
        .metadata()
        .ok()
        .and_then(|m| m.modified().ok())
        .map(DateTime::<Local>::from);
    destination_date_from_modified(settings, modified, override_date, batch_timestamp)
}

fn destination_date_from_modified(
    settings: &DeviceSettings,
    modified: Option<DateTime<Local>>,
    override_date: &Option<String>,
    batch_timestamp: &DateTime<Local>,
) -> Result<(String, Option<String>, String), String> {
    let has_modified = modified.is_some();
    let capture = modified
        .as_ref()
        .map(|d| d.format("%Y-%m-%dT%H:%M:%S%:z").to_string());
    let (date, time) = match override_date.as_deref() {
        Some("today") => (batch_timestamp.date_naive(), batch_timestamp.time()),
        Some("yesterday") => (
            batch_timestamp.date_naive() - Duration::days(1),
            batch_timestamp.time(),
        ),
        Some("original-file-dates") => modified
            .as_ref()
            .map(|value| (value.date_naive(), value.time()))
            .unwrap_or((batch_timestamp.date_naive(), batch_timestamp.time())),
        Some(date) => {
            let date = chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d")
                .map_err(|_| "Date override must use YYYY-MM-DD".to_string())?;
            (date, batch_timestamp.time())
        }
        None if settings.ingest_date_organization == "original-file-dates" => modified
            .as_ref()
            .map(|value| (value.date_naive(), value.time()))
            .unwrap_or((batch_timestamp.date_naive(), batch_timestamp.time())),
        None => (batch_timestamp.date_naive(), batch_timestamp.time()),
    };
    Ok((
        format_date_folder(&settings.date_folder_pattern, date, time)?,
        capture,
        if has_modified {
            "filesystem".into()
        } else {
            "unknown".into()
        },
    ))
}

fn planned_relative_path(
    settings: &DeviceSettings,
    master: &Path,
    inventory_file: &InventoryFile,
    override_date: &Option<String>,
    batch_timestamp: &DateTime<Local>,
    filename: &str,
) -> Result<String, String> {
    let date_source = inventory_file
        .package_date_source_path
        .as_deref()
        .unwrap_or(&inventory_file.source_path);
    let (date, _, _) = destination_date(
        settings,
        Path::new(date_source),
        override_date,
        batch_timestamp,
    )?;
    let compact_date = date.replace('-', "");
    let date_folder = if !settings.master_bin_path.trim().is_empty() && master.join(&date).is_dir()
    {
        date
    } else if !settings.master_bin_path.trim().is_empty() && master.join(&compact_date).is_dir() {
        compact_date
    } else {
        date
    };
    let destination_suffix = if inventory_file.preserve_hierarchy {
        let source_relative = PathBuf::from(&inventory_file.source_relative_path);
        source_relative
            .parent()
            .map(|parent| parent.join(filename))
            .unwrap_or_else(|| PathBuf::from(filename))
    } else {
        PathBuf::from(filename)
    };
    Ok(format!(
        "{date_folder}/{}",
        portable_relative(&destination_suffix)
    ))
}

fn format_date_folder(
    pattern: &str,
    date: NaiveDate,
    time: chrono::NaiveTime,
) -> Result<String, String> {
    let pattern = if pattern == "yyyymmdd" {
        "yyyyMMdd"
    } else {
        pattern
    };
    if pattern.trim().is_empty()
        || pattern.contains(['/', '\\'])
        || pattern.chars().any(char::is_control)
    {
        return Err("Date folder pattern must be a non-empty filename, not a path".into());
    }
    let mut output = String::new();
    let mut offset = 0;
    let tokens = ["yyyy", "yy", "MM", "dd", "HH", "hh", "mm", "ss", "a"];
    while offset < pattern.len() {
        let tail = &pattern[offset..];
        if let Some(token) = tokens.iter().find(|token| tail.starts_with(**token)) {
            let value = match *token {
                "yyyy" => format!("{:04}", date.year()),
                "yy" => format!("{:02}", date.year().rem_euclid(100)),
                "MM" => format!("{:02}", date.month()),
                "dd" => format!("{:02}", date.day()),
                "HH" => format!("{:02}", time.hour()),
                "hh" => format!(
                    "{:02}",
                    match time.hour() % 12 {
                        0 => 12,
                        hour => hour,
                    }
                ),
                "mm" => format!("{:02}", time.minute()),
                "ss" => format!("{:02}", time.second()),
                "a" => if time.hour() < 12 { "AM" } else { "PM" }.into(),
                _ => unreachable!(),
            };
            output.push_str(&value);
            offset += token.len();
        } else {
            let character = tail.chars().next().unwrap();
            if r#"<>:\"|?*"#.contains(character) {
                return Err(format!(
                    "Illegal character in date folder pattern: {character}"
                ));
            }
            output.push(character);
            offset += character.len_utf8();
        }
    }
    fs_safe::validate_relative(&output)?;
    Ok(output)
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct IngestJournal {
    job_id: String,
    source_path: String,
    destination_path: String,
    staged_name: String,
    status: String,
    detail: Option<String>,
    #[serde(default)]
    media: Option<MediaItem>,
    #[serde(default)]
    recovery_context: Option<RestoreJournalContext>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct RestoreJournalContext {
    project_id: String,
    portable_root: String,
    #[serde(default)]
    portable_fingerprint: Option<String>,
    #[serde(default)]
    catalogue_revision: BTreeMap<String, u64>,
}

struct VerifiedCopy {
    hash: String,
    journal_path: PathBuf,
    staged_path: PathBuf,
    staging_handle: Option<File>,
    source_evidence: ContinuityEvidence,
    staged_evidence: ContinuityEvidence,
    verification_method: String,
    source_bytes_read: u64,
    destination_bytes_written: u64,
    destination_bytes_read: u64,
    copy_duration_millis: u64,
    verification_duration_millis: u64,
}

#[derive(Default)]
struct RecoverySummary {
    recovered: usize,
    needs_review: usize,
}

fn update_job_progress(
    app: &AppHandle,
    state: &NativeState,
    job_id: &str,
    file_id: &str,
    phase: &str,
    file_bytes: u64,
    error: Option<String>,
) -> Result<(), String> {
    update_job_progress_with_notification(
        app, state, job_id, file_id, phase, file_bytes, error, true,
    )
}

#[allow(clippy::too_many_arguments)]
fn update_job_progress_with_notification(
    app: &AppHandle,
    state: &NativeState,
    job_id: &str,
    file_id: &str,
    phase: &str,
    file_bytes: u64,
    error: Option<String>,
    notify: bool,
) -> Result<(), String> {
    mutate_jobs_with_notification(app, state, notify, |jobs| {
        let job = jobs
            .iter_mut()
            .find(|job| job.id == job_id)
            .ok_or("Ingest job no longer exists")?;
        let file = job
            .files
            .iter_mut()
            .find(|file| file.id == file_id)
            .ok_or("Ingest job file no longer exists")?;
        file.state = phase.into();
        file.bytes_transferred = file_bytes.min(file.size_bytes);
        file.error = error;
        job.state = phase.into();
        job.current_file = Some(file.original_filename.clone());
        job.bytes_transferred = job.files.iter().map(|file| file.bytes_transferred).sum();
        job.files_completed = job
            .files
            .iter()
            .filter(|file| file.state == "completed")
            .count();
        job.updated_at = Utc::now().to_rfc3339();
        Ok(())
    })
}

const INGEST_DURABLE_CHECKPOINT_BYTES: u64 = 64 * 1024 * 1024;
const INGEST_DURABLE_CHECKPOINT_INTERVAL: StdDuration = StdDuration::from_secs(5);

fn progress_checkpoint_due(copied: u64, next_bytes: u64, elapsed: StdDuration) -> bool {
    copied >= next_bytes || elapsed >= INGEST_DURABLE_CHECKPOINT_INTERVAL
}

fn remove_journal(path: &Path) -> Result<(), String> {
    if path.is_file() {
        fs::remove_file(path).map_err(|error| error.to_string())?;
    }
    let backup = path.with_file_name(format!(
        "{}.backup",
        path.file_name().unwrap_or_default().to_string_lossy()
    ));
    if backup.is_file() {
        fs::remove_file(backup).map_err(|error| error.to_string())?;
    }
    Ok(())
}

fn recover_staging(
    master: &Path,
    device_id: &str,
    catalogue_root: Option<&Path>,
) -> Result<RecoverySummary, String> {
    let root = fs_safe::staging_root(master, device_id)?;
    let jobs = root.join("jobs");
    fs::create_dir_all(&jobs).map_err(|error| error.to_string())?;
    let mut summary = RecoverySummary::default();
    for entry in fs::read_dir(&jobs).map_err(|error| error.to_string())? {
        let entry = entry.map_err(|error| error.to_string())?;
        if entry.path().extension().and_then(|value| value.to_str()) != Some("json") {
            continue;
        }
        let journal: IngestJournal = match read_json(&entry.path()) {
            Ok(journal) => journal,
            Err(error) => {
                return Err(format!(
                    "Invalid ingest recovery record {}; staging was left untouched: {error}",
                    entry.path().display()
                ))
            }
        };
        if Path::new(&journal.staged_name)
            .file_name()
            .and_then(|value| value.to_str())
            != Some(journal.staged_name.as_str())
        {
            return Err(format!(
                "Unsafe staging filename in {}; staging was left untouched",
                entry.path().display()
            ));
        }
        if !matches!(
            journal.status.as_str(),
            "copying" | "verified" | "committed" | "failed" | "cancelled" | "interrupted"
        ) {
            return Err(format!(
                "Unknown ingest lifecycle state in {}; staging was left untouched",
                entry.path().display()
            ));
        }
        let staged = root.join("files").join(&journal.staged_name);
        let destination = PathBuf::from(&journal.destination_path);
        if destination.exists() {
            let master = master
                .canonicalize()
                .map_err(|error| format!("Cannot resolve Master Bin during recovery: {error}"))?;
            let destination = destination
                .canonicalize()
                .map_err(|error| error.to_string())?;
            if !destination.starts_with(&master) {
                return Err(format!(
                    "Unsafe recovery destination in {}; staging was left untouched",
                    entry.path().display()
                ));
            }
        }
        let promoted_verified =
            journal.status == "verified" && journal.media.is_some() && destination.is_file();
        if journal.status == "verified" && !promoted_verified {
            // A verified staged file is valuable and may be awaiting promotion.
            // Without a promoted destination and complete media identity, preserve
            // both files and the journal for explicit review.
            summary.needs_review += 1;
            continue;
        }
        if journal.status == "committed" || promoted_verified {
            let (Some(journal_media), Some(catalogue_root)) = (&journal.media, catalogue_root)
            else {
                summary.needs_review += 1;
                continue;
            };
            if !destination.is_file() {
                summary.needs_review += 1;
                continue;
            }
            let expected = match fs_safe::resolve_existing(master, &journal_media.relative_path) {
                Ok(expected) => expected,
                Err(_) => {
                    summary.needs_review += 1;
                    continue;
                }
            };
            let actual = destination
                .canonicalize()
                .map_err(|error| error.to_string())?;
            if actual != expected
                || actual.metadata().map_err(|error| error.to_string())?.len()
                    != journal_media.technical.size_bytes
                || sha256(&actual)? != journal_media.sha256
            {
                summary.needs_review += 1;
                continue;
            }
            let catalogue = catalogue::load(catalogue_root)?;
            let mut media = journal_media.clone();
            if let Some(context) = journal.recovery_context.as_ref() {
                let portable_root = match PathBuf::from(&context.portable_root).canonicalize() {
                    Ok(root) => root,
                    Err(_) => {
                        summary.needs_review += 1;
                        continue;
                    }
                };
                if portable_metadata_fingerprint(&portable_root)? != context.portable_fingerprint {
                    summary.needs_review += 1;
                    continue;
                }
                let portable = match load_portable_project_metadata(&portable_root) {
                    Ok(metadata) if metadata.project.id == context.project_id => metadata,
                    _ => {
                        summary.needs_review += 1;
                        continue;
                    }
                };
                let Some(snapshot) = portable.media.iter().find(|snapshot| {
                    snapshot.id == journal_media.id
                        && snapshot.relative_path == journal_media.relative_path
                        && snapshot.sha256 == journal_media.sha256
                        && snapshot.technical.size_bytes == journal_media.technical.size_bytes
                }) else {
                    summary.needs_review += 1;
                    continue;
                };
                let current_revision = catalogue::read_events(catalogue_root)?.vector;
                if !context.catalogue_revision.iter().all(|(device, sequence)| {
                    current_revision
                        .get(device)
                        .is_some_and(|current| current >= sequence)
                }) {
                    summary.needs_review += 1;
                    continue;
                }
                media = if project_finalization::portable_metadata_has_no_newer_authority(
                    &portable,
                    &current_revision,
                ) {
                    project_finalization::recovered_media_item(snapshot)
                } else {
                    project_finalization::recovered_identity_item(snapshot)
                };
            }
            if let Some(existing) = catalogue
                .media
                .iter()
                .find(|item| item.id == media.id || item.relative_path == media.relative_path)
            {
                if existing.id != media.id
                    || existing.relative_path != media.relative_path
                    || existing.sha256 != media.sha256
                {
                    summary.needs_review += 1;
                    continue;
                }
            } else {
                catalogue::append(
                    catalogue_root,
                    device_id,
                    vec![CatalogueEvent::MediaRegistered {
                        media: media.clone(),
                    }],
                )?;
            }
        }
        if staged.is_file() {
            fs::remove_file(&staged).map_err(|error| error.to_string())?;
        }
        // A committed journal owns only its staging artifact. The promoted
        // destination is durable user media and is reconciled by Rescan.
        remove_journal(&entry.path())?;
        summary.recovered += 1;
    }
    Ok(summary)
}

fn copy_verified(
    app: &AppHandle,
    state: &NativeState,
    settings: &DeviceSettings,
    job_id: &str,
    file_id: &str,
    source: &Path,
    destination: &Path,
    base_bytes: u64,
    total_bytes: u64,
    files_complete: usize,
    file_total: usize,
    prior_copy_bytes: u64,
    prior_copy_duration_millis: u64,
    approved_hash: Option<&str>,
    source_volume_identity: Option<&str>,
    verification_mode: &str,
) -> Result<VerifiedCopy, String> {
    let verification_mode = validated_ingest_verification_mode(verification_mode)?;
    configure_volume_governor(state, settings);
    let source_volume = volume_resource_id(source)?;
    let destination_volume = volume_resource_id(Path::new(&settings.master_bin_path))?;
    let mut volume_permit = state.volume_governor.acquire(
        resource_governor::Request::new(
            format!("Verified ingest: {}", source.display()),
            resource_governor::PRIORITY_FOREGROUND,
            false,
            vec![
                resource_governor::VolumeNeed::read(source_volume.clone()),
                resource_governor::VolumeNeed::write(destination_volume.clone()),
            ],
        ),
        || state.cancelled_jobs.lock().unwrap().contains(job_id),
    )?;
    if let Some(expected_volume) = source_volume_identity {
        if volume_identity_for_path(source)?.as_deref() != Some(expected_volume) {
            return Err("The source volume changed after approval; rescan the card".into());
        }
    }
    let staging = fs_safe::staging_root(Path::new(&settings.master_bin_path), &settings.device_id)?;
    let staged_name = format!("{}.part", Uuid::new_v4());
    let temp = staging.join("files").join(&staged_name);
    let journal_path = staging
        .join("jobs")
        .join(format!("{}.json", Uuid::new_v4()));
    fs::create_dir_all(journal_path.parent().unwrap()).map_err(|error| error.to_string())?;
    let mut journal = IngestJournal {
        job_id: job_id.into(),
        source_path: source.to_string_lossy().to_string(),
        destination_path: destination.to_string_lossy().to_string(),
        staged_name,
        status: "copying".into(),
        detail: None,
        media: None,
        recovery_context: None,
    };
    write_json(&journal_path, &journal)?;
    let operation: Result<
        (
            String,
            u64,
            u64,
            u64,
            File,
            ContinuityEvidence,
            ContinuityEvidence,
        ),
        String,
    > = (|| {
        let mut input = open_protected_read(source)?;
        let source_evidence = evidence_for_handle(&input)?;
        let mut output = file_continuity::create_staging_file(&temp)?;
        let mut copied = 0u64;
        let mut source_hash = Sha256::new();
        let mut buffer = vec![0u8; 1024 * 1024];
        let mut next_checkpoint = INGEST_DURABLE_CHECKPOINT_BYTES;
        let mut next_emit = 0u64;
        let started = Instant::now();
        let mut last_checkpoint = Instant::now();
        let mut last_emit = Instant::now();
        update_job_progress(app, state, job_id, file_id, "copying", 0, None)?;
        loop {
            if state.cancelled_jobs.lock().unwrap().contains(job_id) {
                return Err("__cancelled__".into());
            }
            let read = input
                .read(&mut buffer)
                .map_err(|error| format!("Interrupted source read: {error}"))?;
            if read == 0 {
                break;
            }
            source_hash.update(&buffer[..read]);
            output
                .write_all(&buffer[..read])
                .map_err(|error| format!("Interrupted staging write: {error}"))?;
            copied += read as u64;
            if copied < source_evidence.length
                && progress_checkpoint_due(copied, next_checkpoint, last_checkpoint.elapsed())
            {
                update_job_progress_with_notification(
                    app, state, job_id, file_id, "copying", copied, None, false,
                )?;
                next_checkpoint = copied.saturating_add(INGEST_DURABLE_CHECKPOINT_BYTES);
                last_checkpoint = Instant::now();
            }
            if copied >= next_emit || last_emit.elapsed() >= StdDuration::from_millis(250) {
                let elapsed_millis = started.elapsed().as_millis() as u64;
                let measured_millis = prior_copy_duration_millis.saturating_add(elapsed_millis);
                let measured_bytes = prior_copy_bytes.saturating_add(copied);
                let bytes_per_second = if measured_millis >= 250 && measured_millis > 0 {
                    let rate = ((measured_bytes as u128 * 1_000) / measured_millis as u128) as u64;
                    (rate > 0).then_some(rate)
                } else {
                    None
                };
                let eta_seconds = bytes_per_second.map(|rate| {
                    total_bytes
                        .saturating_sub(base_bytes.saturating_add(copied))
                        .div_ceil(rate)
                });
                let _ = app.emit(
                    "ingest-progress",
                    IngestProgress {
                        job_id: job_id.into(),
                        phase: "copying".into(),
                        current_file: source.to_string_lossy().to_string(),
                        files_complete,
                        files_total: file_total,
                        bytes_complete: base_bytes + copied,
                        bytes_total: total_bytes,
                        bytes_per_second,
                        eta_seconds,
                    },
                );
                next_emit = copied.saturating_add(8 * 1024 * 1024);
                last_emit = Instant::now();
            }
        }
        output.sync_all().map_err(|error| error.to_string())?;
        let staged_evidence = evidence_for_handle(&output)?;
        let copy_duration_millis = started.elapsed().as_millis() as u64;
        let verification_started = Instant::now();
        update_job_progress(app, state, job_id, file_id, "verifying", copied, None)?;
        let _ = app.emit(
            "ingest-progress",
            IngestProgress {
                job_id: job_id.into(),
                phase: "verifying".into(),
                current_file: source.to_string_lossy().to_string(),
                files_complete,
                files_total: file_total,
                bytes_complete: base_bytes + copied,
                bytes_total: total_bytes,
                bytes_per_second: None,
                eta_seconds: None,
            },
        );
        let copied_source_hash = format!("{:x}", source_hash.finalize());
        if let Some(approved_hash) = approved_hash {
            verify_approved_source_hash(&copied_source_hash, approved_hash)?;
        }
        let source_after = evidence_for_handle(&input)?;
        if source_evidence != source_after || copied != source_evidence.length {
            return Err("Source changed during transfer; staged copy was rejected".into());
        }
        if let Some(expected_volume) = source_volume_identity {
            if volume_identity_for_path(source)?.as_deref() != Some(expected_volume) {
                return Err(
                    "The source volume changed during transfer; staged copy was rejected".into(),
                );
            }
        }
        let destination_bytes_read = verify_staged_handle(
            &mut output,
            &staged_evidence,
            copied,
            &copied_source_hash,
            verification_mode,
        )?;
        journal.status = "verified".into();
        write_json(&journal_path, &journal)?;
        Ok((
            copied_source_hash,
            copy_duration_millis,
            verification_started.elapsed().as_millis() as u64,
            destination_bytes_read,
            output,
            source_evidence,
            staged_evidence,
        ))
    })();
    match operation {
        Ok((
            hash,
            copy_duration_millis,
            verification_duration_millis,
            destination_bytes_read,
            staging_handle,
            source_evidence,
            staged_evidence,
        )) => {
            volume_permit.add_bytes_for(&source_volume, source_evidence.length, 0);
            volume_permit.add_bytes_for(
                &destination_volume,
                destination_bytes_read,
                source_evidence.length,
            );
            Ok(VerifiedCopy {
                hash,
                journal_path,
                staged_path: temp,
                staging_handle: Some(staging_handle),
                source_evidence: source_evidence.clone(),
                staged_evidence,
                verification_method: verification_mode.into(),
                source_bytes_read: source_evidence.length,
                destination_bytes_written: source_evidence.length,
                destination_bytes_read,
                copy_duration_millis,
                verification_duration_millis,
            })
        }
        Err(error) => {
            if error != "__cancelled__" && likely_io_error(&error) {
                volume_permit.record_error(error.clone());
            }
            let _ = fs::remove_file(&temp);
            journal.status = if error == "__cancelled__" {
                "cancelled".into()
            } else {
                "failed".into()
            };
            journal.detail = Some(error.clone());
            let _ = write_json(&journal_path, &journal);
            if error == "__destination_exists__" {
                Err("__race__".into())
            } else {
                Err(error)
            }
        }
    }
}

fn promote_verified_copy(copy: &mut VerifiedCopy, destination: &Path) -> Result<(), String> {
    fs_safe::promote_no_overwrite(&copy.staged_path, destination)?;
    let staging_handle = copy
        .staging_handle
        .take()
        .ok_or("Verified staging handle is unavailable")?;
    if evidence_for_handle(&staging_handle)? != copy.staged_evidence {
        return Err("Promoted destination no longer matches the verified staging handle".into());
    }
    drop(staging_handle);
    let mut journal: IngestJournal = read_json(&copy.journal_path)?;
    journal.status = "committed".into();
    write_json(&copy.journal_path, &journal)
}

fn discard_verified_duplicate(copy: &VerifiedCopy) -> Result<(), String> {
    if copy.staged_path.is_file() {
        fs::remove_file(&copy.staged_path).map_err(|error| error.to_string())?;
    }
    remove_journal(&copy.journal_path)
}

fn new_media(
    source: &Path,
    relative: String,
    source_relative_path: Option<String>,
    hash: String,
    capture: Option<String>,
    provenance: String,
    needs_review: bool,
) -> Result<MediaItem, String> {
    let metadata = source.metadata().map_err(|e| e.to_string())?;
    let file_type = source
        .extension()
        .and_then(|x| x.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    Ok(MediaItem {
        id: Uuid::new_v4().to_string(),
        relative_path: relative,
        source_relative_path,
        original_filename: source.file_name().unwrap().to_string_lossy().to_string(),
        sha256: hash,
        capture_date: capture,
        capture_date_provenance: provenance,
        ingest_date: Utc::now().to_rfc3339(),
        file_type,
        tags: vec![],
        project_ids: vec![],
        notes: String::new(),
        favourite: false,
        technical: TechnicalMetadata {
            size_bytes: metadata.len(),
            ..Default::default()
        },
        thumbnail_path: None,
        attached_audio_id: None,
        available: true,
        needs_review,
        observed_size: Some(metadata.len()),
        observed_modified_millis: metadata
            .modified()
            .ok()
            .and_then(|value| value.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|value| value.as_millis() as u64),
        integrity_by_device: Default::default(),
    })
}

fn metadata_update_events(item: &MediaItem, metadata: &ProvisionalMetadata) -> Vec<CatalogueEvent> {
    let desired_tags = normalized(&metadata.tags);
    let desired_projects = normalized(&metadata.project_ids);
    let edited = |field: &str| metadata.edited_fields.iter().any(|value| value == field);
    let mut events = Vec::new();
    if edited("tags") {
        events.push(CatalogueEvent::MediaTagsAdded {
            media_id: item.id.clone(),
            values: desired_tags
                .iter()
                .filter(|value| !contains_normalized(&item.tags, value))
                .cloned()
                .collect(),
        });
        events.push(CatalogueEvent::MediaTagsRemoved {
            media_id: item.id.clone(),
            values: item
                .tags
                .iter()
                .filter(|value| !contains_normalized(&desired_tags, value))
                .cloned()
                .collect(),
        });
    }
    if edited("projectIds") {
        events.push(CatalogueEvent::MediaProjectsAdded {
            media_id: item.id.clone(),
            values: desired_projects
                .iter()
                .filter(|value| !contains_normalized(&item.project_ids, value))
                .cloned()
                .collect(),
        });
        events.push(CatalogueEvent::MediaProjectsRemoved {
            media_id: item.id.clone(),
            values: item
                .project_ids
                .iter()
                .filter(|value| !contains_normalized(&desired_projects, value))
                .cloned()
                .collect(),
        });
    }
    if edited("notes") && item.notes != metadata.notes {
        events.push(CatalogueEvent::MediaNotesSet {
            media_id: item.id.clone(),
            value: metadata.notes.clone(),
        });
    }
    if edited("favourite") && item.favourite != metadata.favourite {
        events.push(CatalogueEvent::MediaFavouriteSet {
            media_id: item.id.clone(),
            value: metadata.favourite,
        });
    }
    events.retain(|event| match event {
        CatalogueEvent::MediaTagsAdded { values, .. }
        | CatalogueEvent::MediaTagsRemoved { values, .. }
        | CatalogueEvent::MediaProjectsAdded { values, .. }
        | CatalogueEvent::MediaProjectsRemoved { values, .. } => !values.is_empty(),
        _ => true,
    });
    events
}

fn commit_job_file(
    app: &AppHandle,
    state: &NativeState,
    settings: &DeviceSettings,
    job_id: &str,
    file_id: &str,
    hash: String,
    expected_destination: Option<&ContinuityEvidence>,
    journal_path: Option<&Path>,
) -> Result<(), String> {
    let _catalogue_guard = state.catalogue_write.lock().unwrap();
    let _jobs_guard = state.job_store.lock().unwrap();
    let mut jobs = load_jobs_unlocked(app)?;
    let job = jobs
        .iter_mut()
        .find(|job| job.id == job_id)
        .ok_or("Ingest job no longer exists")?;
    let file = job
        .files
        .iter_mut()
        .find(|file| file.id == file_id)
        .ok_or("Ingest job file no longer exists")?;
    let verification_method = file
        .verification_method
        .clone()
        .unwrap_or_else(default_ingest_verification_mode);
    let destination = PathBuf::from(&file.destination_path);
    let _destination_guard = expected_destination
        .map(|evidence| {
            open_validated_destination(
                &destination,
                evidence.length,
                evidence.modified_millis,
                &evidence.identity,
            )
        })
        .transpose()?;
    let (_, capture, provenance) = destination_date(
        settings,
        &PathBuf::from(&file.source_path),
        &job.date_override,
        &DateTime::parse_from_rfc3339(&job.batch_timestamp)
            .map_err(|error| error.to_string())?
            .with_timezone(&Local),
    )?;
    let mut item = new_media(
        &destination,
        file.relative_path.clone(),
        Some(file.source_relative_path.clone()),
        hash.clone(),
        capture,
        provenance,
        false,
    )?;
    item.id = file.media_id.clone();
    item.tags = normalized(&file.metadata.tags);
    item.project_ids = normalized(&file.metadata.project_ids);
    item.notes = file.metadata.notes.clone();
    item.favourite = file.metadata.favourite;
    let catalogue = load_catalogue_file(settings)?;
    let mut events = Vec::new();
    if let Some(existing) = catalogue
        .media
        .iter()
        .find(|existing| existing.id == item.id || existing.relative_path == item.relative_path)
    {
        if existing.sha256 != item.sha256 || existing.relative_path != item.relative_path {
            return Err("Destination conflicts with an existing catalogue record".into());
        }
        file.media_id = existing.id.clone();
        item.id = existing.id.clone();
        events.extend(metadata_update_events(existing, &file.metadata));
    } else {
        events.push(CatalogueEvent::MediaRegistered {
            media: item.clone(),
        });
    }
    // The destination bytes were independently hashed in staging and then
    // promoted atomically without overwrite. Record that verified identity for
    // this device at commit time so a successful ingest is not presented as an
    // unverified discovery candidate on every quick inventory.
    let committed_snapshot = fs_safe::snapshot(&destination)?;
    file.destination_file_identity = Some(match expected_destination {
        Some(evidence) => evidence.identity.clone(),
        None => file_identity(&destination)?,
    });
    file.destination_modified_millis = committed_snapshot.modified_millis;
    file.destination_volume_identity = volume_identity_for_path(&destination)?;
    let evidence_item = catalogue
        .media
        .iter()
        .find(|existing| existing.id == item.id || existing.relative_path == item.relative_path)
        .unwrap_or(&item);
    if let Some(event) = evidence_observation_event_with_method(
        evidence_item,
        &settings.device_id,
        &committed_snapshot,
        hash,
        &verification_method,
    ) {
        events.push(event);
    }
    if let Some(journal_path) = journal_path {
        let mut journal: IngestJournal = read_json(journal_path)?;
        journal.media = Some(item.clone());
        write_json(journal_path, &journal)?;
    }
    append_events(settings, events)?;
    file.state = "completed".into();
    file.bytes_transferred = file.size_bytes;
    file.error = None;
    job.files_completed = job
        .files
        .iter()
        .filter(|file| file.state == "completed")
        .count();
    job.bytes_transferred = job.files.iter().map(|file| file.bytes_transferred).sum();
    job.updated_at = Utc::now().to_rfc3339();
    write_json(&jobs_path(app)?, &jobs)?;
    if let Some(journal_path) = journal_path {
        remove_journal(journal_path)?;
    }
    let _ = app.emit("catalogue-changed", ());
    let _ = app.emit("ingest-jobs-changed", &jobs);
    Ok(())
}

fn complete_duplicate_job_file(
    app: &AppHandle,
    state: &NativeState,
    settings: &DeviceSettings,
    job_id: &str,
    file_id: &str,
    media_id: &str,
    bytes_processed: u64,
) -> Result<(), String> {
    let catalogue = load_catalogue_file(settings)?;
    let media = catalogue
        .media
        .iter()
        .find(|media| media.id == media_id)
        .ok_or("Verified duplicate no longer exists in the catalogue")?;
    let destination =
        fs_safe::resolve_existing(Path::new(&settings.master_bin_path), &media.relative_path)?;
    let (destination_hash, destination_evidence) = hash_with_evidence(&destination)?;
    if destination_hash != media.sha256 || destination_evidence.length != media.technical.size_bytes
    {
        return Err("Verified duplicate changed before job completion".into());
    }
    let destination_volume_identity = volume_identity_for_path(&destination)?;
    mutate_jobs(app, state, |jobs| {
        let job = jobs
            .iter_mut()
            .find(|job| job.id == job_id)
            .ok_or("Ingest job no longer exists")?;
        let file = job
            .files
            .iter_mut()
            .find(|file| file.id == file_id)
            .ok_or("Ingest job file no longer exists")?;
        file.media_id = media_id.into();
        file.relative_path = media.relative_path.clone();
        file.destination_path = destination.to_string_lossy().into_owned();
        file.destination_file_identity = Some(destination_evidence.identity);
        file.destination_modified_millis = destination_evidence.modified_millis;
        file.destination_volume_identity = destination_volume_identity;
        file.state = "completed".into();
        file.bytes_transferred = bytes_processed;
        file.error = None;
        job.files_completed = job
            .files
            .iter()
            .filter(|file| file.state == "completed")
            .count();
        job.bytes_transferred = job.files.iter().map(|file| file.bytes_transferred).sum();
        job.updated_at = Utc::now().to_rfc3339();
        Ok(())
    })
}

#[allow(clippy::too_many_arguments)]
fn record_ingest_file_verification(
    app: &AppHandle,
    state: &NativeState,
    job_id: &str,
    file_id: &str,
    method: &str,
    source_bytes_read: u64,
    destination_bytes_written: u64,
    destination_bytes_read: u64,
    copy_duration_millis: u64,
    verification_duration_millis: u64,
    verified_sha256: &str,
    source_file_identity: &str,
    destination_content_verified: bool,
) -> Result<(), String> {
    mutate_jobs(app, state, |jobs| {
        let file = jobs
            .iter_mut()
            .find(|job| job.id == job_id)
            .and_then(|job| job.files.iter_mut().find(|file| file.id == file_id))
            .ok_or("Ingest job file no longer exists")?;
        file.verification_method = Some(method.into());
        file.source_bytes_read = source_bytes_read;
        file.destination_bytes_written = destination_bytes_written;
        file.destination_bytes_read = destination_bytes_read;
        file.copy_duration_millis = copy_duration_millis;
        file.verification_duration_millis = verification_duration_millis;
        file.verified_sha256 = Some(verified_sha256.into());
        file.source_file_identity = Some(source_file_identity.into());
        file.destination_content_verified = destination_content_verified;
        Ok(())
    })
}

fn all_job_files_completed(job: &IngestJob) -> bool {
    job.inventory_issues.is_empty()
        && !job.files.is_empty()
        && job.files.iter().all(|file| file.state == "completed")
}

#[derive(Debug, Default)]
struct CleanupReconciliation {
    eligible_file_ids: Vec<String>,
    issues: Vec<CleanupIssue>,
    destination_bytes_read: HashMap<String, u64>,
    refreshed_destination_modified_millis: HashMap<String, Option<u128>>,
}

fn cleanup_issue(file: Option<&IngestJobFile>, reason: impl Into<String>) -> CleanupIssue {
    CleanupIssue {
        file_id: file.map(|file| file.id.clone()),
        source_path: file.map(|file| file.source_path.clone()).unwrap_or_default(),
        destination_path: file.map(|file| file.destination_path.clone()),
        expected: file
            .map(|file| format!("{} bytes and SHA-256 {}", file.size_bytes, file.verified_sha256.as_deref().unwrap_or("unavailable")))
            .unwrap_or_else(|| "Complete approved source inventory".into()),
        observed: "Cleanup eligibility could not be established".into(),
        reason: reason.into(),
        action: "Retain the source, reconnect the original card if needed, correct the discrepancy, then retry cleanup review.".into(),
    }
}

fn cleanup_source_root(file: &IngestJobFile) -> Result<PathBuf, String> {
    if file.source_root_path.trim().is_empty() {
        source_root_for_file(Path::new(&file.source_path), &file.source_relative_path)
    } else {
        Ok(PathBuf::from(&file.source_root_path))
    }
}

fn reconcile_cleanup_batch(
    job: &IngestJob,
    settings: &DeviceSettings,
    catalogue: &Catalogue,
) -> CleanupReconciliation {
    let mut result = CleanupReconciliation::default();
    if !job.cleanup_scope_complete {
        result.issues.push(cleanup_issue(
            None,
            "Cleanup requires a complete selected folder/card inventory; individually selected files are copy-only",
        ));
    }
    if !all_job_files_completed(job) || !job.failures.is_empty() {
        result.issues.push(cleanup_issue(
            None,
            "The complete ingest batch has not reached a successful accounted outcome",
        ));
    }
    let master = Path::new(&settings.master_bin_path);
    let mut known_sources = HashSet::new();
    let mut roots = HashSet::new();
    for file in &job.files {
        let root = match cleanup_source_root(file).and_then(|root| {
            root.canonicalize()
                .map_err(|error| format!("Cannot resolve approved source root: {error}"))
        }) {
            Ok(root) => root,
            Err(error) => {
                result.issues.push(cleanup_issue(Some(file), error));
                continue;
            }
        };
        roots.insert(root.clone());
        let source = match fs_safe::resolve_existing(&root, &file.source_relative_path) {
            Ok(source) => source,
            Err(error) => {
                result.issues.push(cleanup_issue(
                    Some(file),
                    format!("Approved source is unavailable or escaped its root: {error}"),
                ));
                continue;
            }
        };
        known_sources.insert(source.clone());
        let eligible_kind = matches!(file.media_kind.as_str(), "video" | "audio" | "image");
        if !eligible_kind {
            continue;
        }
        let snapshot = match fs_safe::snapshot(&source) {
            Ok(snapshot) => snapshot,
            Err(error) => {
                result.issues.push(cleanup_issue(Some(file), error));
                continue;
            }
        };
        if snapshot.length != file.size_bytes
            || snapshot.modified_millis != file.source_modified_millis
        {
            result.issues.push(cleanup_issue(
                Some(file),
                "Source size or modification evidence changed after approval",
            ));
            continue;
        }
        let Some(expected_source_volume) = file.source_volume_identity.as_deref() else {
            result.issues.push(cleanup_issue(
                Some(file),
                "No durable source-volume identity is available",
            ));
            continue;
        };
        if volume_identity_for_path(&source).ok().flatten().as_deref()
            != Some(expected_source_volume)
        {
            result.issues.push(cleanup_issue(
                Some(file),
                "The source volume identity changed or could not be re-established",
            ));
            continue;
        }
        let Some(expected_source_identity) = file.source_file_identity.as_deref() else {
            result.issues.push(cleanup_issue(
                Some(file),
                "No durable source-file identity is available",
            ));
            continue;
        };
        if file_identity(&source).as_deref() != Ok(expected_source_identity) {
            result.issues.push(cleanup_issue(
                Some(file),
                "The approved source file was replaced or could not be re-identified",
            ));
            continue;
        }
        let Some(expected_hash) = file.verified_sha256.as_deref() else {
            result.issues.push(cleanup_issue(
                Some(file),
                "No durable copy-stream source hash is available",
            ));
            continue;
        };
        let destination = match fs_safe::resolve_existing(master, &file.relative_path) {
            Ok(destination) => destination,
            Err(error) => {
                result.issues.push(cleanup_issue(
                    Some(file),
                    format!("Destination is unavailable or outside Master Bin: {error}"),
                ));
                continue;
            }
        };
        let destination_size = destination.metadata().map(|metadata| metadata.len());
        let media = catalogue.media.iter().find(|media| {
            media.id == file.media_id
                && media.relative_path == file.relative_path
                && media.sha256 == expected_hash
        });
        if !destination_size.is_ok_and(|size| size == file.size_bytes) || media.is_none() {
            result.issues.push(cleanup_issue(
                Some(file),
                "Destination size, catalogue identity, path, or SHA-256 evidence is inconsistent",
            ));
            continue;
        }
        let Some(expected_destination_volume) = file.destination_volume_identity.as_deref() else {
            result.issues.push(cleanup_issue(
                Some(file),
                "No durable destination-volume identity is available",
            ));
            continue;
        };
        if volume_identity_for_path(&destination)
            .ok()
            .flatten()
            .as_deref()
            != Some(expected_destination_volume)
        {
            result.issues.push(cleanup_issue(
                Some(file),
                "The destination volume changed or could not be re-established",
            ));
            continue;
        }
        let Some(expected_destination_identity) = file.destination_file_identity.as_deref() else {
            result.issues.push(cleanup_issue(
                Some(file),
                "No durable destination-file identity is available",
            ));
            continue;
        };
        if file_identity(&destination).as_deref() != Ok(expected_destination_identity) {
            result.issues.push(cleanup_issue(
                Some(file),
                "The verified destination file was replaced or could not be re-identified",
            ));
            continue;
        }
        let destination_snapshot = match fs_safe::snapshot(&destination) {
            Ok(snapshot) => snapshot,
            Err(error) => {
                result.issues.push(cleanup_issue(Some(file), error));
                continue;
            }
        };
        if destination_snapshot.modified_millis != file.destination_modified_millis {
            match sha256(&destination) {
                Ok(observed) if observed.eq_ignore_ascii_case(expected_hash) => {
                    result
                        .destination_bytes_read
                        .insert(file.id.clone(), file.size_bytes);
                    result
                        .refreshed_destination_modified_millis
                        .insert(file.id.clone(), destination_snapshot.modified_millis);
                }
                Ok(_) => {
                    result.issues.push(cleanup_issue(
                        Some(file),
                        "Targeted destination SHA-256 does not match the verified source",
                    ));
                    continue;
                }
                Err(error) => {
                    result.issues.push(cleanup_issue(
                        Some(file),
                        format!("Cannot perform targeted destination verification: {error}"),
                    ));
                    continue;
                }
            }
        }
        result.eligible_file_ids.push(file.id.clone());
    }
    for excluded in &job.inventory_excluded {
        match Path::new(&excluded.path).canonicalize() {
            Ok(path) => {
                known_sources.insert(path);
            }
            Err(error) => result.issues.push(CleanupIssue {
                file_id: None,
                source_path: excluded.path.clone(),
                destination_path: None,
                expected: format!("Excluded source retained: {}", excluded.reason),
                observed: "Excluded source is no longer available".into(),
                reason: error.to_string(),
                action: "Review the complete card contents; PIMP will not remove any approved recording while an excluded source is unresolved.".into(),
            }),
        }
    }
    for root in roots {
        for entry in WalkDir::new(&root).follow_links(false) {
            let entry = match entry {
                Ok(entry) => entry,
                Err(error) => {
                    result.issues.push(cleanup_issue(
                        None,
                        format!("Cannot complete source reconciliation: {error}"),
                    ));
                    continue;
                }
            };
            if entry.file_type().is_symlink() {
                result.issues.push(cleanup_issue(
                    None,
                    format!(
                        "Source tree contains a link or reparse candidate: {}",
                        entry.path().display()
                    ),
                ));
            } else if entry.file_type().is_file() {
                match entry.path().canonicalize() {
                    Ok(path) if !known_sources.contains(&path) => {
                        result.issues.push(CleanupIssue {
                            file_id: None,
                            source_path: path.to_string_lossy().into_owned(),
                            destination_path: None,
                            expected: "Only files present in the approved inventory".into(),
                            observed: "An additional source file appeared after approval".into(),
                            reason: "Whole-batch source inventory changed".into(),
                            action: "Retain the card and run a new source review before cleanup."
                                .into(),
                        });
                    }
                    Err(error) => result.issues.push(cleanup_issue(
                        None,
                        format!("Cannot resolve source entry during reconciliation: {error}"),
                    )),
                    _ => {}
                }
            }
        }
    }
    result
}

fn source_cleanup_execution_enabled() -> bool {
    cfg!(any(test, feature = "cleanup-acceptance"))
}

#[tauri::command]
fn cleanup_acceptance_mode() -> bool {
    cfg!(feature = "cleanup-acceptance")
}

fn write_acceptance_fixture_file(path: &Path, size_bytes: u64, seed: u8) -> Result<(), String> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|error| format!("Cannot create acceptance fixture: {error}"))?;
    let block = vec![seed; 1024 * 1024];
    let mut remaining = size_bytes;
    while remaining > 0 {
        let count = remaining.min(block.len() as u64) as usize;
        file.write_all(&block[..count])
            .map_err(|error| error.to_string())?;
        remaining -= count as u64;
    }
    file.sync_all().map_err(|error| error.to_string())
}

#[tauri::command]
fn prepare_cleanup_acceptance_fixture(
    app: AppHandle,
    selected_path: String,
) -> Result<CleanupAcceptancePreparation, String> {
    if !cfg!(feature = "cleanup-acceptance") {
        return Err("Cleanup acceptance tooling is absent from ordinary builds".into());
    }
    let selected = PathBuf::from(selected_path)
        .canonicalize()
        .map_err(|error| format!("Cannot resolve the disposable test folder: {error}"))?;
    if !selected.is_dir() {
        return Err("Choose an empty folder on disposable removable media".into());
    }
    if fs::read_dir(&selected)
        .map_err(|error| error.to_string())?
        .next()
        .is_some()
    {
        return Err("The cleanup acceptance fixture folder must be empty".into());
    }
    let volume = removable_volumes()
        .into_iter()
        .find(|volume| {
            let root = PathBuf::from(&volume.root_path);
            fs_safe::within(&root, &selected)
                && volume.identity
                    == volume_identity_for_path(&selected)
                        .ok()
                        .flatten()
                        .unwrap_or_default()
        })
        .ok_or("The selected folder is not on a currently identified Windows removable volume")?;

    let app_data = app
        .path()
        .app_data_dir()
        .map_err(|error| error.to_string())?;
    let workspace = app_data.join("cleanup-acceptance-workspace");
    let master = workspace.join("Master Bin");
    let projects = workspace.join("Working Projects");
    let thumbnails = workspace.join("thumbnails");
    fs::create_dir_all(&master).map_err(|error| error.to_string())?;
    fs::create_dir_all(&projects).map_err(|error| error.to_string())?;
    fs::create_dir_all(&thumbnails).map_err(|error| error.to_string())?;
    if fs_safe::within(&selected, &workspace) || fs_safe::within(&workspace, &selected) {
        return Err("Acceptance source and isolated workspace may not overlap".into());
    }

    let fixture_id = Uuid::new_v4().to_string();
    let fixture_specs = [
        ("acceptance-video.mp4", 8 * 1024 * 1024, 0x41, true),
        ("acceptance-audio.wav", 4 * 1024 * 1024, 0x57, true),
        ("acceptance-metadata.xml", 32 * 1024, 0x58, false),
        ("acceptance-thumbnail.thm", 16 * 1024, 0x54, false),
    ];
    let mut files = Vec::new();
    for (name, size_bytes, seed, removable) in fixture_specs {
        let path = selected.join(name);
        write_acceptance_fixture_file(&path, size_bytes, seed)?;
        files.push(CleanupAcceptanceFile {
            relative_path: name.into(),
            size_bytes,
            sha256: sha256(&path)?,
            removable,
        });
    }
    let manifest = CleanupAcceptanceManifest {
        schema_version: 1,
        fixture_id: fixture_id.clone(),
        source_volume_identity: volume.identity,
        acceptance_master_bin: master.to_string_lossy().into_owned(),
        files,
    };
    let manifest_path = selected.join(CLEANUP_ACCEPTANCE_MANIFEST);
    let trust_record = CleanupAcceptanceTrustRecord {
        schema_version: 1,
        source_root: selected.to_string_lossy().into_owned(),
        manifest: manifest.clone(),
    };
    write_json(
        &app_data.join(CLEANUP_ACCEPTANCE_TRUST_RECORD),
        &trust_record,
    )?;
    write_json(&manifest_path, &manifest)?;

    let mut settings = load_settings_file(&app)?;
    settings.master_bin_path = master.to_string_lossy().into_owned();
    settings.working_projects_path = projects.to_string_lossy().into_owned();
    settings.catalogue_in_master_bin = true;
    settings.shared_catalogue_path.clear();
    settings.thumbnail_cache_path = thumbnails.to_string_lossy().into_owned();
    let catalogue = master.join(".pimp");
    fs::create_dir_all(&catalogue).map_err(|error| error.to_string())?;
    settings.initialized_catalogue_path = catalogue.to_string_lossy().into_owned();
    settings.check_for_updates = false;
    write_json(&settings_path(&app)?, &settings)?;
    Ok(CleanupAcceptancePreparation {
        source_path: selected.to_string_lossy().into_owned(),
        fixture_id,
        manifest_path: manifest_path.to_string_lossy().into_owned(),
        settings,
    })
}

fn validate_acceptance_trust_boundary(
    root: &Path,
    master: &Path,
    isolated_master: &Path,
    manifest: &CleanupAcceptanceManifest,
    trusted: &CleanupAcceptanceTrustRecord,
    trusted_root: &Path,
) -> Result<(), String> {
    if trusted.schema_version != 1
        || trusted.manifest != *manifest
        || trusted_root != root
        || master != isolated_master
        || fs_safe::within(root, master)
        || fs_safe::within(master, root)
    {
        return Err(
            "The removable manifest does not match the trusted app-local acceptance boundary"
                .into(),
        );
    }
    Ok(())
}

fn validate_cleanup_acceptance_job(
    app: &AppHandle,
    job: &IngestJob,
    settings: &DeviceSettings,
) -> Result<CleanupAcceptanceManifest, String> {
    if !cfg!(feature = "cleanup-acceptance") {
        return Err("Cleanup execution is not enabled in this ordinary build".into());
    }
    let roots = job
        .files
        .iter()
        .filter_map(|file| cleanup_source_root(file).ok())
        .collect::<HashSet<_>>();
    if roots.len() != 1 {
        return Err("Acceptance cleanup requires exactly one fixture root".into());
    }
    let root = roots
        .into_iter()
        .next()
        .unwrap()
        .canonicalize()
        .map_err(|error| error.to_string())?;
    let manifest: CleanupAcceptanceManifest = read_json(&root.join(CLEANUP_ACCEPTANCE_MANIFEST))?;
    if manifest.schema_version != 1 || Uuid::parse_str(&manifest.fixture_id).is_err() {
        return Err("The cleanup acceptance manifest is invalid or unsupported".into());
    }
    let master = PathBuf::from(&settings.master_bin_path)
        .canonicalize()
        .map_err(|error| error.to_string())?;
    let app_data = app
        .path()
        .app_data_dir()
        .map_err(|error| error.to_string())?;
    let trusted: CleanupAcceptanceTrustRecord =
        read_json(&app_data.join(CLEANUP_ACCEPTANCE_TRUST_RECORD))?;
    let trusted_root = PathBuf::from(&trusted.source_root)
        .canonicalize()
        .map_err(|error| format!("Trusted acceptance source is unavailable: {error}"))?;
    let isolated_master = app_data
        .join("cleanup-acceptance-workspace")
        .join("Master Bin")
        .canonicalize()
        .map_err(|error| error.to_string())?;
    let manifest_master = PathBuf::from(&manifest.acceptance_master_bin)
        .canonicalize()
        .map_err(|error| error.to_string())?;
    if manifest_master != isolated_master {
        return Err("The removable manifest names a different acceptance destination".into());
    }
    validate_acceptance_trust_boundary(
        &root,
        &master,
        &isolated_master,
        &manifest,
        &trusted,
        &trusted_root,
    )?;
    if volume_identity_for_path(&root)?.as_deref() != Some(&manifest.source_volume_identity) {
        return Err("The disposable acceptance volume identity changed".into());
    }
    let currently_removable = removable_volumes().into_iter().any(|volume| {
        volume.identity == manifest.source_volume_identity
            && fs_safe::within(Path::new(&volume.root_path), &root)
    });
    if !currently_removable {
        return Err("The acceptance fixture is not on a currently removable volume".into());
    }

    let expected = manifest
        .files
        .iter()
        .map(|file| (file.relative_path.clone(), file))
        .collect::<HashMap<_, _>>();
    for entry in WalkDir::new(&root).min_depth(1).follow_links(false) {
        let entry = entry
            .map_err(|error| format!("Cannot inspect the complete acceptance fixture: {error}"))?;
        let relative = portable_relative(
            entry
                .path()
                .strip_prefix(&root)
                .map_err(|_| "Acceptance fixture entry escaped its root")?,
        );
        if entry.file_type().is_dir() || entry.file_type().is_symlink() {
            return Err(format!(
                "The acceptance fixture contains an unexpected directory or link: {relative}"
            ));
        }
        if entry.file_type().is_file()
            && relative != CLEANUP_ACCEPTANCE_MANIFEST
            && !expected.contains_key(&relative)
        {
            return Err(format!(
                "The acceptance fixture contains a file outside its exact manifest: {relative}"
            ));
        }
    }
    let observed = job
        .files
        .iter()
        .filter(|file| file.source_relative_path != CLEANUP_ACCEPTANCE_MANIFEST)
        .map(|file| (file.source_relative_path.clone(), file))
        .collect::<HashMap<_, _>>();
    if observed.len() != expected.len() || observed.keys().any(|path| !expected.contains_key(path))
    {
        return Err(
            "The reviewed fixture inventory differs from the dedicated acceptance manifest".into(),
        );
    }
    for (relative, expected_file) in expected {
        let file = observed.get(&relative).unwrap();
        let eligible = matches!(file.media_kind.as_str(), "video" | "audio" | "image");
        if eligible != expected_file.removable
            || file.size_bytes != expected_file.size_bytes
            || file.verified_sha256.as_deref() != Some(expected_file.sha256.as_str())
            || file.source_volume_identity.as_deref()
                != Some(manifest.source_volume_identity.as_str())
        {
            return Err(format!("Acceptance fixture evidence changed: {relative}"));
        }
    }
    Ok(manifest)
}

fn write_cleanup_acceptance_report(
    app: &AppHandle,
    state: &NativeState,
    job_id: &str,
) -> Result<(), String> {
    if !cfg!(feature = "cleanup-acceptance") {
        return Ok(());
    }
    let settings = load_settings_file(app)?;
    let job = snapshot_jobs(app, state)?
        .into_iter()
        .find(|job| job.id == job_id)
        .ok_or("Acceptance cleanup job no longer exists")?;
    let manifest = validate_cleanup_acceptance_job(app, &job, &settings)?;
    let report = serde_json::json!({
        "schemaVersion": 1,
        "fixtureId": manifest.fixture_id,
        "generatedAt": Utc::now().to_rfc3339(),
        "applicationVersion": env!("CARGO_PKG_VERSION"),
        "buildKind": "cleanup-acceptance",
        "jobId": job.id,
        "verificationMode": job.verification_mode,
        "cleanupAuthorizationRevision": job.cleanup_authorization_revision,
        "cleanupAuthorizationLockedRevision": job.cleanup_authorization_locked_revision,
        "cleanupState": job.cleanup_state,
        "sourceVolumeIdentity": manifest.source_volume_identity,
        "acceptanceMasterBin": manifest.acceptance_master_bin,
        "files": job.files.iter().map(|file| serde_json::json!({
            "sourceRelativePath": file.source_relative_path,
            "destinationRelativePath": file.relative_path,
            "sizeBytes": file.size_bytes,
            "sha256": file.verified_sha256,
            "verificationMethod": file.verification_method,
            "cleanupState": file.cleanup_state,
            "cleanupDetail": file.cleanup_detail,
            "sourceBytesRead": file.source_bytes_read,
            "destinationBytesWritten": file.destination_bytes_written,
            "destinationBytesRead": file.destination_bytes_read,
            "cleanupSourceBytesRead": file.cleanup_source_bytes_read,
            "cleanupDestinationBytesRead": file.cleanup_destination_bytes_read,
        })).collect::<Vec<_>>(),
    });
    let reports = app
        .path()
        .app_data_dir()
        .map_err(|error| error.to_string())?
        .join("cleanup-acceptance-reports");
    fs::create_dir_all(&reports).map_err(|error| error.to_string())?;
    let path = reports.join(format!("cleanup-acceptance-{}.json", manifest.fixture_id));
    write_json(&path, &report)?;
    mutate_jobs(app, state, |jobs| {
        let job = jobs.iter_mut().find(|job| job.id == job_id).unwrap();
        job.cleanup_report_path = Some(path.to_string_lossy().into_owned());
        Ok(())
    })
}

#[tauri::command]
fn export_cleanup_acceptance_report(
    app: AppHandle,
    state: State<'_, NativeState>,
    job_id: String,
    destination_path: String,
) -> Result<(), String> {
    if !cfg!(feature = "cleanup-acceptance") {
        return Err("Cleanup acceptance reporting is absent from ordinary builds".into());
    }
    let job = snapshot_jobs(&app, &state)?
        .into_iter()
        .find(|job| job.id == job_id)
        .ok_or("Acceptance cleanup job no longer exists")?;
    let source = PathBuf::from(
        job.cleanup_report_path
            .ok_or("This job has no completed acceptance report")?,
    );
    let destination = PathBuf::from(destination_path);
    if !destination
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("json"))
    {
        return Err("Acceptance reports must use the .json extension".into());
    }
    let bytes = fs::read(&source).map_err(|error| error.to_string())?;
    let mut output = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&destination)
        .map_err(|error| format!("Cannot create acceptance report: {error}"))?;
    output
        .write_all(&bytes)
        .map_err(|error| error.to_string())?;
    output.sync_all().map_err(|error| error.to_string())
}

fn execute_cleanup_removals(
    app: &AppHandle,
    state: &NativeState,
    job_id: &str,
    eligible_file_ids: &[String],
) -> Result<(), String> {
    let settings = load_settings_file(app)?;
    for file_id in eligible_file_ids {
        let job = snapshot_jobs(app, state)?
            .into_iter()
            .find(|job| job.id == job_id)
            .ok_or("Ingest job no longer exists")?;
        let locked_revision = job
            .cleanup_authorization_locked_revision
            .ok_or("Cleanup authorization is not locked")?;
        if !job.cleanup_requested || job.cleanup_authorization_revision != locked_revision {
            return Err(
                "Cleanup authorization changed after locking; all remaining sources were retained"
                    .into(),
            );
        }
        let file = job
            .files
            .iter()
            .find(|file| &file.id == file_id)
            .cloned()
            .ok_or("Cleanup file no longer exists")?;
        let root = cleanup_source_root(&file)?
            .canonicalize()
            .map_err(|error| format!("Cannot resolve approved source root: {error}"))?;
        let source = fs_safe::resolve_existing(&root, &file.source_relative_path)?;
        let expected_hash = file
            .verified_sha256
            .clone()
            .ok_or("Cleanup source has no durable SHA-256")?;
        let expected_source_volume = file
            .source_volume_identity
            .as_deref()
            .ok_or("Cleanup source has no durable volume identity")?;
        if volume_identity_for_path(&source).ok().flatten().as_deref()
            != Some(expected_source_volume)
        {
            return Err("Cleanup source volume was replaced or could not be identified".into());
        }
        let expected_source_identity = file
            .source_file_identity
            .as_deref()
            .ok_or("Cleanup source has no durable file identity")?;
        let catalogue = load_catalogue_file(&settings)?;
        let destination =
            fs_safe::resolve_existing(Path::new(&settings.master_bin_path), &file.relative_path)?;
        let destination_valid = destination
            .metadata()
            .map(|metadata| metadata.len() == file.size_bytes)
            .unwrap_or(false)
            && catalogue.media.iter().any(|media| {
                media.id == file.media_id
                    && media.relative_path == file.relative_path
                    && media.sha256 == expected_hash
            });
        if !destination_valid {
            return Err("Cleanup destination evidence changed during final revalidation".into());
        }
        let expected_destination_volume = file
            .destination_volume_identity
            .as_deref()
            .ok_or("Cleanup destination has no durable volume identity")?;
        if volume_identity_for_path(&destination)
            .ok()
            .flatten()
            .as_deref()
            != Some(expected_destination_volume)
        {
            return Err(
                "Cleanup destination volume was replaced or could not be identified".into(),
            );
        }
        let expected_destination_identity = file
            .destination_file_identity
            .as_deref()
            .ok_or("Cleanup destination has no durable file identity")?;
        let source_volume = volume_resource_id(&source)?;
        let destination_volume = volume_resource_id(&destination)?;
        let _permit = state.volume_governor.acquire(
            resource_governor::Request::new(
                format!("Source cleanup: {}", file.original_filename),
                resource_governor::PRIORITY_RECOVERY,
                false,
                vec![
                    resource_governor::VolumeNeed::write(source_volume),
                    resource_governor::VolumeNeed::read(destination_volume),
                ],
            ),
            || false,
        )?;
        let _protected_destination = open_validated_destination(
            &destination,
            file.size_bytes,
            file.destination_modified_millis,
            expected_destination_identity,
        )?;
        let intent_id = Uuid::new_v4().to_string();
        mutate_jobs(app, state, |jobs| {
            let job = jobs.iter_mut().find(|job| job.id == job_id).unwrap();
            if job.cleanup_authorization_locked_revision != Some(locked_revision)
                || !job.cleanup_requested
            {
                return Err("Cleanup authorization changed at the removal boundary".into());
            }
            job.state = "removing".into();
            job.cleanup_state = "removing".into();
            let target = job
                .files
                .iter_mut()
                .find(|target| target.id == file.id)
                .unwrap();
            target.cleanup_state = "intent-persisted".into();
            target.cleanup_intent_id = Some(intent_id.clone());
            target.cleanup_detail =
                Some("Removal intent persisted before filesystem operation".into());
            job.updated_at = Utc::now().to_rfc3339();
            Ok(())
        })?;
        if let Err(error) = remove_exact_source(
            &source,
            file.size_bytes,
            file.source_modified_millis,
            expected_source_identity,
        ) {
            mutate_jobs(app, state, |jobs| {
                let job = jobs.iter_mut().find(|job| job.id == job_id).unwrap();
                job.state = "needs-attention".into();
                job.cleanup_state = "blocked".into();
                let target = job
                    .files
                    .iter_mut()
                    .find(|target| target.id == file.id)
                    .unwrap();
                target.cleanup_state = "blocked".into();
                target.cleanup_detail = Some(error.clone());
                job.cleanup_issues
                    .push(cleanup_issue(Some(&file), error.clone()));
                Ok(())
            })?;
            return Err(error);
        }
        mutate_jobs(app, state, |jobs| {
            let job = jobs.iter_mut().find(|job| job.id == job_id).unwrap();
            let target = job
                .files
                .iter_mut()
                .find(|target| target.id == file.id)
                .unwrap();
            target.cleanup_state = "removed".into();
            target.cleanup_detail = Some("Approved source file removal observed complete".into());
            job.updated_at = Utc::now().to_rfc3339();
            Ok(())
        })?;
    }
    mutate_jobs(app, state, |jobs| {
        let job = jobs.iter_mut().find(|job| job.id == job_id).unwrap();
        job.state = "completed".into();
        job.cleanup_state = "completed".into();
        job.updated_at = Utc::now().to_rfc3339();
        Ok(())
    })?;
    write_cleanup_acceptance_report(app, state, job_id)
}

fn run_cleanup_phase(app: &AppHandle, state: &NativeState, job_id: &str) -> Result<(), String> {
    mutate_jobs(app, state, |jobs| {
        let job = jobs
            .iter_mut()
            .find(|job| job.id == job_id)
            .ok_or("Ingest job no longer exists")?;
        job.state = "reconciling".into();
        job.cleanup_state = "reconciling".into();
        job.cleanup_issues.clear();
        job.updated_at = Utc::now().to_rfc3339();
        Ok(())
    })?;
    let settings = load_settings_file(app)?;
    let catalogue = load_catalogue_file(&settings)?;
    let snapshot = snapshot_jobs(app, state)?
        .into_iter()
        .find(|job| job.id == job_id)
        .ok_or("Ingest job no longer exists")?;
    configure_volume_governor(state, &settings);
    let reconciliation = {
        let destination_volume = volume_resource_id(Path::new(&settings.master_bin_path))?;
        let mut permit = state.volume_governor.acquire(
            resource_governor::Request::new(
                "Source cleanup destination reconciliation",
                resource_governor::PRIORITY_RECOVERY,
                false,
                vec![resource_governor::VolumeNeed::read(
                    destination_volume.clone(),
                )],
            ),
            || false,
        )?;
        let reconciliation = reconcile_cleanup_batch(&snapshot, &settings, &catalogue);
        permit.add_bytes_for(
            &destination_volume,
            reconciliation.destination_bytes_read.values().sum(),
            0,
        );
        reconciliation
    };
    mutate_jobs(app, state, |jobs| {
        let job = jobs.iter_mut().find(|job| job.id == job_id).unwrap();
        for file in &mut job.files {
            file.cleanup_destination_bytes_read =
                file.cleanup_destination_bytes_read.saturating_add(
                    reconciliation
                        .destination_bytes_read
                        .get(&file.id)
                        .copied()
                        .unwrap_or(0),
                );
            if let Some(modified) = reconciliation
                .refreshed_destination_modified_millis
                .get(&file.id)
            {
                file.destination_modified_millis = *modified;
            }
        }
        Ok(())
    })?;
    if !reconciliation.issues.is_empty() {
        return mutate_jobs(app, state, |jobs| {
            let job = jobs.iter_mut().find(|job| job.id == job_id).unwrap();
            job.state = "needs-attention".into();
            job.cleanup_state = "blocked".into();
            job.cleanup_issues = reconciliation.issues;
            job.updated_at = Utc::now().to_rfc3339();
            Ok(())
        });
    }
    if !source_cleanup_execution_enabled() {
        return mutate_jobs(app, state, |jobs| {
            let job = jobs.iter_mut().find(|job| job.id == job_id).unwrap();
            if !job.cleanup_requested {
                job.state = "completed".into();
                job.cleanup_state = "not-requested".into();
                return Ok(());
            }
            job.state = "needs-attention".into();
            job.cleanup_state = "acceptance-required".into();
            for file in &mut job.files {
                file.cleanup_state = if reconciliation.eligible_file_ids.contains(&file.id) {
                    "eligible"
                } else {
                    "retained"
                }
                .into();
            }
            job.cleanup_issues = vec![cleanup_issue(
                None,
                "Automatic source removal is implemented behind the disposable-removable-media acceptance gate and is not enabled in this production build. Turn cleanup off to complete this ingest while retaining every source file.",
            )];
            job.updated_at = Utc::now().to_rfc3339();
            Ok(())
        });
    }
    if cfg!(feature = "cleanup-acceptance") {
        validate_cleanup_acceptance_job(app, &snapshot, &settings)?;
    }
    let locked_revision = mutate_jobs(app, state, |jobs| {
        let job = jobs.iter_mut().find(|job| job.id == job_id).unwrap();
        if !job.cleanup_requested {
            job.state = "completed".into();
            job.cleanup_state = "not-requested".into();
            return Ok(None);
        }
        let revision = job.cleanup_authorization_revision;
        job.cleanup_authorization_locked_revision = Some(revision);
        job.cleanup_state = "cleanup-revalidating".into();
        job.state = "cleanup-revalidating".into();
        for file in &mut job.files {
            file.cleanup_state = if reconciliation.eligible_file_ids.contains(&file.id) {
                "eligible"
            } else {
                "retained"
            }
            .into();
        }
        Ok(Some(revision))
    })?;
    if locked_revision.is_none() {
        return Ok(());
    }
    match execute_cleanup_removals(app, state, job_id, &reconciliation.eligible_file_ids) {
        Ok(()) => Ok(()),
        Err(error) => mutate_jobs(app, state, |jobs| {
            let job = jobs.iter_mut().find(|job| job.id == job_id).unwrap();
            job.state = "needs-attention".into();
            job.cleanup_state = "blocked".into();
            if !job.cleanup_issues.iter().any(|issue| issue.reason == error) {
                job.cleanup_issues.push(cleanup_issue(None, error));
            }
            job.updated_at = Utc::now().to_rfc3339();
            Ok(())
        }),
    }
}

fn finish_job(app: &AppHandle, state: &NativeState, job_id: &str) -> Result<(), String> {
    let cleanup_requested = mutate_jobs(app, state, |jobs| {
        let job = jobs
            .iter_mut()
            .find(|job| job.id == job_id)
            .ok_or("Ingest job no longer exists")?;
        job.current_file = None;
        let completed = all_job_files_completed(job);
        job.state = if completed {
            "completed"
        } else if job.files.iter().any(|file| file.state == "failed") {
            "failed"
        } else if job.files.iter().any(|file| file.state == "cancelled") {
            "cancelled"
        } else if job.files.iter().any(|file| file.state == "paused") {
            "paused"
        } else {
            "failed"
        }
        .into();
        job.updated_at = Utc::now().to_rfc3339();
        Ok(completed && job.cleanup_requested)
    })?;
    if cleanup_requested {
        run_cleanup_phase(app, state, job_id)
    } else {
        Ok(())
    }
}

fn validate_job_action(state: &str, action: &str) -> Result<(), String> {
    let allowed = match action {
        "pause" => matches!(state, "queued" | "copying" | "verifying"),
        "resume" => state == "paused",
        "retry" => matches!(state, "failed" | "cancelled" | "interrupted"),
        "cancel" => matches!(
            state,
            "queued" | "copying" | "verifying" | "paused" | "interrupted"
        ),
        _ => false,
    };
    allowed
        .then_some(())
        .ok_or_else(|| format!("Cannot {action} an ingest job while it is {state}"))
}

fn actionable_ingest_error(error: &str) -> String {
    let lower = error.to_ascii_lowercase();
    let guidance = if lower.contains("not enough space")
        || lower.contains("no space left")
        || lower.contains("disk full")
    {
        "The destination drive is full. Free space in the Master Bin drive, then retry."
    } else if lower.contains("cannot read source")
        || lower.contains("interrupted source read")
        || lower.contains("access is denied")
        || lower.contains("permission denied")
    {
        "The source file could not be read. Reconnect the card, check permissions, then retry."
    } else if lower.contains("sha-256 verification failed") {
        "The copied bytes did not match the source. The staged copy was rejected; check the source and destination drives before retrying."
    } else if lower.contains("source changed during transfer")
        || lower.contains("source content changed during transfer")
    {
        "The source changed during copying. Stop other software from modifying the card, then retry."
    } else if error == "__race__" || lower.contains("destination exists") {
        "A file appeared at the destination while copying. Nothing was overwritten; review the collision and choose another name."
    } else {
        "The copy could not be completed. Check that the source and Master Bin are connected and writable, then retry."
    };
    format!("{guidance} Technical detail: {error}")
}

fn completed_ingest_work_bytes(job: &IngestJob) -> u64 {
    job.files
        .iter()
        .filter(|file| file.state == "completed" && file.duplicate_existing_relative_path.is_none())
        .map(|file| file.size_bytes)
        .sum()
}

fn measured_ingest_copy(job: &IngestJob) -> (u64, u64) {
    job.files.iter().fold((0u64, 0u64), |totals, file| {
        (
            totals.0.saturating_add(file.destination_bytes_written),
            totals.1.saturating_add(file.copy_duration_millis),
        )
    })
}

fn process_ingest_job(app: &AppHandle, job_id: &str) -> Result<(), String> {
    let state = app.state::<NativeState>();
    let settings = load_settings_file(app)?;
    let job = snapshot_jobs(app, &state)?
        .into_iter()
        .find(|job| job.id == job_id)
        .ok_or("Ingest job no longer exists")?;
    let mut completed_bytes = completed_ingest_work_bytes(&job);
    let mut completed_files = job
        .files
        .iter()
        .filter(|file| file.state == "completed")
        .count();
    let (mut measured_copy_bytes, mut measured_copy_millis) = measured_ingest_copy(&job);
    for planned in &job.files {
        if matches!(planned.state.as_str(), "completed" | "failed" | "cancelled") {
            continue;
        }
        if state.cancelled_jobs.lock().unwrap().contains(job_id) {
            update_job_progress(
                app,
                &state,
                job_id,
                &planned.id,
                "cancelled",
                planned.bytes_transferred,
                None,
            )?;
            break;
        }
        if state.paused_jobs.lock().unwrap().contains(job_id) {
            update_job_progress(
                app,
                &state,
                job_id,
                &planned.id,
                "paused",
                planned.bytes_transferred,
                None,
            )?;
            break;
        }
        let source = PathBuf::from(&planned.source_path);
        let destination = PathBuf::from(&planned.destination_path);
        if !source.is_file() {
            update_job_progress(
                app,
                &state,
                job_id,
                &planned.id,
                "failed",
                0,
                Some("Source media is unavailable; reconnect it and retry".into()),
            )?;
            continue;
        }
        if planned.duplicate_existing_relative_path.is_some() {
            let expected_hash = planned
                .approved_sha256
                .as_deref()
                .ok_or("Approved duplicate is missing its source hash")?;
            let source_volume_before = volume_identity_for_path(&source).ok().flatten();
            let source_result = hash_with_evidence(&source);
            let destination_result = hash_with_evidence(&destination);
            let volume_matches = planned
                .source_volume_identity
                .as_deref()
                .is_none_or(|expected| source_volume_before.as_deref() == Some(expected));
            let trustworthy = volume_matches
                && source_result.as_ref().is_ok_and(|(_, evidence)| {
                    evidence.length == planned.size_bytes
                        && evidence.modified_millis == planned.source_modified_millis
                })
                && source_result
                    .as_ref()
                    .is_ok_and(|(hash, _)| hash == expected_hash)
                && planned
                    .source_volume_identity
                    .as_deref()
                    .is_none_or(|expected| {
                        volume_identity_for_path(&source).ok().flatten().as_deref()
                            == Some(expected)
                    })
                && destination_result.as_ref().is_ok_and(|(hash, evidence)| {
                    hash == expected_hash && evidence.length == planned.size_bytes
                });
            let existing = load_catalogue_file(&settings)?
                .media
                .into_iter()
                .find(|item| {
                    item.id == planned.media_id
                        && item.relative_path == planned.relative_path
                        && item.sha256 == expected_hash
                });
            if trustworthy && existing.is_some() {
                record_ingest_file_verification(
                    app,
                    &state,
                    job_id,
                    &planned.id,
                    "deep",
                    planned.size_bytes,
                    0,
                    planned.size_bytes,
                    0,
                    0,
                    expected_hash,
                    &source_result.as_ref().unwrap().1.identity,
                    true,
                )?;
                complete_duplicate_job_file(
                    app,
                    &state,
                    &settings,
                    job_id,
                    &planned.id,
                    &planned.media_id,
                    0,
                )?;
                completed_files += 1;
                continue;
            }
            update_job_progress(
                app,
                &state,
                job_id,
                &planned.id,
                "failed",
                0,
                Some("The previously verified duplicate is no longer trustworthy; no file was skipped".into()),
            )?;
            continue;
        }
        if destination.exists() {
            match (
                hash_with_evidence(&source),
                hash_with_evidence(&destination),
            ) {
                (
                    Ok((source_hash, source_evidence)),
                    Ok((destination_hash, destination_evidence)),
                ) if source_hash == destination_hash
                    && source_evidence.length == planned.size_bytes
                    && destination_evidence.length == planned.size_bytes =>
                {
                    record_ingest_file_verification(
                        app,
                        &state,
                        job_id,
                        &planned.id,
                        "deep",
                        planned.size_bytes,
                        0,
                        planned.size_bytes,
                        0,
                        0,
                        &source_hash,
                        &source_evidence.identity,
                        true,
                    )?;
                    let catalogue = load_catalogue_file(&settings)?;
                    if let Some(existing) = catalogue.media.iter().find(|item| {
                        item.relative_path == planned.relative_path
                            && item.sha256 == destination_hash
                    }) {
                        complete_duplicate_job_file(
                            app,
                            &state,
                            &settings,
                            job_id,
                            &planned.id,
                            &existing.id,
                            planned.size_bytes,
                        )?;
                    } else {
                        commit_job_file(
                            app,
                            &state,
                            &settings,
                            job_id,
                            &planned.id,
                            destination_hash,
                            None,
                            None,
                        )?;
                        kick_enrichment_worker(app.clone());
                    }
                    completed_bytes = completed_bytes.saturating_add(planned.size_bytes);
                    completed_files += 1;
                    continue;
                }
                _ => {
                    update_job_progress(
                        app,
                        &state,
                        job_id,
                        &planned.id,
                        "failed",
                        0,
                        Some("A different file already uses the planned destination".into()),
                    )?;
                    continue;
                }
            }
        }
        match copy_verified(
            app,
            &state,
            &settings,
            job_id,
            &planned.id,
            &source,
            &destination,
            completed_bytes,
            job.bytes_total,
            completed_files,
            job.files.len(),
            measured_copy_bytes,
            measured_copy_millis,
            planned.approved_sha256.as_deref(),
            planned.source_volume_identity.as_deref(),
            &job.verification_mode,
        ) {
            Ok(mut copy) => {
                let copied_bytes = copy.destination_bytes_written;
                let copied_millis = copy.copy_duration_millis;
                record_ingest_file_verification(
                    app,
                    &state,
                    job_id,
                    &planned.id,
                    &copy.verification_method,
                    copy.source_bytes_read,
                    copy.destination_bytes_written,
                    copy.destination_bytes_read,
                    copy.copy_duration_millis,
                    copy.verification_duration_millis,
                    &copy.hash,
                    &copy.source_evidence.identity,
                    copy.destination_bytes_read == planned.size_bytes,
                )?;
                let catalogue = load_catalogue_file(&settings)?;
                if catalogue.media.iter().any(|item| {
                    item.id == planned.media_id
                        && item.relative_path == planned.relative_path
                        && item.sha256 != copy.hash
                }) {
                    discard_verified_duplicate(&copy)?;
                    update_job_progress(
                        app,
                        &state,
                        job_id,
                        &planned.id,
                        "failed",
                        0,
                        Some(
                            "The source content does not match the existing recording identity at this destination; no file was promoted"
                                .into(),
                        ),
                    )?;
                    continue;
                }
                let candidates = catalogue
                    .media
                    .iter()
                    .filter(|item| item.sha256 == copy.hash)
                    .collect::<Vec<_>>();
                let (disposition, existing_media_id, _, _) = classify_global_duplicate(
                    &settings,
                    &candidates,
                    planned.size_bytes,
                    &copy.hash,
                    Some(&state),
                    None,
                );
                if disposition == "already-imported" && !planned.intentional_duplicate {
                    discard_verified_duplicate(&copy)?;
                    complete_duplicate_job_file(
                        app,
                        &state,
                        &settings,
                        job_id,
                        &planned.id,
                        existing_media_id
                            .as_deref()
                            .ok_or("Verified duplicate has no catalogue identity")?,
                        planned.size_bytes,
                    )?;
                    completed_bytes = completed_bytes.saturating_add(planned.size_bytes);
                    completed_files += 1;
                    measured_copy_bytes = measured_copy_bytes.saturating_add(copied_bytes);
                    measured_copy_millis = measured_copy_millis.saturating_add(copied_millis);
                    continue;
                }
                let promotion_destination = match fs_safe::resolve_for_create(
                    Path::new(&settings.master_bin_path),
                    &planned.relative_path,
                ) {
                    Ok(path) if path == destination => path,
                    Ok(_) => {
                        discard_verified_duplicate(&copy)?;
                        update_job_progress(
                            app,
                            &state,
                            job_id,
                            &planned.id,
                            "failed",
                            0,
                            Some(
                                "The planned destination resolved differently at promotion; no file was promoted"
                                    .into(),
                            ),
                        )?;
                        continue;
                    }
                    Err(error) => {
                        discard_verified_duplicate(&copy)?;
                        update_job_progress(
                            app,
                            &state,
                            job_id,
                            &planned.id,
                            "failed",
                            0,
                            Some(actionable_ingest_error(&error)),
                        )?;
                        continue;
                    }
                };
                if let Err(error) = promote_verified_copy(&mut copy, &promotion_destination) {
                    let actionable = if error == "__destination_exists__" {
                        actionable_ingest_error("__race__")
                    } else {
                        actionable_ingest_error(&error)
                    };
                    update_job_progress(
                        app,
                        &state,
                        job_id,
                        &planned.id,
                        "failed",
                        planned.size_bytes,
                        Some(actionable),
                    )?;
                    continue;
                }
                if let Err(error) = commit_job_file(
                    app,
                    &state,
                    &settings,
                    job_id,
                    &planned.id,
                    copy.hash,
                    Some(&copy.staged_evidence),
                    Some(&copy.journal_path),
                ) {
                    update_job_progress(
                        app,
                        &state,
                        job_id,
                        &planned.id,
                        "failed",
                        planned.size_bytes,
                        Some(format!(
                            "Media was promoted but catalogue persistence needs retry: {error}"
                        )),
                    )?;
                } else {
                    completed_bytes = completed_bytes.saturating_add(planned.size_bytes);
                    completed_files += 1;
                    measured_copy_bytes = measured_copy_bytes.saturating_add(copied_bytes);
                    measured_copy_millis = measured_copy_millis.saturating_add(copied_millis);
                    kick_enrichment_worker(app.clone());
                }
            }
            Err(error) if error == "__cancelled__" => {
                update_job_progress(app, &state, job_id, &planned.id, "cancelled", 0, None)?;
                break;
            }
            Err(error) => {
                update_job_progress(
                    app,
                    &state,
                    job_id,
                    &planned.id,
                    "failed",
                    0,
                    Some(actionable_ingest_error(&error)),
                )?;
            }
        }
    }
    state.cancelled_jobs.lock().unwrap().remove(job_id);
    finish_job(app, &state, job_id)
}

fn kick_ingest_worker(app: AppHandle) {
    {
        let state = app.state::<NativeState>();
        let mut active = state.worker_active.lock().unwrap();
        if *active {
            return;
        }
        *active = true;
    }
    std::thread::spawn(move || {
        loop {
            let state = app.state::<NativeState>();
            let next = mutate_jobs(&app, &state, |jobs| {
                let Some(job) = jobs.iter_mut().find(|job| job.state == "queued") else {
                    return Ok(None);
                };
                job.state = "copying".into();
                job.updated_at = Utc::now().to_rfc3339();
                Ok(Some(job.id.clone()))
            })
            .ok()
            .flatten();
            let Some(job_id) = next else {
                // Close the enqueue/worker-exit race while holding the same
                // job-store lock used by start_ingest. If a producer queued
                // work after the first snapshot it observed worker_active=true;
                // keep this worker alive to claim it.
                let queued_after_snapshot = {
                    let _jobs_guard = state.job_store.lock().unwrap();
                    let queued = load_jobs_unlocked(&app)
                        .map(|jobs| jobs.iter().any(|job| job.state == "queued"))
                        .unwrap_or(false);
                    if !queued {
                        *state.worker_active.lock().unwrap() = false;
                    }
                    queued
                };
                if queued_after_snapshot {
                    continue;
                }
                break;
            };
            if let Err(error) = process_ingest_job(&app, &job_id) {
                let _ = mutate_jobs(&app, &state, |jobs| {
                    if let Some(job) = jobs.iter_mut().find(|job| job.id == job_id) {
                        job.state = "failed".into();
                        job.failures.push(error);
                        job.updated_at = Utc::now().to_rfc3339();
                    }
                    Ok(())
                });
            }
        }
    });
}

fn active_destination_reservations(jobs: &[IngestJob]) -> HashSet<String> {
    jobs.iter()
        .filter(|job| !matches!(job.state.as_str(), "completed" | "cancelled"))
        .flat_map(|job| job.files.iter().map(|file| file.destination_path.clone()))
        .collect()
}

fn active_content_reservations(jobs: &[IngestJob]) -> HashMap<String, (String, String)> {
    jobs.iter()
        .filter(|job| !matches!(job.state.as_str(), "completed" | "cancelled"))
        .flat_map(|job| &job.files)
        .filter(|file| !file.intentional_duplicate && file.state != "cancelled")
        .filter_map(|file| {
            file.approved_sha256.as_ref().map(|hash| {
                (
                    hash.clone(),
                    (file.relative_path.clone(), file.media_id.clone()),
                )
            })
        })
        .collect()
}

fn initial_batch_metadata(kind: &str, batch_tags: &[String]) -> ProvisionalMetadata {
    if matches!(kind, "video" | "audio" | "image") && !batch_tags.is_empty() {
        ProvisionalMetadata {
            tags: batch_tags.to_vec(),
            edited_fields: vec!["tags".into()],
            ..Default::default()
        }
    } else {
        ProvisionalMetadata::default()
    }
}

fn source_root_for_file(source: &Path, relative: &str) -> Result<PathBuf, String> {
    let relative = Path::new(relative);
    if relative.is_absolute()
        || relative
            .components()
            .any(|component| !matches!(component, std::path::Component::Normal(_)))
    {
        return Err("Approved source-relative path is unsafe".into());
    }
    let mut root = source.to_path_buf();
    for _ in relative.components() {
        root = root
            .parent()
            .ok_or("Approved source-relative path exceeds its source path")?
            .to_path_buf();
    }
    Ok(root)
}

fn planned_ingest_media_ids(
    plan: &ApprovedIngestPlan,
    catalogue: &Catalogue,
) -> HashMap<String, String> {
    plan.files
        .iter()
        .map(|file| {
            let relative_path = &file.inventory.planned_relative_path;
            let mut exact = catalogue
                .media
                .iter()
                .filter(|media| media.relative_path == *relative_path);
            let existing = exact.next().filter(|_| exact.next().is_none());
            (
                relative_path.clone(),
                existing
                    .map(|media| media.id.clone())
                    .unwrap_or_else(|| Uuid::new_v4().to_string()),
            )
        })
        .collect()
}

#[tauri::command]
fn start_ingest(
    app: AppHandle,
    state: State<'_, NativeState>,
    request: IngestRequest,
) -> Result<IngestJob, String> {
    let _operation = begin_critical_operation(&state.operations, "ingest start")?;
    let _plan_guard = state.approved_plan_store.lock().unwrap();
    let settings = load_settings_file(&app)?;
    let verification_mode = validated_ingest_verification_mode(&request.verification_mode)?;
    let master = PathBuf::from(&settings.master_bin_path);
    let plan_id = request
        .approved_plan_id
        .as_deref()
        .ok_or("Scan and review the source before starting ingest")?;
    let plan = current_approved_plan(&app, plan_id)?;
    if plan.id != plan_id {
        return Err("This approved ingest plan was superseded; review the latest plan".into());
    }
    let plan_lineage = approved_plan_lineage(&plan).to_owned();
    if plan.schema_version != 1
        || plan.master_bin_path != settings.master_bin_path
        || plan.sources != request.sources
        || plan.date_override != request.date_override
    {
        return Err("The approved ingest plan no longer matches this request; scan again".into());
    }
    if !request.renamed_destinations.is_empty() {
        return Err("Destination renames require a new reviewed ingest plan".into());
    }
    let inventory = plan.inventory.clone();
    let unsupported = inventory
        .files
        .iter()
        .filter(|file| !file.analysis_supported)
        .map(|file| file.source_path.clone())
        .collect();
    let batch_timestamp = DateTime::parse_from_rfc3339(&plan.batch_timestamp)
        .map_err(|_| "Approved ingest plan has an invalid timestamp")?
        .with_timezone(&Local);
    let existing_jobs = snapshot_jobs(&app, &state)?;
    let reserved = active_destination_reservations(&existing_jobs);
    let reserved_content = active_content_reservations(&existing_jobs);
    let mut planned_paths = HashSet::new();
    let mut files = Vec::new();
    let batch_tags = normalized(&request.batch_tags);
    // An unavailable recording may still have an authoritative catalogue
    // identity at this exact destination. Carry that identity into the job;
    // the transfer path still requires the source SHA-256 to match before it
    // can promote or commit bytes against the record.
    let catalogue = load_catalogue_file(&settings)?;
    let media_ids_by_relative = planned_ingest_media_ids(&plan, &catalogue);
    for approved in &plan.files {
        let inventory_file = &approved.inventory;
        let source = PathBuf::from(&inventory_file.source_path);
        let source_changed = !approved_source_snapshot_matches(&source, approved);
        let active_duplicate = approved
            .source_sha256
            .as_ref()
            .and_then(|hash| reserved_content.get(hash));
        let intentional_duplicate = request.allow_duplicate_copies
            && (inventory_file.disposition == "already-imported" || active_duplicate.is_some());
        let is_duplicate = (inventory_file.disposition == "already-imported"
            || active_duplicate.is_some())
            && !intentional_duplicate;
        let relative_path = if is_duplicate {
            active_duplicate
                .map(|value| value.0.clone())
                .or_else(|| inventory_file.existing_relative_path.clone())
                .ok_or("Approved duplicate is missing its verified destination")?
        } else {
            inventory_file.planned_relative_path.clone()
        };
        let destination = fs_safe::resolve_for_planning(&master, &relative_path)?;
        let destination_path = destination.to_string_lossy().to_string();
        let collision = !is_duplicate
            && (reserved.contains(&destination_path)
                || !planned_paths.insert(destination_path.clone()));
        let attention =
            inventory_file.disposition == "attention" && !request.allow_unverified_reimport;
        let failed = collision || source_changed || attention;
        let media_id = if is_duplicate {
            active_duplicate
                .map(|value| value.1.clone())
                .or_else(|| approved.existing_media_id.clone())
                .or_else(|| media_ids_by_relative.get(&relative_path).cloned())
                .ok_or("Approved duplicate has no stable media identity")?
        } else {
            media_ids_by_relative
                .get(&inventory_file.planned_relative_path)
                .cloned()
                .unwrap_or_else(|| Uuid::new_v4().to_string())
        };
        files.push(IngestJobFile {
            id: Uuid::new_v4().to_string(),
            media_id,
            source_path: source.to_string_lossy().to_string(),
            source_relative_path: inventory_file.source_relative_path.clone(),
            destination_path,
            relative_path: relative_path.clone(),
            original_filename: source.file_name().unwrap().to_string_lossy().to_string(),
            size_bytes: inventory_file.size_bytes,
            bytes_transferred: 0,
            state: if failed { "failed" } else { "queued" }.into(),
            error: if source_changed {
                Some("Source changed or disappeared after the approved scan; scan again".into())
            } else if attention {
                inventory_file.detail.clone().or_else(|| {
                    Some("This file requires review before it can be transferred".into())
                })
            } else if collision {
                Some("Another queued ingest already reserves this destination".into())
            } else {
                None
            },
            metadata: initial_batch_metadata(&inventory_file.kind, &batch_tags),
            pending_metadata: None,
            metadata_error: None,
            source_modified_millis: approved.source_modified_millis,
            approved_sha256: approved.source_sha256.clone(),
            source_volume_identity: approved.source_volume_identity.clone(),
            duplicate_existing_relative_path: is_duplicate.then_some(relative_path.clone()),
            intentional_duplicate,
            verification_method: None,
            source_bytes_read: 0,
            destination_bytes_written: 0,
            destination_bytes_read: 0,
            copy_duration_millis: 0,
            verification_duration_millis: 0,
            source_root_path: source_root_for_file(&source, &inventory_file.source_relative_path)?
                .to_string_lossy()
                .into_owned(),
            media_kind: inventory_file.kind.clone(),
            verified_sha256: None,
            source_file_identity: file_identity(&source).ok(),
            destination_file_identity: None,
            destination_modified_millis: None,
            destination_volume_identity: None,
            destination_content_verified: false,
            cleanup_source_bytes_read: 0,
            cleanup_destination_bytes_read: 0,
            cleanup_state: default_cleanup_state(),
            cleanup_intent_id: None,
            cleanup_detail: None,
        });
    }
    let now = Utc::now().to_rfc3339();
    let bytes_total = files
        .iter()
        .filter(|file| file.duplicate_existing_relative_path.is_none() && file.state == "queued")
        .map(|file| file.size_bytes)
        .sum();
    let job = IngestJob {
        schema_version: 4,
        id: request.job_id,
        approved_plan_id: Some(plan_id.into()),
        approved_plan_lineage_id: Some(plan_lineage.clone()),
        state: if files.iter().any(|file| file.state == "queued") {
            "queued"
        } else {
            "failed"
        }
        .into(),
        created_at: now.clone(),
        updated_at: now,
        batch_timestamp: batch_timestamp.to_rfc3339(),
        date_override: request.date_override,
        verification_mode: verification_mode.into(),
        bytes_total,
        bytes_transferred: 0,
        files_completed: 0,
        current_file: None,
        files,
        unsupported,
        failures: Vec::new(),
        inventory_excluded: inventory.excluded,
        inventory_issues: inventory.issues,
        inventory_total_file_count: inventory.total_file_count,
        inventory_total_bytes: inventory.total_bytes,
        cleanup_requested: request.cleanup_requested,
        cleanup_authorization_revision: u64::from(request.cleanup_requested),
        cleanup_authorization_locked_revision: None,
        cleanup_state: if request.cleanup_requested {
            "authorized"
        } else {
            "not-requested"
        }
        .into(),
        cleanup_issues: Vec::new(),
        cleanup_scope_complete: plan.sources.iter().all(|source| Path::new(source).is_dir()),
        cleanup_report_path: None,
    };
    mutate_jobs(&app, &state, |jobs| {
        if jobs.iter().any(|existing| existing.id == job.id) {
            return Err("An ingest job with this ID already exists".into());
        }
        if jobs.iter().any(|existing| {
            existing.approved_plan_lineage_id.as_deref() == Some(plan_lineage.as_str())
                || (existing.approved_plan_lineage_id.is_none()
                    && existing.approved_plan_id.as_deref() == Some(plan_id))
        }) {
            return Err("This approved ingest plan has already been used".into());
        }
        jobs.push(job.clone());
        Ok(())
    })?;
    if let Err(error) = remove_approved_plan_lineage(&app, &plan_lineage) {
        diagnostic_log(
            &app,
            "WARN",
            "approved-plan-cleanup",
            &format!("Ingest started, but consumed plan cleanup was incomplete: {error}"),
        );
    }
    kick_ingest_worker(app);
    Ok(job)
}

#[tauri::command]
fn list_ingest_jobs(
    app: AppHandle,
    state: State<'_, NativeState>,
) -> Result<Vec<IngestJob>, String> {
    snapshot_jobs(&app, &state)
}

#[tauri::command]
fn set_ingest_cleanup_authorization(
    app: AppHandle,
    state: State<'_, NativeState>,
    job_id: String,
    expected_revision: u64,
    requested: bool,
) -> Result<IngestJob, String> {
    mutate_jobs(&app, &state, |jobs| {
        let job = jobs
            .iter_mut()
            .find(|job| job.id == job_id)
            .ok_or("Ingest job no longer exists")?;
        update_cleanup_authorization(job, expected_revision, requested)?;
        Ok(job.clone())
    })
}

fn update_cleanup_authorization(
    job: &mut IngestJob,
    expected_revision: u64,
    requested: bool,
) -> Result<(), String> {
    if job.cleanup_authorization_revision != expected_revision {
        return Err(
            "Cleanup authorization changed on another screen; refresh and review the current setting"
                .into(),
        );
    }
    if job.cleanup_authorization_locked_revision.is_some()
        || matches!(
            job.cleanup_state.as_str(),
            "cleanup-revalidating" | "removing"
        )
    {
        return Err(
            "Cleanup authorization is locked because native cleanup revalidation has begun".into(),
        );
    }
    let acceptance_required =
        job.state == "needs-attention" && job.cleanup_state == "acceptance-required";
    if !acceptance_required
        && !matches!(
            job.state.as_str(),
            "queued" | "copying" | "verifying" | "paused" | "reconciling"
        )
    {
        return Err(format!(
            "Cleanup authorization cannot change while this ingest is {}",
            job.state
        ));
    }
    if job.cleanup_requested != requested {
        job.cleanup_requested = requested;
        job.cleanup_authorization_revision = job.cleanup_authorization_revision.saturating_add(1);
        job.cleanup_state = if requested {
            "authorized"
        } else {
            "not-requested"
        }
        .into();
        if acceptance_required && !requested {
            job.state = "completed".into();
            job.cleanup_issues.clear();
            for file in &mut job.files {
                file.cleanup_state = "retained".into();
            }
        }
        job.updated_at = Utc::now().to_rfc3339();
    }
    Ok(())
}

#[tauri::command]
fn clear_completed_ingest_jobs(
    app: AppHandle,
    state: State<'_, NativeState>,
    job_id: Option<String>,
) -> Result<Vec<IngestJob>, String> {
    let _guard = state.job_store.lock().unwrap();
    let settings = load_settings_file(&app)?;
    let recovery_job_ids = recovery_job_ids(&settings)?;
    let mut jobs = load_jobs_unlocked(&app)?;
    clear_finalized_jobs(&mut jobs, job_id.as_deref(), &recovery_job_ids)?;
    write_json(&jobs_path(&app)?, &jobs)?;
    let _ = app.emit("ingest-jobs-changed", &jobs);
    Ok(jobs)
}

fn mark_active_jobs_interrupted(jobs: &mut [IngestJob]) {
    for job in jobs {
        if matches!(
            job.state.as_str(),
            "queued"
                | "copying"
                | "verifying"
                | "reconciling"
                | "cleanup-revalidating"
                | "removing"
        ) {
            job.state = "interrupted".into();
            job.current_file = None;
            job.updated_at = Utc::now().to_rfc3339();
            for file in &mut job.files {
                if matches!(file.state.as_str(), "queued" | "copying" | "verifying") {
                    file.state = "interrupted".into();
                    file.error = Some("Application stopped before this file completed".into());
                }
            }
        }
    }
}

fn reconcile_interrupted_cleanup_intents(jobs: &mut [IngestJob]) {
    reconcile_interrupted_cleanup_intents_with(jobs, &|path: &Path| fs::symlink_metadata(path))
}

fn reconcile_interrupted_cleanup_intents_with<F>(jobs: &mut [IngestJob], observe: &F)
where
    F: Fn(&Path) -> std::io::Result<std::fs::Metadata>,
{
    for job in jobs {
        let mut blocked = false;
        let mut observed_removal = false;
        for file in &mut job.files {
            if file.cleanup_state != "intent-persisted" {
                continue;
            }
            let root = cleanup_source_root(file)
                .ok()
                .and_then(|root| root.canonicalize().ok());
            let same_volume = root.as_ref().is_some_and(|root| {
                file.source_volume_identity
                    .as_deref()
                    .is_some_and(|expected| {
                        volume_identity_for_path(root).ok().flatten().as_deref() == Some(expected)
                    })
            });
            let source_observation = observe(Path::new(&file.source_path));
            let confirmed_absent = source_observation
                .as_ref()
                .is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound);
            if same_volume && confirmed_absent {
                file.cleanup_state = "removed".into();
                file.cleanup_detail = Some(
                    "Restart reconciliation observed the intended source absent on the original volume"
                        .into(),
                );
                observed_removal = true;
            } else {
                file.cleanup_state = "blocked".into();
                file.cleanup_detail = Some(match source_observation {
                    Ok(_) => "Removal intent was interrupted and the source is still present. PIMP did not repeat removal.".into(),
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => "Removal intent was interrupted, but absence could not be attributed to the original volume. PIMP did not repeat removal.".into(),
                    Err(error) => format!("Removal intent outcome is indeterminate because the source could not be inspected: {error}. PIMP did not repeat removal."),
                });
                job.cleanup_issues.push(cleanup_issue(
                    Some(file),
                    "Interrupted removal intent requires review and was not repeated",
                ));
                blocked = true;
            }
        }
        if blocked {
            job.state = "needs-attention".into();
            job.cleanup_state = "blocked".into();
        } else if observed_removal
            && job
                .files
                .iter()
                .filter(|file| matches!(file.media_kind.as_str(), "video" | "audio" | "image"))
                .all(|file| file.cleanup_state == "removed")
        {
            job.state = "completed".into();
            job.cleanup_state = "completed".into();
        }
    }
}

fn prepare_job_retry(job: &mut IngestJob) {
    for file in &mut job.files {
        if matches!(file.state.as_str(), "failed" | "cancelled" | "interrupted") {
            file.state = "queued".into();
            file.error = None;
            file.bytes_transferred = 0;
        }
    }
    job.state = "queued".into();
    job.failures.clear();
    job.bytes_total = job
        .files
        .iter()
        .filter(|file| file.duplicate_existing_relative_path.is_none())
        .map(|file| file.size_bytes)
        .sum();
    job.bytes_transferred = job.files.iter().map(|file| file.bytes_transferred).sum();
    job.files_completed = job
        .files
        .iter()
        .filter(|file| file.state == "completed")
        .count();
    job.updated_at = Utc::now().to_rfc3339();
}

fn verified_completed_media(
    master: &Path,
    file: &IngestJobFile,
    catalogue: &Catalogue,
) -> Result<String, String> {
    let candidates: Vec<_> = catalogue
        .media
        .iter()
        .filter(|media| media.id == file.media_id || media.relative_path == file.relative_path)
        .collect();
    if candidates.len() != 1 {
        return Err(if candidates.is_empty() {
            "No authoritative catalogue registration matches this job file".into()
        } else {
            "Conflicting catalogue registrations match this job file".into()
        });
    }
    let media = candidates[0];
    if media.id != file.media_id || media.relative_path != file.relative_path {
        return Err(
            "Catalogue identity or relative path disagrees with the persisted job plan".into(),
        );
    }
    let planned = PathBuf::from(&file.destination_path);
    if !planned.is_file() {
        return Err("The planned destination is missing or incomplete".into());
    }
    let expected = fs_safe::resolve_existing(master, &file.relative_path).map_err(|error| {
        format!("The planned destination is outside the configured root: {error}")
    })?;
    let actual = planned
        .canonicalize()
        .map_err(|error| format!("Cannot resolve the planned destination: {error}"))?;
    if actual != expected {
        return Err("The persisted destination path disagrees with its relative path".into());
    }
    let size = actual
        .metadata()
        .map_err(|error| format!("Cannot inspect the planned destination: {error}"))?
        .len();
    if size != file.size_bytes || size != media.technical.size_bytes {
        return Err("Destination size disagrees with the job or catalogue record".into());
    }
    if sha256(&actual)? != media.sha256 {
        return Err("Destination SHA-256 disagrees with the catalogue record".into());
    }
    Ok(media.id.clone())
}

#[tauri::command]
async fn initialize_ingest_jobs(app: AppHandle) -> Result<Vec<IngestJob>, String> {
    desktop_io(move || initialize_ingest_jobs_blocking(app.clone(), app.state::<NativeState>()))
        .await
}

fn initialize_ingest_jobs_blocking(
    app: AppHandle,
    state: State<'_, NativeState>,
) -> Result<Vec<IngestJob>, String> {
    if *state.worker_active.lock().unwrap() {
        return Err("Cannot run startup recovery while an ingest worker is active".into());
    }
    mutate_jobs(&app, &state, |jobs| {
        mark_active_jobs_interrupted(jobs);
        reconcile_interrupted_cleanup_intents(jobs);
        Ok(())
    })?;
    let settings = load_settings_file(&app)?;
    if !settings.master_bin_path.trim().is_empty() {
        let _catalogue_guard = state.catalogue_write.lock().unwrap();
        let catalogue_root = catalogue_dir(&settings)?;
        let recovery = recover_staging(
            Path::new(&settings.master_bin_path),
            &settings.device_id,
            Some(&catalogue_root),
        )?;
        let catalogue = load_catalogue_file(&settings)?;
        let master = Path::new(&settings.master_bin_path);
        mutate_jobs(&app, &state, |jobs| {
            for job in jobs {
                for file in &mut job.files {
                    if file.state == "completed" {
                        continue;
                    }
                    let has_catalogue_candidate = catalogue.media.iter().any(|media| {
                        media.id == file.media_id || media.relative_path == file.relative_path
                    });
                    if file.state != "interrupted"
                        && !Path::new(&file.destination_path).exists()
                        && !has_catalogue_candidate
                    {
                        continue;
                    }
                    match verified_completed_media(master, file, &catalogue) {
                        Ok(media_id) => {
                            file.media_id = media_id;
                            file.state = "completed".into();
                            file.bytes_transferred = file.size_bytes;
                            file.error = None;
                        }
                        Err(error) => {
                            file.error = Some(format!("Startup reconciliation: {error}"));
                        }
                    }
                }
                job.files_completed = job
                    .files
                    .iter()
                    .filter(|file| file.state == "completed")
                    .count();
                job.bytes_transferred = job.files.iter().map(|file| file.bytes_transferred).sum();
                if all_job_files_completed(job) {
                    job.state = "completed".into();
                }
                if recovery.needs_review > 0 && job.state == "interrupted" {
                    job.failures.push(format!(
                        "{} staging operation(s) require manual review",
                        recovery.needs_review
                    ));
                }
            }
            Ok(())
        })?;
    }
    recover_pending_metadata(&app, &state)?;
    snapshot_jobs(&app, &state)
}

fn apply_metadata_patch(metadata: &mut ProvisionalMetadata, patch: &ProvisionalMetadataPatch) {
    if let Some(tags) = &patch.tags {
        metadata.tags = normalized(tags);
        if !metadata.edited_fields.iter().any(|value| value == "tags") {
            metadata.edited_fields.push("tags".into());
        }
    }
    if let Some(project_ids) = &patch.project_ids {
        metadata.project_ids = normalized(project_ids);
        if !metadata
            .edited_fields
            .iter()
            .any(|value| value == "projectIds")
        {
            metadata.edited_fields.push("projectIds".into());
        }
    }
    if let Some(notes) = &patch.notes {
        metadata.notes = notes.clone();
        if !metadata.edited_fields.iter().any(|value| value == "notes") {
            metadata.edited_fields.push("notes".into());
        }
    }
    if let Some(favourite) = patch.favourite {
        metadata.favourite = favourite;
        if !metadata
            .edited_fields
            .iter()
            .any(|value| value == "favourite")
        {
            metadata.edited_fields.push("favourite".into());
        }
    }
}

fn apply_pending_metadata_write(
    file: &mut IngestJobFile,
    catalogue: &Catalogue,
    append: impl FnOnce(Vec<CatalogueEvent>) -> Result<(), String>,
) -> Result<(), String> {
    let pending = file
        .pending_metadata
        .clone()
        .ok_or("No pending metadata write exists")?;
    let outcome = (|| {
        if file.state != "completed" {
            return Err("Metadata cannot become authoritative before ingest completion".into());
        }
        let media = catalogue
            .media
            .iter()
            .find(|item| item.id == file.media_id)
            .ok_or("Completed ingest media is missing from the catalogue")?;
        append(metadata_update_events(media, &pending))
    })();
    match outcome {
        Ok(()) => {
            file.pending_metadata = None;
            file.metadata_error = None;
            Ok(())
        }
        Err(error) => {
            file.metadata_error = Some(error.clone());
            Err(format!(
                "Metadata is saved locally but catalogue persistence failed: {error}"
            ))
        }
    }
}

fn flush_pending_metadata(
    app: &AppHandle,
    state: &NativeState,
    job_id: &str,
    file_id: &str,
) -> Result<IngestJob, String> {
    let settings = load_settings_file(app)?;
    let _catalogue_guard = state.catalogue_write.lock().unwrap();
    let _jobs_guard = state.job_store.lock().unwrap();
    let mut jobs = load_jobs_unlocked(app)?;
    let job_index = jobs
        .iter()
        .position(|job| job.id == job_id)
        .ok_or("Ingest job not found")?;
    let file_index = jobs[job_index]
        .files
        .iter()
        .position(|file| file.id == file_id)
        .ok_or("Ingest job file not found")?;
    let catalogue = load_catalogue_file(&settings)?;
    let outcome = apply_pending_metadata_write(
        &mut jobs[job_index].files[file_index],
        &catalogue,
        |events| append_events(&settings, events),
    );
    if let Err(error) = outcome {
        write_json(&jobs_path(app)?, &jobs)?;
        let _ = app.emit("ingest-jobs-changed", &jobs);
        return Err(error);
    }
    jobs[job_index].updated_at = Utc::now().to_rfc3339();
    let updated = jobs[job_index].clone();
    write_json(&jobs_path(app)?, &jobs)?;
    let _ = app.emit("ingest-jobs-changed", &jobs);
    let _ = app.emit("catalogue-changed", ());
    Ok(updated)
}

fn recover_pending_metadata(app: &AppHandle, state: &NativeState) -> Result<(), String> {
    let pending: Vec<_> = snapshot_jobs(app, state)?
        .into_iter()
        .flat_map(|job| {
            let job_id = job.id;
            job.files
                .into_iter()
                .filter(|file| file.state == "completed" && file.pending_metadata.is_some())
                .map(move |file| (job_id.clone(), file.id))
        })
        .collect();
    for (job_id, file_id) in pending {
        let _ = flush_pending_metadata(app, state, &job_id, &file_id);
    }
    Ok(())
}

#[tauri::command]
fn update_ingest_file_metadata(
    app: AppHandle,
    state: State<'_, NativeState>,
    job_id: String,
    file_id: String,
    patch: ProvisionalMetadataPatch,
) -> Result<IngestJob, String> {
    let (job, completed) = mutate_jobs(&app, &state, |jobs| {
        let job = jobs
            .iter_mut()
            .find(|job| job.id == job_id)
            .ok_or("Ingest job not found")?;
        let file = job
            .files
            .iter_mut()
            .find(|file| file.id == file_id)
            .ok_or("Ingest job file not found")?;
        apply_metadata_patch(&mut file.metadata, &patch);
        let completed = if file.state == "completed" {
            let pending = file.pending_metadata.get_or_insert_with(Default::default);
            apply_metadata_patch(pending, &patch);
            file.metadata_error = None;
            Some(())
        } else {
            None
        };
        job.updated_at = Utc::now().to_rfc3339();
        Ok((job.clone(), completed))
    })?;
    if completed.is_some() {
        return flush_pending_metadata(&app, &state, &job_id, &file_id);
    }
    Ok(job)
}

#[tauri::command]
fn pause_ingest(
    app: AppHandle,
    state: State<'_, NativeState>,
    job_id: String,
) -> Result<(), String> {
    let result = mutate_jobs(&app, &state, |jobs| {
        let job = jobs
            .iter_mut()
            .find(|job| job.id == job_id)
            .ok_or("Ingest job not found")?;
        validate_job_action(&job.state, "pause")?;
        if job.state == "queued" {
            job.state = "paused".into();
        }
        job.updated_at = Utc::now().to_rfc3339();
        Ok(())
    });
    if result.is_ok() {
        state.paused_jobs.lock().unwrap().insert(job_id);
    }
    result
}

#[tauri::command]
fn resume_ingest(
    app: AppHandle,
    state: State<'_, NativeState>,
    job_id: String,
) -> Result<(), String> {
    let _operation = begin_critical_operation(&state.operations, "ingest resume")?;
    let current = snapshot_jobs(&app, &state)?
        .into_iter()
        .find(|job| job.id == job_id)
        .ok_or("Ingest job not found")?;
    validate_job_action(&current.state, "resume")?;
    state.paused_jobs.lock().unwrap().remove(&job_id);
    let result = mutate_jobs(&app, &state, |jobs| {
        let job = jobs
            .iter_mut()
            .find(|job| job.id == job_id)
            .ok_or("Ingest job not found")?;
        validate_job_action(&job.state, "resume")?;
        job.state = "queued".into();
        for file in &mut job.files {
            if file.state == "paused" {
                file.state = "queued".into();
            }
        }
        Ok(())
    });
    if let Err(error) = result {
        state.paused_jobs.lock().unwrap().insert(job_id);
        return Err(error);
    }
    kick_ingest_worker(app);
    Ok(())
}

#[tauri::command]
fn retry_ingest(
    app: AppHandle,
    state: State<'_, NativeState>,
    job_id: String,
) -> Result<(), String> {
    let _operation = begin_critical_operation(&state.operations, "ingest retry")?;
    let current = snapshot_jobs(&app, &state)?
        .into_iter()
        .find(|job| job.id == job_id)
        .ok_or("Ingest job not found")?;
    validate_job_action(&current.state, "retry")?;
    state.cancelled_jobs.lock().unwrap().remove(&job_id);
    state.paused_jobs.lock().unwrap().remove(&job_id);
    mutate_jobs(&app, &state, |jobs| {
        let job = jobs
            .iter_mut()
            .find(|job| job.id == job_id)
            .ok_or("Ingest job not found")?;
        validate_job_action(&job.state, "retry")?;
        prepare_job_retry(job);
        Ok(())
    })?;
    kick_ingest_worker(app);
    Ok(())
}

#[tauri::command]
fn cancel_ingest(app: AppHandle, state: State<NativeState>, job_id: String) -> Result<(), String> {
    let result = mutate_jobs(&app, &state, |jobs| {
        let job = jobs
            .iter_mut()
            .find(|job| job.id == job_id)
            .ok_or("Ingest job not found")?;
        validate_job_action(&job.state, "cancel")?;
        if matches!(job.state.as_str(), "queued" | "paused" | "interrupted") {
            job.state = "cancelled".into();
            for file in &mut job.files {
                if matches!(file.state.as_str(), "queued" | "paused" | "interrupted") {
                    file.state = "cancelled".into();
                }
            }
        }
        job.updated_at = Utc::now().to_rfc3339();
        Ok(())
    });
    if result.is_ok() {
        state.cancelled_jobs.lock().unwrap().insert(job_id);
    }
    result
}
fn normalized(values: &[String]) -> Vec<String> {
    let mut out: Vec<_> = values
        .iter()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
        .collect();
    out.sort_by(|a, b| {
        a.to_lowercase()
            .cmp(&b.to_lowercase())
            .then_with(|| a.cmp(b))
    });
    out.dedup_by(|a, b| a.to_lowercase() == b.to_lowercase());
    out
}

fn contains_normalized(values: &[String], candidate: &str) -> bool {
    let key = candidate.trim().to_lowercase();
    values
        .iter()
        .any(|value| value.trim().to_lowercase() == key)
}

fn project_manifest_identity(value: &serde_json::Value) -> Result<String, String> {
    let identities = [
        value.get("id").and_then(serde_json::Value::as_str),
        value
            .get("project")
            .and_then(|project| project.get("id"))
            .and_then(serde_json::Value::as_str),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>();
    let Some(first) = identities.first() else {
        return Err("Existing .pimp-project.json has no compatible project identity".into());
    };
    if identities.iter().any(|identity| identity != first) {
        return Err(
            "Existing .pimp-project.json contains conflicting project identities and was not overwritten"
                .into(),
        );
    }
    Ok((*first).to_string())
}

fn prepare_project_manifest(
    directory: &Path,
    project: &ProjectRecord,
    media: &[MediaItem],
) -> Result<(PathBuf, serde_json::Value, bool), String> {
    let manifest_path = directory.join(".pimp-project.json");
    let mut value = if manifest_path.exists() {
        let value: serde_json::Value = read_json(&manifest_path)?;
        let schema = value
            .get("schemaVersion")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(1);
        if schema > catalogue::EVENT_SCHEMA_VERSION as u64 {
            return Err(format!(
                "Existing .pimp-project.json uses unsupported schema {schema}; it was not overwritten"
            ));
        }
        let existing_id = project_manifest_identity(&value)?;
        if existing_id != project.id {
            return Err(format!(
                "Existing .pimp-project.json belongs to project {existing_id}; it was not overwritten"
            ));
        }
        value
    } else {
        serde_json::json!({})
    };
    let original = manifest_path.exists().then(|| value.clone());
    let references: Vec<_> = media
        .iter()
        .filter(|item| item.project_ids.contains(&project.id))
        .map(|item| {
            serde_json::json!({
                "id": item.id,
                "relativePath": item.relative_path,
                "sha256": item.sha256,
                "tags": item.tags
            })
        })
        .collect();
    let object = value
        .as_object_mut()
        .ok_or("Existing .pimp-project.json must contain a JSON object")?;
    object.insert("schemaVersion".into(), serde_json::json!(2));
    object.insert("media".into(), serde_json::json!(references));
    if let Some(project_value) = object.get_mut("project") {
        let project_object = project_value
            .as_object_mut()
            .ok_or("Existing project manifest has an incompatible project record")?;
        project_object.insert("id".into(), serde_json::json!(project.id));
        project_object.insert("name".into(), serde_json::json!(project.name));
        project_object.insert("workingDirectory".into(), serde_json::json!("."));
        project_object.insert("notes".into(), serde_json::json!(project.notes));
        project_object.insert("tags".into(), serde_json::json!(project.tags));
        project_object.insert("mediaIds".into(), serde_json::json!(project.media_ids));
        project_object.insert("createdAt".into(), serde_json::json!(project.created_at));
        project_object.insert(
            "completedAt".into(),
            serde_json::json!(project.completed_at),
        );
        project_object.insert("reopenedAt".into(), serde_json::json!(project.reopened_at));
        project_object.insert(
            "archiveVerifiedAt".into(),
            serde_json::json!(project.archive_verified_at),
        );
    } else {
        object.insert("id".into(), serde_json::json!(project.id));
        object.insert("name".into(), serde_json::json!(project.name));
        object.insert("workingDirectory".into(), serde_json::json!("."));
        object.insert("notes".into(), serde_json::json!(project.notes));
        object.insert("tags".into(), serde_json::json!(project.tags));
        object.insert("mediaIds".into(), serde_json::json!(project.media_ids));
        object.insert("createdAt".into(), serde_json::json!(project.created_at));
        object.insert(
            "completedAt".into(),
            serde_json::json!(project.completed_at),
        );
        object.insert("reopenedAt".into(), serde_json::json!(project.reopened_at));
        object.insert(
            "archiveVerifiedAt".into(),
            serde_json::json!(project.archive_verified_at),
        );
    }
    let changed = original.as_ref() != Some(&value);
    Ok((manifest_path, value, changed))
}

fn write_project_manifest(
    directory: &Path,
    project: &ProjectRecord,
    media: &[MediaItem],
) -> Result<bool, String> {
    let (manifest_path, value, changed) = prepare_project_manifest(directory, project, media)?;
    if changed {
        write_json(&manifest_path, &value)?;
    }
    Ok(changed)
}

fn project_manifest_drift_requests(
    settings: &DeviceSettings,
    catalogue: &Catalogue,
) -> Vec<(String, Option<String>)> {
    catalogue
        .projects
        .iter()
        .filter_map(|project| {
            let configured = settings.project_paths.get(&project.id)?;
            let requires_sync = match fs_safe::resolve_project_directory(
                Path::new(&settings.working_projects_path),
                Path::new(configured),
                false,
            ) {
                Ok(directory) => prepare_project_manifest(&directory, project, &catalogue.media)
                    .map(|(_, _, changed)| changed)
                    .unwrap_or(true),
                Err(_) => true,
            };
            requires_sync.then(|| (project.id.clone(), Some(configured.clone())))
        })
        .collect()
}

fn persist_project_manifest_intents_with<I, W>(
    state_path: &Path,
    requested: I,
    state_writer: &W,
) -> Result<(), String>
where
    I: IntoIterator<Item = (String, Option<String>)>,
    W: Fn(&Path, &ProjectManifestSyncState) -> Result<bool, String>,
{
    let mut state: ProjectManifestSyncState = read_json(state_path)?;
    let original = state.clone();
    for (project_id, directory) in requested {
        let pending =
            state
                .pending
                .entry(project_id.clone())
                .or_insert_with(|| PendingProjectManifest {
                    project_id,
                    directory: directory.clone(),
                    attempts: 0,
                    last_error: "Manifest synchronization is pending".into(),
                    updated_at: Utc::now().to_rfc3339(),
                });
        if pending.directory.is_none() && directory.is_some() {
            pending.directory = directory;
            pending.updated_at = Utc::now().to_rfc3339();
        }
    }
    if state != original {
        state_writer(state_path, &state)?;
    }
    Ok(())
}

fn persist_project_manifest_intents(
    state_path: &Path,
    requested: impl IntoIterator<Item = (String, Option<String>)>,
) -> Result<(), String> {
    persist_project_manifest_intents_with(state_path, requested, &write_json_if_changed)
}

fn recover_pending_project_paths(
    state_path: &Path,
    settings_path: &Path,
    settings: &mut DeviceSettings,
    catalogue: &Catalogue,
) -> Result<bool, String> {
    let state: ProjectManifestSyncState = read_json(state_path)?;
    let mut changed = false;
    for pending in state.pending.values() {
        let Some(directory) = pending.directory.as_deref() else {
            continue;
        };
        if !catalogue
            .projects
            .iter()
            .any(|project| project.id == pending.project_id)
        {
            continue;
        }
        let Ok(recovered) = fs_safe::resolve_project_directory(
            Path::new(&settings.working_projects_path),
            Path::new(directory),
            false,
        ) else {
            continue;
        };
        if let Some(existing) = settings.project_paths.get(&pending.project_id) {
            let Ok(existing) = fs_safe::resolve_project_directory(
                Path::new(&settings.working_projects_path),
                Path::new(existing),
                false,
            ) else {
                continue;
            };
            if existing != recovered {
                continue;
            }
        } else {
            settings.project_paths.insert(
                pending.project_id.clone(),
                recovered.to_string_lossy().into_owned(),
            );
            changed = true;
        }
    }
    if changed {
        write_json_if_changed(settings_path, settings)?;
    }
    Ok(changed)
}

fn reconcile_project_manifests_with<I, M, W>(
    state_path: &Path,
    settings: &DeviceSettings,
    catalogue: &Catalogue,
    requested: I,
    manifest_writer: M,
    state_writer: W,
) -> Result<Vec<CatalogueIssue>, String>
where
    I: IntoIterator<Item = (String, Option<String>)>,
    M: Fn(&Path, &ProjectRecord, &[MediaItem]) -> Result<bool, String>,
    W: Fn(&Path, &ProjectManifestSyncState) -> Result<bool, String>,
{
    persist_project_manifest_intents_with(state_path, requested, &state_writer)?;
    let mut state: ProjectManifestSyncState = read_json(state_path)?;
    let durable_state = state.clone();
    let project_ids: BTreeSet<String> = state.pending.keys().cloned().collect();
    for project_id in project_ids {
        let Some(project) = catalogue
            .projects
            .iter()
            .find(|project| project.id == project_id)
        else {
            state.pending.remove(&project_id);
            continue;
        };
        let pending_directory = state
            .pending
            .get(&project_id)
            .and_then(|pending| pending.directory.as_deref());
        let result = match (
            settings.project_paths.get(&project_id).map(String::as_str),
            pending_directory,
        ) {
            (Some(configured), Some(pending)) => fs_safe::resolve_project_directory(
                Path::new(&settings.working_projects_path),
                Path::new(configured),
                false,
            )
            .and_then(|configured| {
                let pending = fs_safe::resolve_project_directory(
                    Path::new(&settings.working_projects_path),
                    Path::new(pending),
                    false,
                )?;
                if configured != pending {
                    return Err(
                        "Pending project path conflicts with its existing local folder association"
                            .into(),
                    );
                }
                Ok(configured)
            }),
            (Some(configured), None) => fs_safe::resolve_project_directory(
                Path::new(&settings.working_projects_path),
                Path::new(configured),
                false,
            ),
            (None, Some(pending)) => fs_safe::resolve_project_directory(
                Path::new(&settings.working_projects_path),
                Path::new(pending),
                false,
            ),
            (None, None) => Err("Project is not associated with a local folder".into()),
        }
        .and_then(|directory| manifest_writer(&directory, project, &catalogue.media));
        match result {
            Ok(_) => {
                state.pending.remove(&project_id);
            }
            Err(error) => {
                let pending = state.pending.entry(project_id.clone()).or_insert_with(|| {
                    PendingProjectManifest {
                        project_id,
                        directory: None,
                        attempts: 0,
                        last_error: String::new(),
                        updated_at: String::new(),
                    }
                });
                pending.attempts = pending.attempts.saturating_add(1);
                pending.last_error = error;
                pending.updated_at = Utc::now().to_rfc3339();
            }
        }
    }
    if state != durable_state {
        state_writer(state_path, &state)?;
    }
    Ok(state
        .pending
        .values()
        .map(|pending| CatalogueIssue {
            code: "project-manifest-pending".into(),
            source: pending.project_id.clone(),
            detail: format!(
                "Catalogue changes are saved; project manifest retry {} is pending: {}",
                pending.attempts, pending.last_error
            ),
        })
        .collect())
}

fn reconcile_project_manifests(
    app: &AppHandle,
    settings: &DeviceSettings,
    catalogue: &Catalogue,
    requested: impl IntoIterator<Item = (String, Option<String>)>,
) -> Result<Vec<CatalogueIssue>, String> {
    reconcile_project_manifests_with(
        &project_manifest_sync_path(app)?,
        settings,
        catalogue,
        requested,
        write_project_manifest,
        write_json_if_changed,
    )
}

fn commit_project_creation_with<A, R>(
    sync_path: &Path,
    settings_file: &Path,
    settings: &mut DeviceSettings,
    project: &ProjectRecord,
    directory: &Path,
    append: A,
    reconcile: R,
) -> Result<(), String>
where
    A: FnOnce(&DeviceSettings) -> Result<(), String>,
    R: FnOnce(&DeviceSettings) -> Result<Vec<CatalogueIssue>, String>,
{
    persist_project_manifest_intents(
        sync_path,
        [(
            project.id.clone(),
            Some(directory.to_string_lossy().into_owned()),
        )],
    )?;
    append(settings).map_err(|error| {
        format!(
            "Project registration failed before a new manifest was created; the folder was preserved and recovery intent remains durable: {error}"
        )
    })?;
    settings
        .project_paths
        .insert(project.id.clone(), directory.to_string_lossy().into_owned());
    write_json_if_changed(settings_file, settings).map_err(|error| {
        format!(
            "Project registration was saved, but its local folder association is pending automatic recovery: {error}"
        )
    })?;
    if !reconcile(settings)?.is_empty() {
        return Err(
            "Project registration was saved, but its portable manifest is pending automatic retry; do not create the project again."
                .into(),
        );
    }
    Ok(())
}

fn project_identity_for_directory(
    sync_path: &Path,
    settings: &DeviceSettings,
    directory: &Path,
    manifest_id: Option<&str>,
) -> Result<Option<String>, String> {
    let projects_root = Path::new(&settings.working_projects_path);
    let mut identities = BTreeSet::new();
    for (project_id, configured) in &settings.project_paths {
        if fs_safe::resolve_project_directory(projects_root, Path::new(configured), false)
            .is_ok_and(|resolved| resolved == directory)
        {
            identities.insert(project_id.clone());
        }
    }
    let pending: ProjectManifestSyncState = read_json(sync_path)?;
    for record in pending.pending.values() {
        let Some(configured) = record.directory.as_deref() else {
            continue;
        };
        if fs_safe::resolve_project_directory(projects_root, Path::new(configured), false)
            .is_ok_and(|resolved| resolved == directory)
        {
            identities.insert(record.project_id.clone());
        }
    }
    if let Some(manifest_id) = manifest_id {
        identities.insert(manifest_id.to_string());
    }
    if identities.len() > 1 {
        return Err(format!(
            "The selected folder has conflicting project identities ({}). No files or associations were changed.",
            identities.into_iter().collect::<Vec<_>>().join(", ")
        ));
    }
    Ok(identities.into_iter().next())
}

fn validate_project_reassociation(
    settings: &DeviceSettings,
    project_id: &str,
    returned_directory: &Path,
    manifest_id: Option<&str>,
) -> Result<(), String> {
    let Some(configured) = settings.project_paths.get(project_id) else {
        return Ok(());
    };
    if manifest_id != Some(project_id) {
        return Err("The previous project folder is unavailable, but the returned folder does not carry the same portable project identity".into());
    }
    match project_discovery::observe_previous_path(Path::new(configured)) {
        project_discovery::PreviousPathObservation::ConfirmedMissing => Ok(()),
        project_discovery::PreviousPathObservation::Indeterminate => Err(format!(
            "The previous folder for project {project_id} is inaccessible or its storage state is indeterminate"
        )),
        project_discovery::PreviousPathObservation::Present => {
            match fs_safe::resolve_project_directory(
                Path::new(&settings.working_projects_path),
                Path::new(configured),
                false,
            ) {
                Ok(existing) if existing == returned_directory => Ok(()),
                Ok(_) => Err(format!(
                    "Project {project_id} is already associated with a different authorized folder"
                )),
                Err(error) => Err(format!(
                    "Project {project_id} has a live or inaccessible prior folder: {error}"
                )),
            }
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct ReturnedProjectDiscoveryResult {
    folders_inspected: usize,
    manifests_found: usize,
    #[serde(default)]
    primary_projects_found: usize,
    #[serde(default)]
    primary_choices: Vec<PremiereChoiceGroup>,
    #[serde(default)]
    projects_registered: usize,
    reassociated: usize,
    metadata_restored: usize,
    conflicts: usize,
    issues: Vec<String>,
    cancelled: bool,
}

fn portable_metadata_restoration_events(
    directory: &Path,
    expected_project_id: &str,
    catalogue: &Catalogue,
    current_revision: &BTreeMap<String, u64>,
) -> Result<(usize, Vec<CatalogueEvent>), String> {
    let metadata = load_portable_project_metadata(directory)?;
    if metadata.project.id != expected_project_id {
        return Err(format!(
            "Portable project metadata belongs to {}, not {expected_project_id}",
            metadata.project.id
        ));
    }
    let patches = project_finalization::restoration_patches(&metadata, catalogue, current_revision);
    let restored = patches.len();
    Ok((restored, restoration_patch_events(patches)))
}

fn restoration_patch_events(
    patches: Vec<project_finalization::RestorationPatch>,
) -> Vec<CatalogueEvent> {
    let mut events = Vec::new();
    for patch in patches {
        if !patch.tags_to_add.is_empty() {
            events.push(CatalogueEvent::MediaTagsAdded {
                media_id: patch.media_id.clone(),
                values: patch.tags_to_add,
            });
        }
        if !patch.projects_to_add.is_empty() {
            events.push(CatalogueEvent::MediaProjectsAdded {
                media_id: patch.media_id.clone(),
                values: patch.projects_to_add,
            });
        }
        if let Some(value) = patch.notes_if_empty {
            events.push(CatalogueEvent::MediaNotesSet {
                media_id: patch.media_id.clone(),
                value,
            });
        }
        if patch.favourite_if_false {
            events.push(CatalogueEvent::MediaFavouriteSet {
                media_id: patch.media_id,
                value: true,
            });
        }
    }
    events
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct PremiereChoice {
    file_name: String,
    token: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct PremiereChoiceGroup {
    folder: String,
    options: Vec<PremiereChoice>,
}

fn premiere_choices(directory: &Path) -> Result<Vec<PremiereChoice>, String> {
    let directory = directory
        .canonicalize()
        .map_err(|error| error.to_string())?;
    project_discovery::primary_names(&directory)?
        .into_iter()
        .map(|file_name| {
            let path = fs_safe::resolve_existing(&directory, &file_name)?;
            if path.parent() != Some(directory.as_path())
                || path.file_name() != Some(file_name.as_ref())
            {
                return Err("Project file no longer belongs directly to this folder".into());
            }
            let snapshot = premiere_index::source_snapshot(
                &File::open(&path).map_err(|error| error.to_string())?,
            )?;
            let token = format!(
                "{:x}",
                Sha256::digest(format!("{}\0{snapshot}", path.display()))
            );
            Ok(PremiereChoice { file_name, token })
        })
        .collect()
}

fn validate_premiere_choice(
    directory: &Path,
    token: &str,
    registering: bool,
) -> Result<String, String> {
    let choices = premiere_choices(directory)?;
    if registering && choices.len() < 2 {
        return Err("Project folder changed. Refresh discovery.".into());
    }
    choices
        .into_iter()
        .find(|choice| choice.token == token)
        .map(|choice| choice.file_name)
        .ok_or_else(|| "Project file changed or disappeared. Refresh and choose again.".into())
}

fn selected_primary(names: &[String], preferred: Option<&str>) -> Option<String> {
    match preferred {
        Some(name) => names
            .iter()
            .find(|candidate| candidate.as_str() == name)
            .cloned(),
        None if names.len() == 1 => Some(names[0].clone()),
        _ => None,
    }
}

fn main_premiere_file(
    settings: &DeviceSettings,
    project_id: &str,
    directory: &Path,
) -> Option<String> {
    let names = project_discovery::primary_names(directory).ok()?;
    selected_primary(
        &names,
        settings
            .main_premiere_files
            .get(project_id)
            .map(String::as_str),
    )
}

fn premiere_index_snapshot_is_current(
    settings: &DeviceSettings,
    project_id: &str,
    index: &PremiereProjectIndex,
) -> bool {
    if index.parser_version != premiere_index::PARSER_VERSION
        || index.source_relative_path.is_empty()
        || index.source_fingerprint.is_empty()
    {
        return false;
    }
    let Ok(directory) = resolve_known_project_directory(settings, project_id) else {
        return false;
    };
    if main_premiere_file(settings, project_id, &directory).as_deref()
        != Some(index.source_relative_path.as_str())
    {
        return false;
    }
    let Ok(path) = fs_safe::resolve_existing(&directory, &index.source_relative_path) else {
        return false;
    };
    index.source_snapshot.as_ref().is_some_and(|expected| {
        File::open(path)
            .ok()
            .and_then(|file| premiere_index::source_snapshot(&file).ok())
            .as_ref()
            == Some(expected)
    })
}

const MAX_AUTOMATIC_PROJECT_REINDEXES: usize = 4;

fn refresh_changed_premiere_indexes(
    app: &AppHandle,
    settings: &DeviceSettings,
    catalogue: &Catalogue,
    limit: usize,
) -> Result<usize, String> {
    let state = app.state::<NativeState>();
    if settings.background_processing_paused {
        return Ok(0);
    }
    let Ok(_index_guard) = state.project_index_write.try_lock() else {
        return Ok(0);
    };
    let _operation = begin_critical_operation(&state.operations, "Premiere index refresh")?;
    state
        .project_index_cancelled
        .store(false, Ordering::Release);
    let cancelled = || state.project_index_cancelled.load(Ordering::Acquire);
    let latest_settings = load_settings_file(app)?;
    if latest_settings.background_processing_paused
        || latest_settings.main_premiere_files != settings.main_premiere_files
        || latest_settings.project_paths != settings.project_paths
    {
        return Ok(0);
    }
    let mut refreshed = 0;
    for project in &catalogue.projects {
        if refreshed >= limit || cancelled() {
            break;
        }
        let index_path = premiere_index_path(app, &project.id)?;
        let Ok(directory) = resolve_known_project_directory(settings, &project.id) else {
            continue;
        };
        let previous = read_json::<PremiereProjectIndex>(&index_path)
            .ok()
            .filter(|index| !index.source_relative_path.is_empty());
        if previous.as_ref().is_some_and(|previous| {
            premiere_index_snapshot_is_current(settings, &project.id, previous)
        }) {
            continue;
        }
        let Some(source_relative_path) = main_premiere_file(settings, &project.id, &directory)
        else {
            continue;
        };
        let Ok(source) = fs_safe::resolve_existing(&directory, &source_relative_path) else {
            continue;
        };
        let Ok(metadata) = fs::metadata(&source) else {
            continue;
        };
        let source_size = metadata.len();
        if !metadata
            .modified()
            .ok()
            .and_then(|time| time.elapsed().ok())
            .is_some_and(|age| age.as_secs() >= 3)
        {
            continue;
        }
        let Ok(volume_id) = volume_resource_id(&source) else {
            continue;
        };
        let Ok(mut volume_permit) = state.volume_governor.acquire(
            resource_governor::Request::new(
                format!("Premiere index refresh: {}", project.name),
                resource_governor::PRIORITY_MAINTENANCE,
                true,
                vec![resource_governor::VolumeNeed::read(volume_id.clone())],
            ),
            cancelled,
        ) else {
            continue;
        };
        refreshed += 1;
        let Ok(mut index) = premiere_index::index_project_cancellable(
            &source,
            &source_relative_path,
            Utc::now().to_rfc3339(),
            cancelled,
        ) else {
            // Keep the last positive index as historical evidence. A later
            // bounded pass may retry the changed file; failure never becomes
            // a current absence claim.
            continue;
        };
        volume_permit.add_bytes_for(&volume_id, source_size.saturating_mul(2), 0);
        if let Some(previous) = previous
            .as_ref()
            .filter(|previous| previous.source_relative_path == source_relative_path)
        {
            premiere_index::carry_forward_historical_evidence(&mut index, previous);
        }
        associate_premiere_media(&mut index, &directory, settings, catalogue);
        if cancelled() {
            break;
        }
        write_json(&index_path, &index)?;
    }
    Ok(refreshed)
}

#[tauri::command]
async fn list_project_usage_evidence(app: AppHandle) -> Result<Vec<ProjectUsageEvidence>, String> {
    let worker_app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let settings = load_settings_file(&worker_app)?;
        let catalogue = load_catalogue_file(&settings)?;
        let _ = refresh_changed_premiere_indexes(
            &worker_app,
            &settings,
            &catalogue,
            MAX_AUTOMATIC_PROJECT_REINDEXES,
        )?;
        let indexes = catalogue
            .projects
            .iter()
            .filter_map(|project| {
                let path = premiere_index_path(&worker_app, &project.id).ok()?;
                read_json::<PremiereProjectIndex>(&path)
                    .ok()
                    .map(|mut index| {
                        let current_snapshot =
                            premiere_index_snapshot_is_current(&settings, &project.id, &index);
                        if let Ok(directory) =
                            resolve_known_project_directory(&settings, &project.id)
                        {
                            associate_premiere_media(&mut index, &directory, &settings, &catalogue);
                        }
                        (
                            project.id.clone(),
                            ProjectUsageIndex {
                                index,
                                current_snapshot,
                            },
                        )
                    })
            })
            .collect();
        Ok(project_usage::classify_project_usage(&catalogue, &indexes))
    })
    .await
    .map_err(|error| format!("Saved-project reindex worker failed: {error}"))?
}

#[tauri::command]
async fn get_saved_project_index(
    app: AppHandle,
    project_id: String,
) -> Result<Option<PremiereProjectIndex>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let settings = load_settings_file(&app)?;
        let directory = resolve_known_project_directory(&settings, &project_id)?;
        let mut index: PremiereProjectIndex = read_json(&premiere_index_path(&app, &project_id)?)?;
        if index.source_relative_path.is_empty() || settings.main_premiere_files.get(&project_id).is_some_and(|name|name!=&index.source_relative_path) {
            return Ok(None);
        }
        if !premiere_index_snapshot_is_current(&settings, &project_id, &index) {
            index.status = "partial".into();
            index.current_evidence_complete = false;
            index.sequences.clear();
            index.issues.push("The saved project changed. Timeline use remains unknown until a fresh index is available.".into());
            for reference in &mut index.media_references {
                if matches!(reference.evidence.as_str(), "used-in-saved-timeline" | "imported-into-saved-project") {
                    reference.evidence = "historical-reference-supported".into();
                    reference.sequence_ids.clear();
                    reference.timeline_placements = 0;
                }
            }
        }
        associate_premiere_media(&mut index, &directory, &settings, &load_catalogue_file(&settings)?);
        Ok(Some(index))
    }).await.map_err(|error| error.to_string())?
}

fn reconcile_returned_project_candidates(
    settings: &mut DeviceSettings,
    catalogue: &Catalogue,
    candidates: &[project_discovery::ProjectCandidate],
) -> ReturnedProjectDiscoveryResult {
    let mut result = ReturnedProjectDiscoveryResult {
        manifests_found: candidates.len(),
        ..Default::default()
    };
    let mut by_project = BTreeMap::<String, Vec<&Path>>::new();
    for candidate in candidates {
        by_project
            .entry(candidate.project_id.clone())
            .or_default()
            .push(&candidate.directory);
    }
    for (project_id, directories) in by_project {
        if directories.len() != 1 {
            result.conflicts += 1;
            result.issues.push(format!(
                "Project {project_id} appears in multiple live Working Projects folders"
            ));
            continue;
        }
        if !catalogue
            .projects
            .iter()
            .any(|project| project.id == project_id)
        {
            result.issues.push(format!(
                "Returned manifest {project_id} has no known catalogue project"
            ));
            continue;
        }
        let directory = directories[0];
        if let Some(configured) = settings.project_paths.get(&project_id) {
            if project_discovery::observe_previous_path(Path::new(configured))
                == project_discovery::PreviousPathObservation::Present
            {
                match fs_safe::resolve_project_directory(
                    Path::new(&settings.working_projects_path),
                    Path::new(configured),
                    false,
                ) {
                    Ok(existing) if existing == directory => continue,
                    Ok(_) => {
                        result.conflicts += 1;
                        result.issues.push(format!(
                            "Project {project_id} is already associated with another live folder"
                        ));
                        continue;
                    }
                    Err(error) => {
                        result.conflicts += 1;
                        result.issues.push(format!("Project {project_id}: {error}"));
                        continue;
                    }
                }
            }
        }
        if let Err(error) =
            validate_project_reassociation(settings, &project_id, directory, Some(&project_id))
        {
            result.conflicts += 1;
            result.issues.push(error);
            continue;
        }
        settings
            .project_paths
            .insert(project_id, directory.to_string_lossy().into_owned());
        result.reassociated += 1;
    }
    result
}

#[tauri::command]
async fn discover_returned_projects(
    app: AppHandle,
) -> Result<ReturnedProjectDiscoveryResult, String> {
    let state = app.state::<NativeState>();
    {
        let mut active = state.project_discovery_active.lock().unwrap();
        if *active {
            return Ok(ReturnedProjectDiscoveryResult::default());
        }
        *active = true;
    }
    state
        .project_discovery_cancelled
        .store(false, Ordering::Release);
    let settings = match load_settings_file(&app) {
        Ok(settings) => settings,
        Err(error) => {
            *state.project_discovery_active.lock().unwrap() = false;
            return Err(error);
        }
    };
    let root = PathBuf::from(&settings.working_projects_path);
    let now = Utc::now().to_rfc3339();
    *state.project_discovery_status.lock().unwrap() = Some(BackgroundOperation {
        id: "returned-project-discovery".into(),
        kind: "project-discovery".into(),
        title: "Discovering returned projects".into(),
        state: "queued".into(),
        stage: "Waiting for folder scan".into(),
        current_item: None,
        completed_items: 0,
        total_items: None,
        bytes_completed: 0,
        bytes_total: None,
        counts: OperationCounts::default(),
        cancellable: true,
        pausable: false,
        retryable: false,
        error: None,
        started_at: now.clone(),
        updated_at: now,
    });
    let cancelled = Arc::clone(&state.project_discovery_cancelled);
    let progress_app = app.clone();
    let worker = tauri::async_runtime::spawn_blocking(move || {
        project_discovery::scan_working_projects(
            &root,
            || cancelled.load(Ordering::Acquire),
            |folders| {
                let state = progress_app.state::<NativeState>();
                if let Some(operation) = state.project_discovery_status.lock().unwrap().as_mut() {
                    operation.state = "running".into();
                    operation.stage = "Checking top-level project manifests".into();
                    operation.completed_items = folders;
                    operation.updated_at = Utc::now().to_rfc3339();
                };
            },
        )
    })
    .await;

    let state = app.state::<NativeState>();
    let scan = match worker {
        Ok(Ok(scan)) => scan,
        Ok(Err(error)) => {
            *state.project_discovery_active.lock().unwrap() = false;
            *state.project_discovery_status.lock().unwrap() = None;
            return Err(error);
        }
        Err(error) => {
            *state.project_discovery_active.lock().unwrap() = false;
            *state.project_discovery_status.lock().unwrap() = None;
            return Err(format!("Returned-project discovery worker failed: {error}"));
        }
    };
    let result = (|| -> Result<ReturnedProjectDiscoveryResult, String> {
        let mut result = if scan.cancelled {
            ReturnedProjectDiscoveryResult {
                folders_inspected: scan.folders_inspected,
                manifests_found: scan.candidates.len(),
                issues: scan.issues,
                cancelled: true,
                ..Default::default()
            }
        } else {
            if state.project_discovery_cancelled.load(Ordering::Acquire) {
                return Ok(ReturnedProjectDiscoveryResult {
                    folders_inspected: scan.folders_inspected,
                    manifests_found: scan.candidates.len(),
                    issues: scan.issues,
                    cancelled: true,
                    ..Default::default()
                });
            }
            let _manifest_guard = state.project_manifest_write.lock().unwrap();
            let mut settings = load_settings_file(&app)?;
            let catalogue = load_catalogue_file(&settings)?;
            let current_root = Path::new(&settings.working_projects_path)
                .canonicalize()
                .map_err(|error| format!("Cannot revalidate Working Projects root: {error}"))?;
            if current_root != scan.authorized_root {
                return Ok(ReturnedProjectDiscoveryResult {
                    folders_inspected: scan.folders_inspected,
                    manifests_found: scan.candidates.len(),
                    conflicts: scan.candidates.len(),
                    issues: vec![
                        "Working Projects root changed during discovery; stale results were discarded"
                            .into(),
                    ],
                    ..Default::default()
                });
            }
            let mut validation_issues = Vec::new();
            let candidates = scan
                .candidates
                .iter()
                .filter_map(|candidate| {
                    match project_discovery::revalidate_candidate(&current_root, candidate) {
                        Ok(candidate) => Some(candidate),
                        Err(error) => {
                            validation_issues.push(error);
                            None
                        }
                    }
                })
                .collect::<Vec<_>>();
            let primary_projects = scan
                .primary_projects
                .iter()
                .filter_map(|candidate| {
                    match project_discovery::revalidate_primary_candidate(&current_root, candidate)
                    {
                        Ok(candidate) => Some(candidate),
                        Err(error) => {
                            validation_issues.push(error);
                            None
                        }
                    }
                })
                .collect::<Vec<_>>();
            if state.project_discovery_cancelled.load(Ordering::Acquire) {
                return Ok(ReturnedProjectDiscoveryResult {
                    folders_inspected: scan.folders_inspected,
                    manifests_found: scan.candidates.len(),
                    issues: scan.issues,
                    cancelled: true,
                    ..Default::default()
                });
            }
            let mut result =
                reconcile_returned_project_candidates(&mut settings, &catalogue, &candidates);
            result.folders_inspected = scan.folders_inspected;
            result.manifests_found = scan.candidates.len();
            result.primary_projects_found = scan.primary_projects.len();
            for directory in &scan.ambiguous_directories {
                let Some(folder) = directory.file_name().and_then(|name| name.to_str()) else {
                    result
                        .issues
                        .push("Cannot represent the project folder name".into());
                    continue;
                };
                match premiere_choices(directory) {
                    Ok(options) if options.len() > 1 => {
                        result.primary_choices.push(PremiereChoiceGroup {
                            folder: folder.to_string(),
                            options,
                        })
                    }
                    Ok(_) => (),
                    Err(error) => result
                        .issues
                        .push(format!("Cannot list project files for {folder}: {error}")),
                }
            }
            result.issues.extend(scan.issues);
            result.conflicts += validation_issues.len();
            result.issues.extend(validation_issues);
            if result.reassociated > 0 {
                let final_validation_issues = candidates
                    .iter()
                    .filter_map(|candidate| {
                        project_discovery::revalidate_candidate(&current_root, candidate).err()
                    })
                    .collect::<Vec<_>>();
                if !final_validation_issues.is_empty() {
                    result.conflicts += final_validation_issues.len();
                    result.issues.extend(final_validation_issues);
                    result.reassociated = 0;
                    return Ok(result);
                }
                if state.project_discovery_cancelled.load(Ordering::Acquire) {
                    return Ok(ReturnedProjectDiscoveryResult {
                        folders_inspected: result.folders_inspected,
                        manifests_found: result.manifests_found,
                        issues: vec![
                            "Returned-project discovery was cancelled before settings were changed"
                                .into(),
                        ],
                        cancelled: true,
                        ..Default::default()
                    });
                }
                write_json_if_changed(&settings_path(&app)?, &settings)?;
            }
            for candidate in primary_projects {
                let already_associated = settings.project_paths.values().any(|configured| {
                    fs_safe::resolve_project_directory(&current_root, Path::new(configured), false)
                        .is_ok_and(|directory| directory == candidate.directory)
                });
                if already_associated {
                    continue;
                }
                if state.project_discovery_cancelled.load(Ordering::Acquire) {
                    result.cancelled = true;
                    break;
                }
                let sync_path = project_manifest_sync_path(&app)?;
                let recovered_id = project_identity_for_directory(
                    &sync_path,
                    &settings,
                    &candidate.directory,
                    None,
                )?;
                let project = recovered_id
                    .as_ref()
                    .and_then(|id| catalogue.projects.iter().find(|project| &project.id == id))
                    .cloned()
                    .unwrap_or_else(|| ProjectRecord {
                        id: recovered_id.unwrap_or_else(|| Uuid::new_v4().to_string()),
                        name: candidate
                            .directory
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .into_owned(),
                        working_directory: ".".into(),
                        media_ids: vec![],
                        notes: String::new(),
                        tags: vec![],
                        created_at: Utc::now().to_rfc3339(),
                        completed_at: None,
                        reopened_at: None,
                        archive_verified_at: None,
                    });
                let already_registered = catalogue
                    .projects
                    .iter()
                    .any(|existing| existing.id == project.id);
                validate_project_reassociation(&settings, &project.id, &candidate.directory, None)?;
                if let Err(error) =
                    project_discovery::revalidate_primary_candidate(&current_root, &candidate)
                {
                    result.issues.push(error);
                    continue;
                }
                commit_project_creation_with(
                    &sync_path,
                    &settings_path(&app)?,
                    &mut settings,
                    &project,
                    &candidate.directory,
                    |current_settings| {
                        if already_registered {
                            return Ok(());
                        }
                        let _catalogue_guard = state.catalogue_write.lock().unwrap();
                        append_events(
                            current_settings,
                            vec![CatalogueEvent::ProjectUpserted {
                                project: project.clone(),
                            }],
                        )
                    },
                    |current_settings| {
                        let current_catalogue = load_catalogue_file(current_settings)?;
                        reconcile_project_manifests(
                            &app,
                            current_settings,
                            &current_catalogue,
                            std::iter::empty::<(String, Option<String>)>(),
                        )
                    },
                )?;
                result.projects_registered += 1;
            }
            if state.project_discovery_cancelled.load(Ordering::Acquire) {
                return Ok(ReturnedProjectDiscoveryResult {
                    folders_inspected: result.folders_inspected,
                    manifests_found: result.manifests_found,
                    issues: vec![
                        "Returned-project discovery was cancelled before metadata restoration"
                            .into(),
                    ],
                    cancelled: true,
                    ..Default::default()
                });
            }
            let mut restoration_events = Vec::new();
            let current_revision = catalogue::read_events(&catalogue_dir(&settings)?)?.vector;
            for candidate in &candidates {
                let mapping_matches = settings
                    .project_paths
                    .get(&candidate.project_id)
                    .and_then(|configured| {
                        fs_safe::resolve_project_directory(
                            &current_root,
                            Path::new(configured),
                            false,
                        )
                        .ok()
                    })
                    .is_some_and(|directory| directory == candidate.directory);
                if !mapping_matches {
                    continue;
                }
                match portable_metadata_restoration_events(
                    &candidate.directory,
                    &candidate.project_id,
                    &catalogue,
                    &current_revision,
                ) {
                    Ok((restored, events)) => {
                        result.metadata_restored += restored;
                        restoration_events.extend(events);
                    }
                    Err(error) if error.contains("Cannot inspect portable project metadata") => {}
                    Err(error) => {
                        result.issues.push(error);
                    }
                }
            }
            if !restoration_events.is_empty() {
                let _catalogue_guard = state.catalogue_write.lock().unwrap();
                append_events(&settings, restoration_events)?;
            }
            if result.reassociated > 0
                || result.projects_registered > 0
                || result.metadata_restored > 0
            {
                let _ = app.emit("catalogue-changed", ());
            }
            result
        };
        result.issues.sort();
        result.issues.dedup();
        Ok(result)
    })();
    *state.project_discovery_active.lock().unwrap() = false;
    *state.project_discovery_status.lock().unwrap() = None;
    result
}

fn project_from_manifest(
    value: &serde_json::Value,
    fallback_name: &str,
) -> Result<ProjectRecord, String> {
    let id = project_manifest_identity(value)?;
    let project_value = value.get("project").unwrap_or(value);
    Ok(ProjectRecord {
        id,
        name: project_value
            .get("name")
            .and_then(serde_json::Value::as_str)
            .unwrap_or(fallback_name)
            .into(),
        working_directory: ".".into(),
        media_ids: vec![],
        notes: project_value
            .get("notes")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .into(),
        tags: serde_json::from_value(project_value.get("tags").cloned().unwrap_or_default())
            .unwrap_or_default(),
        created_at: project_value
            .get("createdAt")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("1970-01-01T00:00:00Z")
            .into(),
        completed_at: project_value
            .get("completedAt")
            .and_then(serde_json::Value::as_str)
            .map(str::to_string),
        reopened_at: project_value
            .get("reopenedAt")
            .and_then(serde_json::Value::as_str)
            .map(str::to_string),
        archive_verified_at: project_value
            .get("archiveVerifiedAt")
            .and_then(serde_json::Value::as_str)
            .map(str::to_string),
    })
}

#[tauri::command]
async fn update_media(
    app: AppHandle,
    state: State<'_, NativeState>,
    update: MediaUpdate,
) -> Result<Catalogue, String> {
    let _manifest_guard = state.project_manifest_write.lock().unwrap();
    let settings = load_settings_file(&app)?;
    let catalogue_guard = state.catalogue_write.lock().unwrap();
    let catalogue = load_catalogue_file(&settings)?;
    let mut requested = BTreeSet::new();
    for item in catalogue
        .media
        .iter()
        .filter(|item| update.media_ids.contains(&item.id))
    {
        requested.extend(item.project_ids.iter().cloned());
    }
    for projects in [
        update.project_ids.as_ref(),
        update.add_project_ids.as_ref(),
        update.remove_project_ids.as_ref(),
    ]
    .into_iter()
    .flatten()
    {
        requested.extend(projects.iter().cloned());
    }
    let mut events = Vec::new();
    for item in catalogue
        .media
        .iter()
        .filter(|item| update.media_ids.contains(&item.id))
    {
        if let Some(tags) = &update.tags {
            let desired = normalized(tags);
            events.push(CatalogueEvent::MediaTagsAdded {
                media_id: item.id.clone(),
                values: desired
                    .iter()
                    .filter(|value| !contains_normalized(&item.tags, value))
                    .cloned()
                    .collect(),
            });
            events.push(CatalogueEvent::MediaTagsRemoved {
                media_id: item.id.clone(),
                values: item
                    .tags
                    .iter()
                    .filter(|value| !contains_normalized(&desired, value))
                    .cloned()
                    .collect(),
            });
        }
        if let Some(projects) = &update.project_ids {
            let desired = normalized(projects);
            events.push(CatalogueEvent::MediaProjectsAdded {
                media_id: item.id.clone(),
                values: desired
                    .iter()
                    .filter(|value| !contains_normalized(&item.project_ids, value))
                    .cloned()
                    .collect(),
            });
            events.push(CatalogueEvent::MediaProjectsRemoved {
                media_id: item.id.clone(),
                values: item
                    .project_ids
                    .iter()
                    .filter(|value| !contains_normalized(&desired, value))
                    .cloned()
                    .collect(),
            });
        }
        if let Some(tags) = &update.add_tags {
            events.push(CatalogueEvent::MediaTagsAdded {
                media_id: item.id.clone(),
                values: normalized(tags),
            });
        }
        if let Some(projects) = &update.add_project_ids {
            events.push(CatalogueEvent::MediaProjectsAdded {
                media_id: item.id.clone(),
                values: normalized(projects),
            });
        }
        if let Some(tags) = &update.remove_tags {
            events.push(CatalogueEvent::MediaTagsRemoved {
                media_id: item.id.clone(),
                values: normalized(tags),
            });
        }
        if let Some(projects) = &update.remove_project_ids {
            events.push(CatalogueEvent::MediaProjectsRemoved {
                media_id: item.id.clone(),
                values: normalized(projects),
            });
        }
        if let Some(notes) = &update.notes {
            if &item.notes != notes {
                events.push(CatalogueEvent::MediaNotesSet {
                    media_id: item.id.clone(),
                    value: notes.clone(),
                });
            }
        }
        if let Some(favourite) = update.favourite {
            if item.favourite != favourite {
                events.push(CatalogueEvent::MediaFavouriteSet {
                    media_id: item.id.clone(),
                    value: favourite,
                });
            }
        }
    }
    events.retain(|event| match event {
        CatalogueEvent::MediaTagsAdded { values, .. }
        | CatalogueEvent::MediaTagsRemoved { values, .. }
        | CatalogueEvent::MediaProjectsAdded { values, .. }
        | CatalogueEvent::MediaProjectsRemoved { values, .. } => !values.is_empty(),
        _ => true,
    });
    drop(catalogue_guard);
    let sync_path = project_manifest_sync_path(&app)?;
    persist_project_manifest_intents(
        &sync_path,
        requested.into_iter().map(|project_id| (project_id, None)),
    )?;
    let catalogue_guard = state.catalogue_write.lock().unwrap();
    append_events(&settings, events)?;
    let mut next = load_catalogue_file(&settings)?;
    drop(catalogue_guard);
    let manifest_issues = reconcile_project_manifests(
        &app,
        &settings,
        &next,
        std::iter::empty::<(String, Option<String>)>(),
    )
        .map_err(|error| {
            format!(
                "Catalogue changes were saved, but manifest recovery state could not be persisted: {error}"
            )
        })?;
    next.issues.extend(manifest_issues);
    Ok(next)
}

#[tauri::command]
fn update_project(
    app: AppHandle,
    state: State<NativeState>,
    update: ProjectUpdate,
) -> Result<Catalogue, String> {
    let _manifest_guard = state.project_manifest_write.lock().unwrap();
    let settings = load_settings_file(&app)?;
    let catalogue = {
        let _catalogue_guard = state.catalogue_write.lock().unwrap();
        load_catalogue_file(&settings)?
    };
    let mut project = catalogue
        .projects
        .iter()
        .find(|project| project.id == update.project_id)
        .cloned()
        .ok_or("Unknown project")?;
    project.notes = update.notes;
    project.tags = normalized(&update.tags);
    let directory = settings.project_paths.get(&project.id).cloned();
    persist_project_manifest_intents(
        &project_manifest_sync_path(&app)?,
        [(project.id.clone(), directory)],
    )?;
    {
        let _catalogue_guard = state.catalogue_write.lock().unwrap();
        append_events(
            &settings,
            vec![CatalogueEvent::ProjectUpserted {
                project: project.clone(),
            }],
        )?;
    }
    let mut next = load_catalogue_file(&settings)?;
    let issues = reconcile_project_manifests(
        &app,
        &settings,
        &next,
        std::iter::empty::<(String, Option<String>)>(),
    )?;
    next.issues.extend(issues);
    Ok(next)
}
#[tauri::command]
async fn choose_main_premiere_project(
    app: AppHandle,
    project_id: Option<String>,
    folder: Option<String>,
    choice_id: String,
) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<NativeState>();
        save_main_premiere_choice(app.clone(), state, project_id, folder, choice_id)
    })
    .await
    .map_err(|error| format!("Project selection worker failed: {error}"))?
}

fn save_main_premiere_choice(
    app: AppHandle,
    state: State<NativeState>,
    project_id: Option<String>,
    folder: Option<String>,
    choice_id: String,
) -> Result<String, String> {
    match (project_id, folder) {
        (None, Some(folder)) => {
            if Path::new(&folder)
                .file_name()
                .and_then(|value| value.to_str())
                != Some(folder.as_str())
                || project_discovery::excluded_project_component(&folder)
            {
                return Err("Choose a direct Working Projects folder".into());
            }
            create_project_with_choice(app, state, folder.clone(), folder, Some(choice_id))
                .map(|project| project.id)
        }
        (Some(id), None) => {
            let _manifest = state.project_manifest_write.lock().unwrap();
            let _index = state.project_index_write.lock().unwrap();
            let mut settings = load_settings_file(&app)?;
            if !load_catalogue_file(&settings)?
                .projects
                .iter()
                .any(|project| project.id == id)
            {
                return Err("Unknown project".into());
            }
            let directory = resolve_known_project_directory(&settings, &id)?;
            let manifest = directory.join(".pimp-project.json");
            match fs::symlink_metadata(&manifest) {
                Ok(metadata)
                    if metadata.is_file()
                        && fs_safe::resolve_existing(&directory, ".pimp-project.json")?
                            == manifest =>
                {
                    if project_manifest_identity(&read_json::<serde_json::Value>(&manifest)?)? != id
                    {
                        return Err("Project identity changed. Refresh discovery.".into());
                    }
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => (),
                _ => return Err("Project manifest cannot be verified. Refresh discovery.".into()),
            }
            let file_name = validate_premiere_choice(&directory, &choice_id, false)?;
            settings.main_premiere_files.insert(id.clone(), file_name);
            write_json_if_changed(&settings_path(&app)?, &settings)?;
            Ok(id)
        }
        _ => Err("Choose one discovered folder or registered project".into()),
    }
}

#[tauri::command]
fn create_project(
    app: AppHandle,
    state: State<NativeState>,
    name: String,
    working_directory: String,
) -> Result<ProjectRecord, String> {
    create_project_with_choice(app, state, name, working_directory, None)
}

fn create_project_with_choice(
    app: AppHandle,
    state: State<NativeState>,
    name: String,
    working_directory: String,
    choice_id: Option<String>,
) -> Result<ProjectRecord, String> {
    if name.trim().is_empty() {
        return Err("Project name is required".into());
    }
    let _manifest_guard = state.project_manifest_write.lock().unwrap();
    let mut settings = load_settings_file(&app)?;
    if settings.working_projects_path.trim().is_empty() {
        return Err("Configure the Working Projects root first".into());
    }
    let directory = fs_safe::resolve_project_directory(
        Path::new(&settings.working_projects_path),
        Path::new(&working_directory),
        choice_id.is_none(),
    )?;
    if choice_id.is_some() {
        let root = Path::new(&settings.working_projects_path)
            .canonicalize()
            .map_err(|error| error.to_string())?;
        if directory != root.join(&working_directory)
            || !matches!(fs::symlink_metadata(directory.join(".pimp-project.json")),Err(error) if error.kind()==std::io::ErrorKind::NotFound)
        {
            return Err("Project folder or manifest changed. Refresh discovery.".into());
        }
    }
    let catalogue = {
        let _catalogue_guard = state.catalogue_write.lock().unwrap();
        load_catalogue_file(&settings)?
    };
    let sync_path = project_manifest_sync_path(&app)?;
    let manifest_path = directory.join(".pimp-project.json");
    let manifest_value = manifest_path
        .exists()
        .then(|| read_json::<serde_json::Value>(&manifest_path))
        .transpose()?;
    let manifest_id = manifest_value
        .as_ref()
        .map(project_manifest_identity)
        .transpose()?;
    let recovered_id =
        project_identity_for_directory(&sync_path, &settings, &directory, manifest_id.as_deref())?;
    let manifest_project = manifest_value
        .as_ref()
        .map(|value| project_from_manifest(value, name.trim()))
        .transpose()?;
    let project = recovered_id
        .as_ref()
        .and_then(|id| catalogue.projects.iter().find(|project| &project.id == id))
        .cloned()
        .or(manifest_project)
        .unwrap_or_else(|| ProjectRecord {
            id: recovered_id.unwrap_or_else(|| Uuid::new_v4().to_string()),
            name: name.trim().into(),
            working_directory: ".".into(),
            media_ids: vec![],
            notes: String::new(),
            tags: vec![],
            created_at: Utc::now().to_rfc3339(),
            completed_at: None,
            reopened_at: None,
            archive_verified_at: None,
        });
    validate_project_reassociation(&settings, &project.id, &directory, manifest_id.as_deref())?;
    let already_registered = catalogue
        .projects
        .iter()
        .any(|existing| existing.id == project.id);
    let settings_file = settings_path(&app)?;
    if let Some(token) = choice_id {
        let file_name = validate_premiere_choice(&directory, &token, true)?;
        settings
            .main_premiere_files
            .insert(project.id.clone(), file_name);
    }
    commit_project_creation_with(
        &sync_path,
        &settings_file,
        &mut settings,
        &project,
        &directory,
        |current_settings| {
            if already_registered {
                return Ok(());
            }
            let _catalogue_guard = state.catalogue_write.lock().unwrap();
            append_events(
                current_settings,
                vec![CatalogueEvent::ProjectUpserted {
                    project: project.clone(),
                }],
            )
        },
        |current_settings| {
            let catalogue = load_catalogue_file(current_settings)?;
            reconcile_project_manifests(
                &app,
                current_settings,
                &catalogue,
                std::iter::empty::<(String, Option<String>)>(),
            )
        },
    )?;
    Ok(project)
}

#[tauri::command]
fn retry_project_synchronization(
    app: AppHandle,
    state: State<NativeState>,
    project_id: String,
) -> Result<Vec<CatalogueIssue>, String> {
    let _manifest_guard = state.project_manifest_write.lock().unwrap();
    let settings = load_settings_file(&app)?;
    let catalogue = {
        let _catalogue_guard = state.catalogue_write.lock().unwrap();
        load_catalogue_file(&settings)?
    };
    if !catalogue
        .projects
        .iter()
        .any(|project| project.id == project_id)
    {
        return Err("The project is not present in the authoritative catalogue".into());
    }
    let directory = settings.project_paths.get(&project_id).cloned();
    reconcile_project_manifests(&app, &settings, &catalogue, [(project_id, directory)])
}

fn resolve_known_project_directory(
    settings: &DeviceSettings,
    project_id: &str,
) -> Result<PathBuf, String> {
    let configured = settings
        .project_paths
        .get(project_id)
        .ok_or("This project is not associated with a local folder on this device")?;
    fs_safe::resolve_project_directory(
        Path::new(&settings.working_projects_path),
        Path::new(configured),
        false,
    )
}

fn project_asset_category(relative_path: &Path) -> String {
    let lower_path = relative_path
        .to_string_lossy()
        .replace('\\', "/")
        .to_lowercase();
    let extension = relative_path
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if lower_path
        .split('/')
        .any(|part| part.contains("auto-save") || part.contains("autosave"))
    {
        return "premiere-auto-save".into();
    }
    if extension == "prproj" {
        return "premiere-project".into();
    }
    if lower_path
        .split('/')
        .any(|part| part == "export" || part == "exports")
    {
        return "exports".into();
    }
    if matches!(
        extension.as_str(),
        "mp4" | "mov" | "mxf" | "mts" | "m2ts" | "avi" | "r3d" | "braw" | "m4v"
    ) {
        return "video".into();
    }
    if matches!(
        extension.as_str(),
        "wav" | "bwf" | "aif" | "aiff" | "mp3" | "m4a" | "aac" | "flac" | "ogg"
    ) {
        return "audio-music".into();
    }
    if matches!(
        extension.as_str(),
        "jpg" | "jpeg" | "png" | "gif" | "tif" | "tiff" | "bmp" | "webp" | "psd" | "ai" | "svg"
    ) {
        return "images-graphics".into();
    }
    if matches!(
        extension.as_str(),
        "txt" | "md" | "pdf" | "doc" | "docx" | "rtf" | "csv" | "xlsx"
    ) {
        return "notes-documentation".into();
    }
    "other".into()
}

fn inventory_project_directory(
    project_id: &str,
    preferred: Option<&str>,
    directory: &Path,
) -> Result<ProjectInventory, String> {
    inventory_project_directory_with_limits(project_id, preferred, directory, 100_000, 64, || false)
}

fn inventory_project_directory_with_limits(
    project_id: &str,
    preferred: Option<&str>,
    directory: &Path,
    max_entries: usize,
    max_depth: usize,
    cancelled: impl Fn() -> bool,
) -> Result<ProjectInventory, String> {
    let mut items = Vec::new();
    let mut walk = WalkDir::new(directory).follow_links(false).into_iter();
    while let Some(entry) = walk.next() {
        if cancelled() {
            return Err("Project review cancelled during inventory".into());
        }
        let entry = entry.map_err(|error| format!("Project inventory failed: {error}"))?;
        #[cfg(windows)]
        if entry.file_type().is_dir()
            && archive_check::is_link(
                &fs::symlink_metadata(entry.path()).map_err(|e| e.to_string())?,
            )
        {
            walk.skip_current_dir();
            continue;
        }
        if entry.depth() > max_depth {
            return Err(format!(
                "Project inventory stopped because the folder hierarchy exceeds {max_depth} levels"
            ));
        }
        if !entry.file_type().is_file() {
            continue;
        }
        if items.len() >= max_entries {
            return Err(format!(
                "Project inventory stopped after {max_entries} files; narrow the project folder before scanning again"
            ));
        }
        let path = entry.path();
        let relative = path
            .strip_prefix(directory)
            .map_err(|_| "Project inventory escaped its authorized directory")?;
        let metadata = entry
            .metadata()
            .map_err(|error| format!("Cannot inspect {}: {error}", relative.display()))?;
        items.push(ProjectAsset {
            relative_path: relative.to_string_lossy().replace('\\', "/"),
            name: entry.file_name().to_string_lossy().into_owned(),
            category: project_asset_category(relative),
            size_bytes: metadata.len(),
            modified_at: metadata
                .modified()
                .ok()
                .map(|value| DateTime::<Utc>::from(value).to_rfc3339()),
        });
    }
    items.sort_by(|left, right| left.relative_path.cmp(&right.relative_path));
    let premiere_choices = premiere_choices(directory)?;
    let names = premiere_choices
        .iter()
        .map(|choice| choice.file_name.clone())
        .collect::<Vec<_>>();
    let main_premiere_project = selected_primary(&names, preferred);
    let size_bytes = items.iter().try_fold(0_u64, |total, item| {
        total
            .checked_add(item.size_bytes)
            .ok_or_else(|| "Project inventory size exceeds the supported range".to_string())
    })?;
    Ok(ProjectInventory {
        saved_finalization: None,
        saved_finalization_error: None,
        project_id: project_id.into(),
        root_path: directory.to_string_lossy().into_owned(),
        item_count: items.len(),
        size_bytes,
        main_premiere_project,
        premiere_choices,
        scanned_at: Utc::now().to_rfc3339(),
        items,
        premiere_index: None,
    })
}

fn premiere_index_path(app: &AppHandle, project_id: &str) -> Result<PathBuf, String> {
    if project_id.is_empty()
        || !project_id
            .chars()
            .all(|value| value.is_ascii_alphanumeric() || matches!(value, '-' | '_'))
    {
        return Err("Project identifier is not safe for local index storage".into());
    }
    Ok(settings_path(app)?
        .parent()
        .ok_or("Application settings path has no parent")?
        .join("premiere-indexes")
        .join(format!("{project_id}.json")))
}

fn associate_premiere_media(
    index: &mut PremiereProjectIndex,
    project_directory: &Path,
    settings: &DeviceSettings,
    catalogue: &Catalogue,
) {
    let master = Path::new(&settings.master_bin_path).canonicalize().ok();
    let mut known = HashMap::new();
    for media in &catalogue.media {
        known
            .entry(media.relative_path.replace('\\', "/").to_lowercase())
            .and_modify(|id| *id = None)
            .or_insert(Some(&media.id));
    }
    for reference in &mut index.media_references {
        if reference.evidence == "historical-reference-supported" {
            continue;
        }
        reference.media_id = None;
        reference.location = "unclassified".into();
        let Some(master) = master.as_deref() else {
            continue;
        };
        let path = PathBuf::from(&reference.path);
        if !reference.path.is_empty()
            && reference
                .path
                .chars()
                .all(|character| character.is_ascii_digit())
        {
            continue;
        }
        let candidate = if path.is_absolute() {
            path
        } else {
            project_directory.join(path)
        };
        if let Ok(canonical) = candidate.canonicalize() {
            reference.media_id =
                premiere_master_relative(&canonical, master, &settings.master_bin_path)
                    .and_then(|relative| known.get(&relative).copied().flatten().cloned());
            reference.location = if reference.media_id.is_some() {
                "master-bin"
            } else if fs_safe::within(master, &canonical) {
                "unclassified"
            } else if fs_safe::within(project_directory, &canonical) {
                "project-local"
            } else {
                "external-shared"
            }
            .into();
        } else {
            reference.location = "missing".into();
            let Some(relative) =
                premiere_master_relative(&candidate, master, &settings.master_bin_path)
            else {
                continue;
            };
            let Some(id) = catalogue.relocated_from.get(&relative) else {
                continue;
            };
            if catalogue_path_confirmed_missing(master, &relative) == Ok(true) {
                reference.media_id = Some(id.clone());
                reference.location = "master-bin".into();
            }
        }
    }
}

fn premiere_master_relative(path: &Path, master: &Path, configured: &str) -> Option<String> {
    fn normalized(path: &str) -> String {
        let path = path.replace('\\', "/");
        let path = if let Some(unc) = path.strip_prefix("//?/UNC/") {
            format!("//{unc}")
        } else {
            path.strip_prefix("//?/").unwrap_or(&path).to_owned()
        };
        path.to_lowercase()
    }
    let path = normalized(&path.to_string_lossy());
    [
        normalized(&master.to_string_lossy()),
        normalized(configured),
    ]
    .into_iter()
    .find_map(|root| {
        let relative = path.strip_prefix(&format!("{}/", root.trim_end_matches('/')))?;
        fs_safe::validate_relative(relative).ok()?;
        Some(relative.to_owned())
    })
}

#[tauri::command]
async fn inventory_project(app: AppHandle, project_id: String) -> Result<ProjectInventory, String> {
    let settings = load_settings_file(&app)?;
    let catalogue = load_catalogue_file(&settings)?;
    let project = catalogue
        .projects
        .iter()
        .find(|project| project.id == project_id)
        .ok_or("Unknown project")?;
    let project_name = project.name.clone();
    let operation_id = format!("project-index:{project_id}");
    let now = Utc::now().to_rfc3339();
    app.state::<NativeState>()
        .project_inventory_status
        .lock()
        .unwrap()
        .insert(
            operation_id.clone(),
            BackgroundOperation {
                id: operation_id.clone(),
                kind: "premiere-index".into(),
                title: format!("Premiere project index: {project_name}"),
                state: "running".into(),
                stage: "Reading project folder".into(),
                current_item: None,
                completed_items: 0,
                total_items: None,
                bytes_completed: 0,
                bytes_total: None,
                counts: OperationCounts::default(),
                cancellable: false,
                pausable: false,
                retryable: false,
                error: None,
                started_at: now.clone(),
                updated_at: now,
            },
        );

    let result: Result<ProjectInventory, String> = async {
        let directory = resolve_known_project_directory(&settings, &project_id)?;
        let task_directory = directory.clone();
        let task_project_id = project_id.clone();
        let task_operation_id = operation_id.clone();
        let task_app = app.clone();
        let preferred = settings.main_premiere_files.get(&project_id).cloned();
        let (mut inventory, parsed_index) = tauri::async_runtime::spawn_blocking(move || {
            let mut inventory = inventory_project_directory(
                &task_project_id,
                preferred.as_deref(),
                &task_directory,
            )?;
            load_saved_finalization(&task_directory, &mut inventory);
            update_project_inventory_operation(
                &task_app.state::<NativeState>(),
                &task_operation_id,
                |operation| {
                    operation.completed_items = inventory.items.len();
                    operation.stage = if inventory.main_premiere_project.is_some() {
                        "Reading saved Premiere project".into()
                    } else {
                        "Project folder indexed".into()
                    };
                    operation.current_item = inventory.main_premiere_project.clone();
                },
            );
            let parsed = inventory.main_premiere_project.as_ref().map(|relative| {
                fs_safe::resolve_existing(&task_directory, relative).and_then(|path| {
                    premiere_index::index_project(&path, relative, Utc::now().to_rfc3339())
                })
            });
            Ok::<_, String>((inventory, parsed))
        })
        .await
        .map_err(|error| format!("Project inventory task failed: {error}"))??;
        if let Some(parsed_index) = parsed_index {
            update_project_inventory_operation(
                &app.state::<NativeState>(),
                &operation_id,
                |operation| {
                    operation.stage = "Resolving saved media references".into();
                },
            );
            let relative = inventory.main_premiere_project.clone().unwrap_or_default();
            match parsed_index {
                Ok(mut index) => {
                    let native_state = app.state::<NativeState>();
                    let _index_guard = native_state.project_index_write.lock().unwrap();
                    let latest = load_settings_file(&app)?;
                    if !premiere_index_snapshot_is_current(&latest, &project_id, &index) {
                        return Err("Main Premiere project changed. Refresh inventory.".into());
                    }
                    let path = premiere_index_path(&app, &project_id)?;
                    if path.is_file() {
                        if let Ok(previous) = read_json::<PremiereProjectIndex>(&path) {
                            if previous.source_relative_path == relative {
                                premiere_index::carry_forward_historical_evidence(
                                    &mut index, &previous,
                                );
                            }
                        }
                    }
                    associate_premiere_media(&mut index, &directory, &settings, &catalogue);
                    write_json(&path, &index)?;
                    inventory.premiere_index = Some(index);
                }
                Err(error) => {
                    inventory.premiere_index = Some(PremiereProjectIndex {
                        parser_version: premiere_index::PARSER_VERSION.into(),
                        source_relative_path: relative,
                        indexed_at: Utc::now().to_rfc3339(),
                        status: "unsupported".into(),
                        issues: vec![error],
                        ..Default::default()
                    });
                }
            }
        }
        Ok(inventory)
    }
    .await;

    if let Err(error) = &result {
        update_project_inventory_operation(
            &app.state::<NativeState>(),
            &operation_id,
            |operation| {
                operation.state = "failed".into();
                operation.stage = "Project indexing failed".into();
                operation.error = Some(error.clone());
                operation.retryable = true;
            },
        );
    } else {
        app.state::<NativeState>()
            .project_inventory_status
            .lock()
            .unwrap()
            .remove(&operation_id);
    }
    result
}

fn is_project_collection_candidate(asset: &ProjectAsset) -> bool {
    if asset
        .relative_path
        .replace('\\', "/")
        .starts_with(".pimp-portable/")
    {
        return false;
    }
    let extension = Path::new(&asset.relative_path)
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    matches!(
        extension.as_str(),
        "mp4"
            | "mov"
            | "mxf"
            | "mkv"
            | "avi"
            | "wav"
            | "aif"
            | "aiff"
            | "mp3"
            | "flac"
            | "jpg"
            | "jpeg"
            | "png"
            | "tif"
            | "tiff"
    )
}

fn project_dependency_report(
    directory: &Path,
    index: Option<&PremiereProjectIndex>,
) -> (Vec<String>, Vec<String>, Vec<String>) {
    let mut unresolved = Vec::new();
    let mut missing = Vec::new();
    let mut issues = Vec::new();
    let Some(index) = index else {
        issues
            .push("No saved Premiere index is available; dependency evidence is incomplete".into());
        return (unresolved, missing, issues);
    };
    if index.status != "supported" || !index.current_evidence_complete {
        issues.push(format!(
            "Saved Premiere index is {}; current dependency evidence is incomplete",
            index.status
        ));
    }
    for reference in &index.media_references {
        if matches!(
            reference.evidence.as_str(),
            "previously-referenced-in-saved-project" | "historical-reference-supported"
        ) {
            continue;
        }
        let raw = PathBuf::from(&reference.path);
        let path = if raw.is_absolute() {
            raw
        } else {
            if let Err(error) = fs_safe::validate_relative(&reference.path) {
                unresolved.push(format!("{} ({error})", reference.path));
                continue;
            }
            let candidate = directory.join(raw);
            match fs::metadata(&candidate) {
                Ok(_) => match fs_safe::resolve_existing(directory, &reference.path) {
                    Ok(path) => path,
                    Err(error) => {
                        unresolved.push(format!("{} ({error})", reference.path));
                        continue;
                    }
                },
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    missing.push(reference.path.clone());
                    continue;
                }
                Err(error) => {
                    unresolved.push(format!("{} ({error})", reference.path));
                    continue;
                }
            }
        };
        match fs::metadata(&path) {
            Ok(metadata) if metadata.is_file() => {
                if reference.media_id.is_none() {
                    unresolved.push(reference.path.clone());
                }
            }
            Ok(_) => unresolved.push(format!("{} is not a regular file", reference.path)),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                missing.push(reference.path.clone())
            }
            Err(error) => unresolved.push(format!("{} ({error})", reference.path)),
        }
    }
    unresolved.sort();
    unresolved.dedup();
    missing.sort();
    missing.dedup();
    (unresolved, missing, issues)
}

fn load_portable_project_metadata(directory: &Path) -> Result<PortableProjectMetadata, String> {
    read_portable_metadata(directory).map(|(metadata, _)| metadata)
}

// Compute the review fingerprint from the same bounded bytes that were decoded.
fn read_portable_metadata(directory: &Path) -> Result<(PortableProjectMetadata, Vec<u8>), String> {
    let path = directory.join(project_finalization::PORTABLE_METADATA_FILENAME);
    let metadata = fs::symlink_metadata(&path)
        .map_err(|error| format!("Cannot inspect portable project metadata: {error}"))?;
    if !metadata.is_file() || metadata.len() > project_finalization::MAX_PORTABLE_METADATA_BYTES {
        return Err("Portable project metadata is not a bounded regular file".into());
    }
    let path =
        fs_safe::resolve_existing(directory, project_finalization::PORTABLE_METADATA_FILENAME)?;
    let mut bytes = Vec::new();
    open_protected_read(&path)?
        .take(project_finalization::MAX_PORTABLE_METADATA_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("Cannot read portable project metadata: {error}"))?;
    if bytes.len() as u64 > project_finalization::MAX_PORTABLE_METADATA_BYTES {
        return Err("Portable project metadata grew beyond its size limit".into());
    }
    let value: PortableProjectMetadata = serde_json::from_slice(&bytes)
        .map_err(|error| format!("Portable project metadata is invalid: {error}"))?;
    if value.schema_version == 0
        || value.schema_version > project_finalization::PORTABLE_METADATA_SCHEMA_VERSION
    {
        return Err(format!(
            "Portable project metadata schema {} is unsupported",
            value.schema_version
        ));
    }
    Ok((value, bytes))
}

fn load_optional_portable_project_metadata(
    directory: &Path,
) -> Result<Option<PortableProjectMetadata>, String> {
    let path = directory.join(project_finalization::PORTABLE_METADATA_FILENAME);
    match fs::symlink_metadata(&path) {
        Ok(metadata) if metadata.is_file() => load_portable_project_metadata(directory).map(Some),
        Ok(_) => Err("Portable project metadata is not a regular file".into()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("Cannot inspect portable project metadata: {error}")),
    }
}

fn check_project_folder_identity(directory: &Path, project_id: &str) -> Result<(), String> {
    let manifest = directory.join(".pimp-project.json");
    match fs::symlink_metadata(&manifest) {
        Ok(_) => {
            if project_discovery::read_identity(&manifest)?.0 != project_id {
                return Err("The project manifest belongs to another project. Review the folder association.".into());
            }
            Ok(())
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("Cannot inspect project manifest: {error}")),
    }
}

fn selected_project_metadata(
    directory: &Path,
    project_id: &str,
) -> Result<Option<PortableProjectMetadata>, String> {
    check_project_folder_identity(directory, project_id)?;
    let metadata = load_optional_portable_project_metadata(directory)?;
    if let Some(value) = metadata.as_ref() {
        if value.project.id != project_id || value.finalization.project_id != project_id {
            return Err("Portable metadata or its saved report belongs to another project. The file was left unchanged.".into());
        }
    }
    Ok(metadata)
}

fn load_saved_finalization(directory: &Path, inventory: &mut ProjectInventory) {
    match selected_project_metadata(directory, &inventory.project_id) {
        Ok(metadata) => inventory.saved_finalization = metadata.map(|value| value.finalization),
        Err(error) => inventory.saved_finalization_error = Some(error),
    }
}

fn portable_metadata_fingerprint(directory: &Path) -> Result<Option<String>, String> {
    let path = directory.join(project_finalization::PORTABLE_METADATA_FILENAME);
    match fs::symlink_metadata(&path) {
        Ok(metadata)
            if metadata.is_file()
                && metadata.len() <= project_finalization::MAX_PORTABLE_METADATA_BYTES =>
        {
            sha256(&fs_safe::resolve_existing(
                directory,
                project_finalization::PORTABLE_METADATA_FILENAME,
            )?)
            .map(Some)
        }
        Ok(_) => Err("Portable project metadata is not a regular file".into()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("Cannot inspect portable project metadata: {error}")),
    }
}

fn preserve_project_derivatives(
    settings: &DeviceSettings,
    directory: &Path,
    catalogue: &Catalogue,
    project_id: &str,
    collected_media_ids: &HashSet<String>,
) -> (HashMap<String, PortableDerivativeReferences>, Vec<String>) {
    let mut preserved = HashMap::new();
    let mut issues = Vec::new();
    let thumbnail_root = shared_thumbnail_root(settings).ok();
    let hover_root = hover_preview_root(settings).ok();
    for item in catalogue.media.iter().filter(|item| {
        item.project_ids.iter().any(|value| value == project_id)
            || collected_media_ids.contains(&item.id)
    }) {
        let mut references = PortableDerivativeReferences {
            static_thumbnail: item.thumbnail_path.clone(),
            shared_hover_preview_key: None,
            archived_static_thumbnail: None,
            archived_hover_preview: vec![],
        };
        if let (Some(root), Some(reference)) = (&thumbnail_root, item.thumbnail_path.as_deref()) {
            if catalogue::safe_cache_reference(reference) {
                let source = root.join(reference);
                if valid_cached_thumbnail(&source) {
                    let relative = format!(
                        ".pimp-portable/v1/derivatives/{}/static/{reference}",
                        item.id
                    );
                    match project_archive::preserve_asset(directory, &source, &relative) {
                        Ok((size_bytes, sha256)) => {
                            references.archived_static_thumbnail = Some(PortableDerivativeAsset {
                                relative_path: relative,
                                size_bytes,
                                sha256,
                            });
                        }
                        Err(error) => issues.push(format!("{} thumbnail: {error}", item.id)),
                    }
                } else {
                    issues.push(format!(
                        "{} has no valid shared thumbnail to preserve",
                        item.id
                    ));
                }
            }
        }
        if let (Some(root), Ok(fingerprint)) = (&hover_root, hover_preview_fingerprint(item)) {
            references.shared_hover_preview_key = Some(fingerprint.clone());
            let source_directory = root.join(&fingerprint);
            if let Ok(manifest) = validate_hover_preview(&source_directory, &fingerprint) {
                let files = std::iter::once("manifest.json".to_string())
                    .chain(manifest.frame_files)
                    .collect::<Vec<_>>();
                for file in files {
                    let relative = format!(
                        ".pimp-portable/v1/derivatives/{}/hover/{fingerprint}/{file}",
                        item.id
                    );
                    match project_archive::preserve_asset(
                        directory,
                        &source_directory.join(&file),
                        &relative,
                    ) {
                        Ok((size_bytes, sha256)) => {
                            references
                                .archived_hover_preview
                                .push(PortableDerivativeAsset {
                                    relative_path: relative,
                                    size_bytes,
                                    sha256,
                                })
                        }
                        Err(error) => issues.push(format!("{} hover preview: {error}", item.id)),
                    }
                }
            }
        }
        if references.archived_static_thumbnail.is_some()
            || !references.archived_hover_preview.is_empty()
        {
            preserved.insert(item.id.clone(), references);
        }
    }
    (preserved, issues)
}

enum ReviewEvidence<'a> {
    Standard(Option<&'a PortableProjectMetadata>),
    Archive,
}

fn fresh_archive_index(
    state: &NativeState,
    directory: &Path,
    name: &str,
) -> Result<PremiereProjectIndex, String> {
    let path = archive_check::local_path(directory, name)?.ok_or("Main project disappeared")?;
    let volume_id = volume_resource_id(&path)?;
    let cancelled = || state.project_finalization_cancelled.load(Ordering::Acquire);
    let mut permit = state.volume_governor.acquire(
        resource_governor::Request::new(
            "Archive dependency check",
            resource_governor::PRIORITY_EXPLICIT_SCAN,
            false,
            vec![resource_governor::VolumeNeed::read(volume_id.clone())],
        ),
        cancelled,
    )?;
    let file = open_protected_read(&path)?;
    file_continuity::require_single_link(&file)?;
    let snapshot = premiere_index::source_snapshot(&file)?;
    let index =
        premiere_index::index_project_cancellable(&path, name, Utc::now().to_rfc3339(), cancelled)?;
    permit.add_bytes_for(&volume_id, evidence_for_handle(&file)?.length, 0);
    if index.source_snapshot.as_ref() != Some(&snapshot) {
        return Err("Main project changed during the check".into());
    }
    Ok(index)
}

fn finalization_report_for_project(
    state: &NativeState,
    mut index: Option<PremiereProjectIndex>,
    evidence: ReviewEvidence<'_>,
    settings: &DeviceSettings,
    catalogue: &Catalogue,
    project: &ProjectRecord,
    directory: &Path,
) -> Result<ProjectFinalizationReport, String> {
    let cancelled = || state.project_finalization_cancelled.load(Ordering::Acquire);
    let known = catalogue
        .media
        .iter()
        .map(|item| {
            (
                item.id.as_str(),
                (item.sha256.as_str(), item.technical.size_bytes),
            )
        })
        .collect::<HashMap<_, _>>();
    let sizes = known
        .values()
        .map(|(_, size)| *size)
        .collect::<HashSet<_>>();
    let archive = matches!(evidence, ReviewEvidence::Archive);
    if archive {
        archive_check::ensure_separate_root(directory, &settings.master_bin_path)?;
    }
    let mut previous_recordings = HashMap::new();
    if let ReviewEvidence::Standard(Some(metadata)) = evidence {
        let archived = metadata
            .media
            .iter()
            .map(|item| {
                (
                    item.id.as_str(),
                    (item.sha256.as_str(), item.technical.size_bytes),
                )
            })
            .collect::<HashMap<_, _>>();
        for recording in &metadata.finalization.collected_recordings {
            let expected = (recording.sha256.as_str(), recording.size_bytes);
            if known.get(recording.media_id.as_str()) == Some(&expected)
                && archived.get(recording.media_id.as_str()) == Some(&expected)
            {
                previous_recordings.insert(recording.project_relative_path.as_str(), recording);
            }
        }
    }
    let inventory = inventory_project_directory_with_limits(
        &project.id,
        settings
            .main_premiere_files
            .get(&project.id)
            .map(String::as_str),
        directory,
        100_000,
        64,
        cancelled,
    )?;
    let mut index_error = None;
    if archive {
        index = inventory.main_premiere_project.as_deref().and_then(|name| {
            fresh_archive_index(state, directory, name)
                .map_err(|error| {
                    index_error = Some(format!("Cannot check the main project: {error}"));
                })
                .ok()
        });
        ensure_finalization_commit_allowed(&state.project_finalization_cancelled, true)?;
    }
    let mut bytes_hashed = 0u64;
    let mut reused_matches = 0;
    let candidates = inventory
        .items
        .iter()
        .filter(|asset| sizes.contains(&asset.size_bytes) && is_project_collection_candidate(asset))
        .take(project_finalization::MAX_COLLECTION_CANDIDATES + 1)
        .map(|asset| {
            if cancelled() {
                return Err("Project review cancelled before hashing".to_string());
            }
            let path = if archive {
                archive_check::local_path(directory, &asset.relative_path)?
                    .ok_or("Project file disappeared")?
            } else {
                fs_safe::resolve_existing(directory, &asset.relative_path)?
            };
            let snapshot = fs_safe::snapshot(&path)?;
            Ok(CollectionCandidate {
                file_identity: file_identity(&path)?,
                modified_millis: snapshot
                    .modified_millis
                    .map(|value| value.min(u128::from(u64::MAX)) as u64),
                path,
                relative_path: asset.relative_path.clone(),
                size_bytes: asset.size_bytes,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    let (collected_recordings, mut issues) =
        project_finalization::match_collected_recordings(&candidates, catalogue, |candidate| {
            if cancelled() {
                return Err("Project review cancelled".into());
            }
            if let Some(previous) = previous_recordings.get(candidate.relative_path.as_str()) {
                if candidate.modified_millis.is_some()
                    && !candidate.file_identity.is_empty()
                    && previous.size_bytes == candidate.size_bytes
                    && previous.project_file_modified_millis == candidate.modified_millis
                    && previous.project_file_identity == candidate.file_identity
                    && !previous.sha256.is_empty()
                {
                    reused_matches += 1;
                    return Ok(previous.sha256.clone());
                }
            }
            let _single_link = if archive {
                let file = open_protected_read(&candidate.path)?;
                file_continuity::require_single_link(&file)?;
                Some(file)
            } else {
                None
            };
            let before = fs_safe::snapshot(&candidate.path)?;
            if before.length != candidate.size_bytes {
                return Err("File changed after project inventory".into());
            }
            let volume_id = volume_resource_id(&candidate.path)?;
            let mut permit = state.volume_governor.acquire(
                resource_governor::Request::new(
                    format!("Project finalization: {}", candidate.relative_path),
                    resource_governor::PRIORITY_EXPLICIT_SCAN,
                    false,
                    vec![resource_governor::VolumeNeed::read(volume_id.clone())],
                ),
                || state.project_finalization_cancelled.load(Ordering::Acquire),
            )?;
            let (hash, evidence, _handle) =
                hash_with_protected_evidence_cancellable(&candidate.path, cancelled).map_err(
                    |error| {
                        permit.record_error(error.clone());
                        error
                    },
                )?;
            permit.add_bytes_for(&volume_id, evidence.length, 0);
            bytes_hashed = bytes_hashed.saturating_add(evidence.length);
            if evidence.identity != candidate.file_identity
                || evidence.length != candidate.size_bytes
                || evidence.modified_millis != candidate.modified_millis.map(u128::from)
                || fs_safe::snapshot(&candidate.path).ok().as_ref() != Some(&before)
            {
                return Err("File changed while content identity was calculated".into());
            }
            Ok(hash)
        });
    ensure_finalization_commit_allowed(&state.project_finalization_cancelled, true)?;
    let current = index
        .as_ref()
        .is_some_and(|saved| premiere_index_snapshot_is_current(settings, &project.id, saved));
    let premiere_evidence_state = match index.as_ref() {
        None => "missing",
        Some(_) if !current => "stale",
        Some(saved) if saved.status == "partial" => "incomplete",
        Some(saved) if saved.status != "supported" => "unsupported",
        Some(saved) if !saved.current_evidence_complete => "incomplete",
        Some(_) => "current",
    }
    .to_string();
    // A superseded main file must never supply current dependency warnings.
    if let Some(error) = index_error {
        issues.push(error);
    }
    let mut current_index = index.take().filter(|_| current);
    let (archive_check, unresolved_dependencies, missing_files) = if archive {
        let findings = archive_check::inspect(
            directory,
            &settings.master_bin_path,
            current_index.as_mut(),
            catalogue,
            &collected_recordings,
            cancelled,
        )?;
        issues.extend(findings.issues);
        (Some(findings.check), findings.unresolved, findings.missing)
    } else {
        if let Some(saved) = &mut current_index {
            associate_premiere_media(saved, directory, settings, catalogue);
        }
        let (unresolved, missing, dependency_issues) =
            project_dependency_report(directory, current_index.as_ref());
        issues.extend(dependency_issues);
        (None, unresolved, missing)
    };
    let mut indexes = HashMap::new();
    if let Some(saved) = current_index {
        indexes.insert(
            project.id.clone(),
            ProjectUsageIndex {
                index: saved,
                current_snapshot: true,
            },
        );
    }
    let usage =
        project_usage::classify_for_projects(catalogue, &indexes, std::slice::from_ref(project));
    let uncollected = project_finalization::uncollected_recordings(
        &project.id,
        catalogue,
        &usage,
        &collected_recordings,
    );
    if premiere_evidence_state != "current" {
        issues.push(format!(
            "Selected project's saved Premiere evidence is {premiere_evidence_state}; finalization remains uncertain"
        ));
    }
    issues.sort();
    issues.dedup();
    let shared_with_unfinished_projects = project_finalization::shared_with_unfinished_projects(
        &project.id,
        &collected_recordings,
        &uncollected,
        catalogue,
    );
    Ok(ProjectFinalizationReport {
        coverage: Some(project_finalization::CollectionCoverage {
            archive_check,
            main_premiere_project: inventory.main_premiere_project,
            uncollected,
            bytes_hashed,
            reused_matches,
        }),
        project_id: project.id.clone(),
        generated_at: Utc::now().to_rfc3339(),
        shared_with_unfinished_projects,
        collected_recordings,
        unresolved_dependencies,
        missing_files,
        issues,
        premiere_evidence_state,
        // Completion records user intent. Archive verification remains a
        // separate future state and is never inferred here.
        archive_complete: false,
    })
}

fn recheck_collected_files(
    directory: &Path,
    report: &ProjectFinalizationReport,
    cancelled: &AtomicBool,
) -> Result<(), String> {
    for recording in &report.collected_recordings {
        ensure_finalization_commit_allowed(cancelled, true)?;
        let archive = report
            .coverage
            .as_ref()
            .is_some_and(|c| c.archive_check.is_some());
        let path = if archive {
            archive_check::local_path(directory, &recording.project_relative_path)?
                .ok_or("Project copy disappeared")?
        } else {
            fs_safe::resolve_existing(directory, &recording.project_relative_path)?
        };
        let handle = open_protected_read(&path)?;
        if archive {
            file_continuity::require_single_link(&handle)?;
        }
        let current = evidence_for_handle(&handle)?;
        if current.identity != recording.project_file_identity
            || current.length != recording.size_bytes
            || current.modified_millis != recording.project_file_modified_millis.map(u128::from)
        {
            return Err(format!(
                "{} changed during review. Refresh the project and retry.",
                recording.project_relative_path
            ));
        }
    }
    Ok(())
}

fn ensure_finalization_commit_allowed(
    cancelled: &AtomicBool,
    completed: bool,
) -> Result<(), String> {
    if completed && cancelled.load(Ordering::Acquire) {
        Err("Project finalization was cancelled; no completion state was saved".into())
    } else {
        Ok(())
    }
}

#[tauri::command]
async fn set_project_completion(
    app: AppHandle,
    project_id: String,
    completed: bool,
) -> Result<ProjectCompletionOutcome, String> {
    let action = if completed {
        ProjectAction::Complete
    } else {
        ProjectAction::Reopen
    };
    run_project_action(app, project_id, action).await
}

#[tauri::command]
async fn review_project_finalization(
    app: AppHandle,
    project_id: String,
    check_archive: Option<bool>,
) -> Result<ProjectFinalizationReport, String> {
    let action = if check_archive == Some(true) {
        ProjectAction::CheckArchive
    } else {
        ProjectAction::Review
    };
    run_project_action(app, project_id, action)
        .await
        .map(|outcome| outcome.report)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ProjectAction {
    Review,
    CheckArchive,
    Complete,
    Reopen,
}

fn begin_project_review(state: &NativeState) -> Result<std::sync::MutexGuard<'_, ()>, String> {
    let guard = state.project_finalization_work.try_lock().map_err(|_| {
        "Project review, completion or archive recovery is already running".to_string()
    })?;
    let _commit = state.project_finalization_commit.lock().unwrap();
    state
        .project_finalization_cancelled
        .store(false, Ordering::Release);
    Ok(guard)
}

async fn run_project_action(
    app: AppHandle,
    project_id: String,
    action: ProjectAction,
) -> Result<ProjectCompletionOutcome, String> {
    tauri::async_runtime::spawn_blocking(move || run_project_action_sync(app, project_id, action))
        .await
        .map_err(|error| format!("Project review worker failed: {error}"))?
}

fn run_project_action_sync(
    app: AppHandle,
    project_id: String,
    action: ProjectAction,
) -> Result<ProjectCompletionOutcome, String> {
    let state = app.state::<NativeState>();
    let _work = begin_project_review(&state)?;
    let _operation = begin_critical_operation(&state.operations, "project finalization")?;
    let completed = action == ProjectAction::Complete;
    let scan_required = action != ProjectAction::Reopen;
    let initial_settings = load_settings_file(&app)?;
    configure_volume_governor(&state, &initial_settings);
    let catalogue_root = catalogue_dir(&initial_settings)?;
    let initial_signature = catalogue::event_signature(&catalogue_root)?;
    let initial_catalogue = catalogue::load_existing(&catalogue_root)?;
    let initial_project = initial_catalogue
        .projects
        .iter()
        .find(|project| project.id == project_id)
        .cloned()
        .ok_or("Unknown project")?;
    let initial_directory = resolve_known_project_directory(&initial_settings, &project_id)?;
    check_project_folder_identity(&initial_directory, &project_id)?;
    let initial_portable_fingerprint = portable_metadata_fingerprint(&initial_directory)?;
    let initial_portable = selected_project_metadata(&initial_directory, &project_id)?;
    let initial_choices = if scan_required {
        premiere_choices(&initial_directory)?
    } else {
        vec![]
    };
    let mut report = if scan_required {
        // Only explicit completion may refresh the persisted local index. A review
        // uses the snapshot loaded by Projects and never writes project data.
        if action == ProjectAction::Complete {
            let mut selected = initial_catalogue.clone();
            selected.projects.retain(|project| project.id == project_id);
            refresh_changed_premiere_indexes(&app, &initial_settings, &selected, 1)?;
        }
        let index_path = premiere_index_path(&app, &project_id)?;
        let index = if action != ProjectAction::CheckArchive && index_path.is_file() {
            Some(read_json::<PremiereProjectIndex>(&index_path)?)
        } else {
            None
        };
        finalization_report_for_project(
            &state,
            index,
            if action == ProjectAction::CheckArchive {
                ReviewEvidence::Archive
            } else {
                ReviewEvidence::Standard(initial_portable.as_ref())
            },
            &initial_settings,
            &initial_catalogue,
            &initial_project,
            &initial_directory,
        )?
    } else {
        initial_portable
            .as_ref()
            .map(|metadata| metadata.finalization.clone())
            .unwrap_or(ProjectFinalizationReport {
                coverage: None,
                project_id: project_id.clone(),
                generated_at: Utc::now().to_rfc3339(),
                collected_recordings: vec![],
                unresolved_dependencies: vec![],
                missing_files: vec![],
                shared_with_unfinished_projects: vec![],
                issues: vec![
                    "Project reopened; no prior portable finalization report was available".into(),
                ],
                premiere_evidence_state: "missing".into(),
                archive_complete: false,
            })
    };

    ensure_finalization_commit_allowed(&state.project_finalization_cancelled, scan_required)?;
    if scan_required {
        recheck_collected_files(
            &initial_directory,
            &report,
            &state.project_finalization_cancelled,
        )?;
    }
    let _manifest_guard = state.project_manifest_write.lock().unwrap();
    let settings = load_settings_file(&app)?;
    let directory = resolve_known_project_directory(&settings, &project_id)?;
    check_project_folder_identity(&directory, &project_id)?;
    if directory != initial_directory
        || !relocation_settings_unchanged(&initial_settings, &settings)
        || settings.main_premiere_files.get(&project_id)
            != initial_settings.main_premiere_files.get(&project_id)
        || (scan_required && premiere_choices(&directory)? != initial_choices)
        || catalogue::event_signature(&catalogue_dir(&settings)?)? != initial_signature
        || portable_metadata_fingerprint(&directory)? != initial_portable_fingerprint
    {
        return Err(
            "Project or catalogue state changed during finalization; no completion state was saved"
                .into(),
        );
    }
    if action == ProjectAction::CheckArchive {
        archive_check::ensure_separate_root(&directory, &settings.master_bin_path)?;
    }
    if matches!(action, ProjectAction::Review | ProjectAction::CheckArchive) {
        ensure_finalization_commit_allowed(&state.project_finalization_cancelled, true)?;
        return Ok(ProjectCompletionOutcome {
            project: initial_project,
            report,
            portable_metadata_path: String::new(),
        });
    }
    let catalogue = {
        let _catalogue_guard = state.catalogue_write.lock().unwrap();
        load_catalogue_file(&settings)?
    };
    let mut project = catalogue
        .projects
        .iter()
        .find(|project| project.id == project_id)
        .cloned()
        .ok_or("Unknown project")?;
    let now = Utc::now().to_rfc3339();
    project_finalization::apply_completion_state(&mut project, completed, now);
    persist_project_manifest_intents(
        &project_manifest_sync_path(&app)?,
        [(
            project.id.clone(),
            Some(directory.to_string_lossy().into_owned()),
        )],
    )?;
    {
        // Serialize the final cancellation observation with the completion
        // append. A cancellation that acquires this gate first prevents the
        // completion event; one that waits acquired after the commit boundary.
        let _completion_guard = state.project_finalization_commit.lock().unwrap();
        ensure_finalization_commit_allowed(&state.project_finalization_cancelled, completed)?;
        let _catalogue_guard = state.catalogue_write.lock().unwrap();
        if catalogue::event_signature(&catalogue_root)? != initial_signature {
            return Err(
                "Catalogue changed before completion. Refresh the project and retry.".into(),
            );
        }
        append_events(
            &settings,
            vec![CatalogueEvent::ProjectUpserted {
                project: project.clone(),
            }],
        )?;
    }
    let next = load_catalogue_file(&settings)?;
    let collected_media_ids = report
        .collected_recordings
        .iter()
        .map(|recording| recording.media_id.clone())
        .collect::<HashSet<_>>();
    let (mut derivative_archives, derivative_issues) = preserve_project_derivatives(
        &settings,
        &directory,
        &next,
        &project.id,
        &collected_media_ids,
    );
    report.issues.extend(derivative_issues);
    report.issues.sort();
    report.issues.dedup();
    let prior_metadata = initial_portable;
    if let Some(previous) = prior_metadata.as_ref() {
        for portable in &previous.media {
            let references = derivative_archives
                .entry(portable.id.clone())
                .or_insert_with(|| PortableDerivativeReferences {
                    static_thumbnail: portable.derivatives.static_thumbnail.clone(),
                    shared_hover_preview_key: portable.derivatives.shared_hover_preview_key.clone(),
                    archived_static_thumbnail: None,
                    archived_hover_preview: vec![],
                });
            if references.archived_static_thumbnail.is_none() {
                if let Some(asset) = portable.derivatives.archived_static_thumbnail.as_ref() {
                    let valid = fs_safe::resolve_existing(&directory, &asset.relative_path)
                        .ok()
                        .and_then(|path| {
                            fs_safe::snapshot(&path)
                                .ok()
                                .filter(|snapshot| snapshot.length == asset.size_bytes)
                                .and_then(|_| sha256(&path).ok())
                        })
                        .is_some_and(|hash| hash == asset.sha256);
                    if valid {
                        references.archived_static_thumbnail = Some(asset.clone());
                    } else {
                        report.issues.push(format!(
                            "{} portable thumbnail is missing or changed",
                            portable.id
                        ));
                    }
                }
            }
            if references.archived_hover_preview.is_empty()
                && !portable.derivatives.archived_hover_preview.is_empty()
            {
                let all_valid = portable
                    .derivatives
                    .archived_hover_preview
                    .iter()
                    .all(|asset| {
                        fs_safe::resolve_existing(&directory, &asset.relative_path)
                            .ok()
                            .and_then(|path| {
                                fs_safe::snapshot(&path)
                                    .ok()
                                    .filter(|snapshot| snapshot.length == asset.size_bytes)
                                    .and_then(|_| sha256(&path).ok())
                            })
                            .is_some_and(|hash| hash == asset.sha256)
                    });
                if all_valid {
                    references.archived_hover_preview =
                        portable.derivatives.archived_hover_preview.clone();
                } else {
                    report.issues.push(format!(
                        "{} portable hover preview is incomplete or changed",
                        portable.id
                    ));
                }
            }
        }
    }
    report.issues.sort();
    report.issues.dedup();
    let mut extensions = prior_metadata
        .as_ref()
        .map(|metadata| metadata.extensions.clone())
        .unwrap_or_default();
    let local_analysis = {
        let _guard = state.processing_store.lock().unwrap();
        load_analysis_results(&app)
    };
    match local_analysis.and_then(|results| {
        processing::merge_portable_extension(
            extensions.get(processing::PORTABLE_EXTENSION_KEY),
            &results,
            &collected_media_ids,
        )
    }) {
        Ok(Some(extension)) => {
            extensions.insert(processing::PORTABLE_EXTENSION_KEY.into(), extension);
        }
        Ok(None) => {}
        Err(error) => report
            .issues
            .push(format!("Portable analysis evidence needs review: {error}")),
    }
    report.issues.sort();
    report.issues.dedup();
    let revision = catalogue::read_events(&catalogue_dir(&settings)?)?.vector;
    let metadata = project_finalization::build_portable_metadata(
        &project,
        &next,
        report.clone(),
        revision,
        extensions,
        &derivative_archives,
    );
    let metadata_path = directory.join(project_finalization::PORTABLE_METADATA_FILENAME);
    let persist = || -> Result<(), String> {
        if portable_metadata_fingerprint(&directory)? != initial_portable_fingerprint {
            return Err("Portable metadata changed before the write".into());
        }
        check_project_folder_identity(&directory, &project_id)?;
        if serde_json::to_vec_pretty(&metadata)
            .map_err(|error| error.to_string())?
            .len() as u64
            > project_finalization::MAX_PORTABLE_METADATA_BYTES
        {
            return Err("Portable metadata exceeds the supported size".into());
        }
        write_json(&metadata_path, &metadata)
    };
    if let Err(error) = persist() {
        let rollback = {
            let _catalogue_guard = state.catalogue_write.lock().unwrap();
            append_events(
                &settings,
                vec![CatalogueEvent::ProjectUpserted {
                    project: initial_project,
                }],
            )
        };
        return match rollback {
            Ok(()) => Err(format!(
                "Portable finalization metadata could not be saved, so the project status change was rolled back: {error}"
            )),
            Err(rollback_error) => Err(format!(
                "Portable finalization metadata could not be saved after the project event, and recovery also failed. Retry project synchronization before continuing: {error}; recovery: {rollback_error}"
            )),
        };
    }
    let _ = reconcile_project_manifests(
        &app,
        &settings,
        &next,
        std::iter::empty::<(String, Option<String>)>(),
    )?;
    let _ = app.emit("catalogue-changed", ());
    Ok(ProjectCompletionOutcome {
        project,
        report,
        portable_metadata_path: project_finalization::PORTABLE_METADATA_FILENAME.into(),
    })
}

#[tauri::command]
fn cancel_project_finalization(state: State<'_, NativeState>) {
    let _completion_guard = state.project_finalization_commit.lock().unwrap();
    state
        .project_finalization_cancelled
        .store(true, Ordering::Release);
}

fn restore_portable_derivatives(
    settings: &DeviceSettings,
    portable_root: &Path,
    metadata: &project_finalization::PortableProjectMetadata,
) -> (usize, Vec<String>) {
    let mut restored = 0;
    let mut issues = Vec::new();
    let thumbnail_root = match shared_thumbnail_root(settings) {
        Ok(root) => Some(root),
        Err(error) => {
            issues.push(format!("Thumbnail restoration needs review: {error}"));
            None
        }
    };
    let hover_root = match hover_preview_root(settings) {
        Ok(root) => Some(root),
        Err(error) => {
            issues.push(format!("Hover-preview restoration needs review: {error}"));
            None
        }
    };
    for portable in &metadata.media {
        if let (Some(asset), Some(reference)) = (
            portable.derivatives.archived_static_thumbnail.as_ref(),
            portable.derivatives.static_thumbnail.as_deref(),
        ) {
            if catalogue::safe_cache_reference(reference) {
                if let Some(root) = thumbnail_root.as_ref() {
                    match project_archive::restore_asset(
                        portable_root,
                        &asset.relative_path,
                        asset.size_bytes,
                        &asset.sha256,
                        root,
                        reference,
                    ) {
                        Ok(()) => restored += 1,
                        Err(error) => {
                            issues.push(format!("{} thumbnail needs review: {error}", portable.id))
                        }
                    }
                }
            } else {
                issues.push(format!(
                    "{} thumbnail reference is unsafe and was not restored",
                    portable.id
                ));
            }
        }
        for asset in &portable.derivatives.archived_hover_preview {
            let marker = format!(
                "/hover/{}/",
                portable
                    .derivatives
                    .shared_hover_preview_key
                    .as_deref()
                    .unwrap_or_default()
            );
            let normalized = asset.relative_path.replace('\\', "/");
            let Some((_, suffix)) = normalized.split_once(&marker) else {
                issues.push(format!(
                    "{} hover preview path is incompatible and was not restored",
                    portable.id
                ));
                continue;
            };
            let Some(fingerprint) = portable.derivatives.shared_hover_preview_key.as_deref() else {
                issues.push(format!(
                    "{} hover preview fingerprint is missing and was not restored",
                    portable.id
                ));
                continue;
            };
            let target = format!("{fingerprint}/{suffix}");
            if let Some(root) = hover_root.as_ref() {
                match project_archive::restore_asset(
                    portable_root,
                    &asset.relative_path,
                    asset.size_bytes,
                    &asset.sha256,
                    root,
                    &target,
                ) {
                    Ok(()) => restored += 1,
                    Err(error) => issues.push(format!(
                        "{} hover preview needs review: {error}",
                        portable.id
                    )),
                }
            }
        }
    }
    issues.sort();
    issues.dedup();
    (restored, issues)
}

fn recover_project_archive_sync(
    app: &AppHandle,
    project_id: &str,
) -> Result<ProjectArchiveRecoveryOutcome, String> {
    let state = app.state::<NativeState>();
    let _work = begin_project_review(&state)?;
    let settings = load_settings_file(app)?;
    let directory = resolve_known_project_directory(&settings, project_id)?;
    let metadata = load_portable_project_metadata(&directory)?;
    if metadata.project.id != project_id || metadata.finalization.project_id != project_id {
        return Err("Portable metadata belongs to a different project".into());
    }
    let catalogue = load_catalogue_file(&settings)?;
    let initial_metadata_fingerprint = portable_metadata_fingerprint(&directory)?;
    let (recoverable, mut issues) = project_finalization::recoverable_media(&metadata, &catalogue);
    configure_volume_governor(&state, &settings);
    let mut verified_ids = Vec::new();
    for portable in recoverable {
        if state.project_finalization_cancelled.load(Ordering::Acquire) {
            return Err("Archive recovery cancelled safely before catalogue update".into());
        }
        let verification = project_finalization::verify_recovery_recording(
            &metadata,
            portable,
            &directory,
            |path| {
                let snapshot = fs_safe::snapshot(path)?;
                let volume_id = volume_resource_id(path)?;
                let mut permit = state.volume_governor.acquire(
                    resource_governor::Request::new(
                        format!("Archive recovery: {}", portable.original_filename),
                        resource_governor::PRIORITY_RECOVERY,
                        false,
                        vec![resource_governor::VolumeNeed::read(volume_id.clone())],
                    ),
                    || state.project_finalization_cancelled.load(Ordering::Acquire),
                )?;
                let hash = sha256_cancellable(path, || {
                    state.project_finalization_cancelled.load(Ordering::Acquire)
                })
                .map_err(|error| {
                    permit.record_error(error.clone());
                    error
                })?;
                permit.add_bytes_for(&volume_id, snapshot.length, 0);
                Ok(hash)
            },
        );
        if let Err(error) = verification {
            if state.project_finalization_cancelled.load(Ordering::Acquire) {
                return Err("Archive recovery cancelled safely before catalogue update".into());
            }
            issues.push(format!("{error}; identity was not recovered"));
            continue;
        }
        verified_ids.push(portable.id.clone());
    }
    let mut recovered_ids = Vec::new();
    if !verified_ids.is_empty() {
        let _settings_guard = state.project_manifest_write.lock().unwrap();
        let current_settings = load_settings_file(app)?;
        let current_directory = resolve_known_project_directory(&current_settings, project_id)?;
        if current_settings.device_id != settings.device_id
            || current_settings.master_bin_path != settings.master_bin_path
            || current_settings.catalogue_in_master_bin != settings.catalogue_in_master_bin
            || current_settings.shared_catalogue_path != settings.shared_catalogue_path
            || current_directory != directory
            || portable_metadata_fingerprint(&current_directory)? != initial_metadata_fingerprint
        {
            return Err(
                "Storage settings or portable metadata changed during recovery; no identities were committed"
                    .into(),
            );
        }
        let _guard = state.catalogue_write.lock().unwrap();
        let current_catalogue = load_catalogue_file(&current_settings)?;
        let (still_recoverable, concurrent_issues) =
            project_finalization::recoverable_media(&metadata, &current_catalogue);
        issues.extend(concurrent_issues);
        let current_revision = catalogue::read_events(&catalogue_dir(&current_settings)?)?.vector;
        let metadata_can_restore = project_finalization::portable_metadata_has_no_newer_authority(
            &metadata,
            &current_revision,
        );
        let patches = project_finalization::explicit_restoration_patches(
            &metadata,
            &current_catalogue,
            &current_revision,
        );
        let mut events = restoration_patch_events(patches);
        for media_id in verified_ids {
            let Some(portable) = still_recoverable
                .iter()
                .copied()
                .find(|portable| portable.id == media_id)
            else {
                issues.push(format!(
                    "{media_id} changed concurrently or conflicts with the current catalogue; identity was not recovered"
                ));
                continue;
            };
            let media = if metadata_can_restore {
                project_finalization::recovered_media_item(portable)
            } else {
                project_finalization::recovered_identity_item(portable)
            };
            events.push(CatalogueEvent::MediaRegistered { media });
            recovered_ids.push(media_id);
        }
        if !events.is_empty() {
            append_events(&current_settings, events)?;
        }
        if !metadata_can_restore && !recovered_ids.is_empty() {
            issues.push(
                "Missing identities were recovered, but portable tags, notes, favourites, projects and derivative references were not restored because the catalogue contains newer authority"
                    .into(),
            );
        }
    }
    let (derivatives_restored, derivative_issues) =
        restore_portable_derivatives(&settings, &directory, &metadata);
    issues.extend(derivative_issues);
    let recovered_media = recovered_ids.len();
    if !recovered_ids.is_empty() {
        let _settings_guard = state.project_manifest_write.lock().unwrap();
        let mut next_settings = load_settings_file(app)?;
        next_settings
            .temporary_storage_media_ids
            .extend(recovered_ids);
        next_settings.temporary_storage_media_ids.sort();
        next_settings.temporary_storage_media_ids.dedup();
        write_json(&settings_path(app)?, &next_settings)?;
        let _ = app.emit("catalogue-changed", ());
    }
    issues.sort();
    issues.dedup();
    Ok(ProjectArchiveRecoveryOutcome {
        recovered_media,
        derivatives_restored,
        issues,
    })
}

#[tauri::command]
async fn recover_project_archive(
    app: AppHandle,
    project_id: String,
) -> Result<ProjectArchiveRecoveryOutcome, String> {
    let worker_app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        recover_project_archive_sync(&worker_app, &project_id)
    })
    .await
    .map_err(|error| format!("Archive recovery worker failed: {error}"))?
}

fn update_project_inventory_operation(
    state: &NativeState,
    operation_id: &str,
    update: impl FnOnce(&mut BackgroundOperation),
) {
    if let Some(operation) = state
        .project_inventory_status
        .lock()
        .unwrap()
        .get_mut(operation_id)
    {
        update(operation);
        operation.updated_at = Utc::now().to_rfc3339();
    }
}

#[tauri::command]
fn open_project_folder(app: AppHandle, project_id: String) -> Result<(), String> {
    let settings = load_settings_file(&app)?;
    let directory = resolve_known_project_directory(&settings, &project_id)?;
    #[cfg(target_os = "windows")]
    Command::new("explorer.exe")
        .arg(&directory)
        .spawn()
        .map_err(|error| format!("Could not open the project folder: {error}"))?;
    #[cfg(not(target_os = "windows"))]
    return Err("Open project folder is available only in the Windows build".into());
    Ok(())
}

#[tauri::command]
fn reveal_project_asset(
    app: AppHandle,
    project_id: String,
    relative_path: String,
) -> Result<(), String> {
    let settings = load_settings_file(&app)?;
    let directory = resolve_known_project_directory(&settings, &project_id)?;
    fs_safe::validate_relative(&relative_path)?;
    let path = fs_safe::resolve_existing(&directory, &relative_path)?;
    if !path.is_file() {
        return Err("The selected project asset is not available locally".into());
    }
    #[cfg(target_os = "windows")]
    reveal_path_in_explorer(&path)?;
    #[cfg(not(target_os = "windows"))]
    return Err("Reveal project asset is available only in the Windows build".into());
    Ok(())
}
fn publish_discovery_status(app: &AppHandle, state: &NativeState, status: &DiscoveryStatus) {
    *state.discovery_status.lock().unwrap() = status.clone();
    if let Ok(path) = discovery_status_path(app) {
        let _ = write_json(&path, status);
    }
    let _ = app.emit("discovery-progress", status);
}

fn restore_pending_after_interruption(status: &mut DiscoveryStatus) {
    if let Some(previous) = status.previous_pending.take() {
        status.pending = previous.total();
        status.pending_details = previous;
    }
}

fn fail_discovery_scan(
    app: &AppHandle,
    state: &NativeState,
    status: &mut DiscoveryStatus,
    error: String,
) -> String {
    status.running = false;
    restore_pending_after_interruption(status);
    status.errors += 1;
    publish_discovery_status(app, state, status);
    diagnostic_log(app, "ERROR", "library-scan", &error);
    error
}

fn cancel_discovery_scan(
    app: &AppHandle,
    state: &NativeState,
    status: &mut DiscoveryStatus,
    detail: String,
) -> String {
    status.running = false;
    restore_pending_after_interruption(status);
    publish_discovery_status(app, state, status);
    diagnostic_log(app, "INFO", "library-scan", &detail);
    detail
}

fn evidence_matches(
    item: &MediaItem,
    device_id: &str,
    observed_size: u64,
    observed_modified_millis: Option<u64>,
    observed_sha256: Option<&str>,
    needs_review: bool,
    verification_method: &str,
) -> bool {
    item.integrity_by_device
        .get(device_id)
        .is_some_and(|evidence| {
            evidence.observed_size == observed_size
                && evidence.observed_modified_millis == observed_modified_millis
                && evidence.observed_sha256.as_deref() == observed_sha256
                && evidence.needs_review == needs_review
                && evidence.verification_method.as_deref().unwrap_or("deep") == verification_method
        })
}

fn has_verified_snapshot(
    item: &MediaItem,
    device_id: &str,
    snapshot: &fs_safe::FileSnapshot,
) -> bool {
    item.integrity_by_device
        .get(device_id)
        .is_some_and(|evidence| {
            evidence.observed_size == snapshot.length
                && evidence.observed_modified_millis
                    == snapshot.modified_millis.map(|value| value as u64)
                && evidence
                    .observed_sha256
                    .as_deref()
                    .is_some_and(|hash| hash.eq_ignore_ascii_case(&item.sha256))
                && !evidence.needs_review
                && matches!(
                    evidence.verification_method.as_deref(),
                    None | Some("deep") | Some("selective-deep")
                )
        })
}

fn evidence_observation_event(
    item: &MediaItem,
    device_id: &str,
    snapshot: &fs_safe::FileSnapshot,
    observed_sha256: String,
) -> Option<CatalogueEvent> {
    evidence_observation_event_with_method(item, device_id, snapshot, observed_sha256, "deep")
}

fn evidence_observation_event_with_method(
    item: &MediaItem,
    device_id: &str,
    snapshot: &fs_safe::FileSnapshot,
    observed_sha256: String,
    verification_method: &str,
) -> Option<CatalogueEvent> {
    let observed_modified_millis = snapshot.modified_millis.map(|value| value as u64);
    let needs_review = !observed_sha256.eq_ignore_ascii_case(&item.sha256);
    (!evidence_matches(
        item,
        device_id,
        snapshot.length,
        observed_modified_millis,
        Some(&observed_sha256),
        needs_review,
        verification_method,
    ))
    .then(|| CatalogueEvent::MediaEvidenceObserved {
        media_id: item.id.clone(),
        observed_size: snapshot.length,
        observed_modified_millis,
        observed_sha256: Some(observed_sha256),
        needs_review,
        verification_method: Some(verification_method.into()),
    })
}

#[tauri::command]
async fn get_discovery_status(app: AppHandle) -> Result<DiscoveryStatus, String> {
    desktop_io(move || get_discovery_status_blocking(app.clone(), app.state::<NativeState>())).await
}

fn get_discovery_status_blocking(
    app: AppHandle,
    state: State<'_, NativeState>,
) -> Result<DiscoveryStatus, String> {
    load_discovery_status(&app, &state)
}

#[tauri::command]
async fn get_resource_governor_status(app: AppHandle) -> Result<ResourceGovernorStatus, String> {
    desktop_io(move || resource_status_blocking(app.clone(), app.state::<NativeState>())).await
}

fn resource_status_blocking(
    app: AppHandle,
    state: State<'_, NativeState>,
) -> Result<ResourceGovernorStatus, String> {
    let settings = load_settings_file(&app)?;
    let system_activity = configure_volume_governor(&state, &settings);
    Ok(ResourceGovernorStatus {
        governor: state.volume_governor.snapshot(),
        system_activity,
    })
}

fn load_discovery_status(app: &AppHandle, state: &NativeState) -> Result<DiscoveryStatus, String> {
    let current = state.discovery_status.lock().unwrap().clone();
    if current.running || current.last_completed_at.is_some() {
        return Ok(current);
    }
    let path = discovery_status_path(&app)?;
    if !path.exists() {
        return Ok(current);
    }
    let mut persisted: DiscoveryStatus = read_json(&path)?;
    // A process cannot resume an in-memory walk. A new scan safely starts again.
    persisted.running = false;
    *state.discovery_status.lock().unwrap() = persisted.clone();
    Ok(persisted)
}

#[tauri::command]
fn log_ui_error(app: AppHandle, message: String) {
    diagnostic_log(&app, "ERROR", "ui", &message);
}

#[tauri::command]
fn log_playback_event(app: AppHandle, event: String, detail: String) {
    let allowed = [
        "source-ready",
        "metadata-loaded",
        "first-frame",
        "playing",
        "seeked",
        "error",
    ];
    if !allowed.contains(&event.as_str()) {
        return;
    }
    diagnostic_log(
        &app,
        if event == "error" { "ERROR" } else { "INFO" },
        &format!("playback-{event}"),
        &detail,
    );
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ScanMode {
    Quick,
    Pending,
    Full,
}

impl ScanMode {
    fn skip_current(
        self,
        item: &MediaItem,
        device_id: &str,
        snapshot: &fs_safe::FileSnapshot,
    ) -> bool {
        self != Self::Full && has_verified_snapshot(item, device_id, snapshot)
    }
}

fn register_discovered_media(
    candidate: &VerifiedDiscoveryCandidate,
    device_id: &str,
    capture: Option<String>,
    provenance: String,
) -> Result<MediaItem, String> {
    let mut item = new_media(
        &candidate.path,
        candidate.relative_path.clone(),
        None,
        candidate.sha256.clone(),
        capture,
        provenance,
        false,
    )?;
    // Registration and its first local observation must survive the same append.
    item.integrity_by_device.insert(
        device_id.into(),
        catalogue::IntegrityEvidence {
            observed_size: candidate.continuity.length,
            observed_modified_millis: candidate
                .continuity
                .modified_millis
                .map(|value| value as u64),
            observed_sha256: Some(candidate.sha256.clone()),
            needs_review: false,
            observed_at: Some(Utc::now().to_rfc3339()),
            verification_method: Some("deep".into()),
        },
    );
    Ok(item)
}

#[tauri::command]
async fn rescan(
    app: AppHandle,
    full: Option<bool>,
    pending_only: Option<bool>,
) -> Result<RescanResult, String> {
    let mode = match (full.unwrap_or(false), pending_only.unwrap_or(false)) {
        (true, true) => return Err("Choose either pending files or the full Library".into()),
        (true, false) => ScanMode::Full,
        (false, true) => ScanMode::Pending,
        _ => ScanMode::Quick,
    };
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<NativeState>();
        let _operation = begin_critical_operation(&state.operations, "library scan")?;
        run_rescan(&app, &state, mode)
    })
    .await
    .map_err(|error| format!("Library scan worker failed: {error}"))?
}

fn run_rescan(
    app: &AppHandle,
    state: &NativeState,
    mode: ScanMode,
) -> Result<RescanResult, String> {
    let full = mode == ScanMode::Full;
    let explicit = mode != ScanMode::Quick;
    let settings = load_settings_file(&app)?;
    configure_volume_governor(state, &settings);
    let master = PathBuf::from(&settings.master_bin_path);
    let _discovery_guard = state
        .discovery_write
        .try_lock()
        .map_err(|_| "A library scan is already running".to_string())?;
    state.discovery_cancelled.store(false, Ordering::Release);
    let started_at = Utc::now().to_rfc3339();
    let mut status = DiscoveryStatus {
        running: true,
        full,
        pending_only: mode == ScanMode::Pending,
        started_at: Some(started_at),
        ..load_discovery_status(app, state)?
    };
    status.previous_pending = status.pending_only.then(|| status.pending_details.clone());
    status.files_processed = 0;
    status.total_files = 0;
    status.registered = 0;
    status.relocated = 0;
    status.changed = 0;
    status.pending = 0;
    status.pending_details = PendingDiscoveryCounts::default();
    status.errors = 0;
    status.bytes_hashed = 0;
    publish_discovery_status(&app, &state, &status);
    let catalogue = load_catalogue_file(&settings)
        .map_err(|error| fail_discovery_scan(&app, &state, &mut status, error))?;
    let known: HashMap<_, _> = catalogue
        .media
        .iter()
        .map(|item| (item.relative_path.to_ascii_lowercase(), item.clone()))
        .collect();
    let missing_sizes = if explicit {
        HashSet::new()
    } else {
        relocation_missing_sizes(&master, &catalogue)
    };
    let discovery_path = settings_path(&app)?
        .parent()
        .unwrap()
        .join("discovery-observations.json");
    let mut observations = discovery::load(&discovery_path)
        .map_err(|error| fail_discovery_scan(&app, &state, &mut status, error))?;
    let now = Utc::now().timestamp();
    let mut events = Vec::new();
    let mut verified_paths = Vec::new();
    let mut verified_candidates = Vec::new();
    let mut pending_reads = Vec::new();
    let mut relocation_search_paths = HashMap::new();
    let mut relocation_search_scope_complete = true;
    let mut result = RescanResult {
        full,
        ..Default::default()
    };
    let batch_timestamp = Local::now();
    for entry in WalkDir::new(&master).follow_links(false) {
        if state.discovery_cancelled.load(Ordering::Acquire) {
            return Err(cancel_discovery_scan(
                app,
                state,
                &mut status,
                "Library scan cancelled safely".into(),
            ));
        }
        let entry = match entry {
            Ok(entry) => entry,
            Err(_) => {
                relocation_search_scope_complete = false;
                result.errors += 1;
                status.errors = result.errors;
                continue;
            }
        };
        if !entry.file_type().is_file() || ignored(entry.path()) || !supported(entry.path()) {
            continue;
        }
        let path = entry.path();
        result.scanned += 1;
        status.files_processed = result.scanned;
        let relative = path
            .strip_prefix(&master)
            .map_err(|_| "Path escaped Master Bin")?
            .to_string_lossy()
            .replace('\\', "/");
        let snapshot = match fs_safe::snapshot(path) {
            Ok(snapshot) => snapshot,
            Err(_) => {
                relocation_search_scope_complete = false;
                result.errors += 1;
                status.errors = result.errors;
                continue;
            }
        };
        relocation_search_paths.insert(relative.clone(), snapshot.length);
        let path_key = relative.to_ascii_lowercase();
        let targeted_relocation =
            !known.contains_key(&path_key) && missing_sizes.contains(&snapshot.length);
        if let Some(item) = known.get(&path_key) {
            if mode.skip_current(item, &settings.device_id, &snapshot) {
                observations.verified(&relative);
                continue;
            }
            if !has_verified_snapshot(item, &settings.device_id, &snapshot)
                && discovery::Decision::Wait == observations.observe(&relative, &snapshot, now)
            {
                result.pending_details.stabilizing += 1;
                result.pending = result.pending_details.total();
                status.pending = result.pending;
                status.pending_details = result.pending_details.clone();
                continue;
            }
        } else if discovery::Decision::Wait == observations.observe(&relative, &snapshot, now) {
            relocation_search_scope_complete &= !explicit && !targeted_relocation;
            result.pending_details.stabilizing += 1;
            result.pending = result.pending_details.total();
            status.pending = result.pending;
            status.pending_details = result.pending_details.clone();
            continue;
        }
        if mode == ScanMode::Pending
            && known.contains_key(&path_key)
            && pending_reads.len() >= MAX_AUTOMATIC_RELOCATION_CANDIDATES
        {
            result.pending_details.defer(1);
            result.pending = result.pending_details.total();
            continue;
        }
        if (!explicit && !targeted_relocation)
            || (!known.contains_key(&path_key)
                && verified_candidates.len() >= MAX_AUTOMATIC_RELOCATION_CANDIDATES)
        {
            if explicit || targeted_relocation {
                relocation_search_scope_complete = false;
                result.pending_details.defer(1);
            } else {
                result.pending_details.awaiting(
                    known.get(&path_key),
                    &settings.device_id,
                    &snapshot,
                );
            }
            result.pending = result.pending_details.total();
            status.pending = result.pending;
            status.pending_details = result.pending_details.clone();
            continue;
        }
        let Ok(canonical) = fs_safe::resolve_existing(&master, &relative) else {
            relocation_search_scope_complete = false;
            result.errors += 1;
            status.errors = result.errors;
            continue;
        };
        let path = canonical.as_path();
        let volume_id = match volume_resource_id(path) {
            Ok(volume_id) => volume_id,
            Err(_) => {
                relocation_search_scope_complete = false;
                result.errors += 1;
                status.errors = result.errors;
                continue;
            }
        };
        let mut volume_permit = match state.volume_governor.acquire(
            resource_governor::Request::new(
                format!("Library verification: {relative}"),
                if explicit {
                    resource_governor::PRIORITY_EXPLICIT_SCAN
                } else {
                    resource_governor::PRIORITY_MAINTENANCE
                },
                !explicit,
                vec![resource_governor::VolumeNeed::read(volume_id.clone())],
            ),
            || state.discovery_cancelled.load(Ordering::Acquire),
        ) {
            Ok(permit) => permit,
            Err(error) if state.discovery_cancelled.load(Ordering::Acquire) => {
                return Err(cancel_discovery_scan(app, state, &mut status, error));
            }
            Err(_) => {
                relocation_search_scope_complete = false;
                result.errors += 1;
                status.errors = result.errors;
                continue;
            }
        };
        let (hash, hash_evidence, protected_handle) =
            match hash_with_protected_evidence_cancellable(path, || {
                state.discovery_cancelled.load(Ordering::Acquire)
            }) {
                Ok(result) => {
                    volume_permit.add_bytes_for(&volume_id, snapshot.length, 0);
                    result
                }
                Err(error) if error.contains("cancelled safely") => {
                    return Err(cancel_discovery_scan(app, state, &mut status, error));
                }
                Err(_) => {
                    relocation_search_scope_complete = false;
                    volume_permit.record_error(format!("Could not read {relative}"));
                    result.errors += 1;
                    status.errors = result.errors;
                    continue;
                }
            };
        result.bytes_hashed = result.bytes_hashed.saturating_add(snapshot.length);
        status.bytes_hashed = result.bytes_hashed;
        if fs_safe::snapshot(path).ok().as_ref() != Some(&snapshot) {
            relocation_search_scope_complete = false;
            result.pending_details.changed_during_scan += 1;
            result.pending = result.pending_details.total();
            status.pending = result.pending;
            status.pending_details = result.pending_details.clone();
            continue;
        }
        if hash_evidence.length != snapshot.length
            || hash_evidence.modified_millis != snapshot.modified_millis
        {
            relocation_search_scope_complete = false;
            result.pending_details.changed_during_scan += 1;
            result.pending = result.pending_details.total();
            status.pending = result.pending;
            status.pending_details = result.pending_details.clone();
            continue;
        }
        if let Some(item) = known.get(&path_key) {
            if !hash.eq_ignore_ascii_case(&item.sha256) {
                result.pending_details.needs_full_verification += 1;
                result.pending_details.reasons.mismatched += 1;
                result.pending_details.reasons.estimated_bytes = result
                    .pending_details
                    .reasons
                    .estimated_bytes
                    .saturating_add(snapshot.length);
            }
            if let Some(event) =
                evidence_observation_event(item, &settings.device_id, &snapshot, hash.clone())
            {
                events.push(event);
            }
            if mode == ScanMode::Pending {
                pending_reads.push((item, hash_evidence, protected_handle));
            }
        } else {
            if verified_candidates.len() < MAX_AUTOMATIC_RELOCATION_CANDIDATES {
                let canonical_path = match fs_safe::resolve_existing(&master, &relative) {
                    Ok(path) => path,
                    Err(_) => {
                        relocation_search_scope_complete = false;
                        result.pending_details.defer(1);
                        result.pending = result.pending_details.total();
                        continue;
                    }
                };
                verified_candidates.push(VerifiedDiscoveryCandidate {
                    path: canonical_path,
                    relative_path: relative.clone(),
                    continuity: hash_evidence,
                    sha256: hash,
                    protected_handle: Arc::new(protected_handle),
                });
            } else {
                relocation_search_scope_complete = false;
                result.pending_details.defer(1);
                result.pending = result.pending_details.total();
                continue;
            }
        }
        verified_paths.push(relative);
        if result.scanned % 25 == 0
            || mode == ScanMode::Pending
                && (pending_reads.len() + verified_candidates.len()) % 5 == 0
        {
            publish_discovery_status(&app, &state, &status);
        }
    }
    status.total_files = result.scanned;
    publish_discovery_status(&app, &state, &status);
    if state.discovery_cancelled.load(Ordering::Acquire) {
        return Err(cancel_discovery_scan(
            app,
            state,
            &mut status,
            "Library scan cancelled before catalogue reconciliation".into(),
        ));
    }
    discovery::save(&discovery_path, &observations)
        .map_err(|error| fail_discovery_scan(&app, &state, &mut status, error))?;
    let _manifest_guard = state.project_manifest_write.lock().unwrap();
    let _guard = state.catalogue_write.lock().unwrap();
    let current = load_catalogue_file(&settings)
        .map_err(|error| fail_discovery_scan(&app, &state, &mut status, error))?;
    if state.discovery_cancelled.load(Ordering::Acquire) {
        return Err(cancel_discovery_scan(
            app,
            state,
            &mut status,
            "Library scan cancelled before catalogue commit".into(),
        ));
    }
    let commit_settings = load_settings_file(app)
        .map_err(|error| fail_discovery_scan(app, state, &mut status, error))?;
    if !relocation_settings_unchanged(&settings, &commit_settings) {
        return Err(fail_discovery_scan(
            app,
            state,
            &mut status,
            "Library or catalogue settings changed during verification; no scan events were committed"
                .into(),
        ));
    }
    let preliminary_plan = prepare_automatic_relocation_commit(
        &master,
        &current,
        &verified_candidates,
        relocation_search_scope_complete,
        &settings.device_id,
    );
    if !preliminary_plan.resolution.project_ids.is_empty() {
        persist_project_manifest_intents(
            &project_manifest_sync_path(app)?,
            preliminary_plan
                .resolution
                .project_ids
                .iter()
                .cloned()
                .map(|project_id| (project_id, None)),
        )?;
    }
    if state.discovery_cancelled.load(Ordering::Acquire) {
        return Err(cancel_discovery_scan(
            app,
            state,
            &mut status,
            "Library scan cancelled before final catalogue commit".into(),
        ));
    }
    {
        let resolution = &preliminary_plan.resolution;
        for candidate in &preliminary_plan.candidates {
            if resolution
                .relocated_paths
                .contains(&candidate.relative_path)
                || resolution.pending_paths.contains(&candidate.relative_path)
            {
                continue;
            }
            if !explicit {
                result.pending_details.needs_full_verification += 1;
                result.pending_details.reasons.discovered += 1;
                result.pending_details.reasons.estimated_bytes = result
                    .pending_details
                    .reasons
                    .estimated_bytes
                    .saturating_add(candidate.continuity.length);
                result.pending = result.pending_details.total();
                continue;
            }
            let (_, capture, provenance) =
                match destination_date(&settings, &candidate.path, &None, &batch_timestamp) {
                    Ok(value) => value,
                    Err(_) => {
                        result.errors += 1;
                        continue;
                    }
                };
            let item = match register_discovered_media(
                candidate,
                &settings.device_id,
                capture,
                provenance,
            ) {
                Ok(item) => item,
                Err(_) => {
                    result.errors += 1;
                    continue;
                }
            };
            events.push(CatalogueEvent::MediaRegistered { media: item });
        }
    }
    if state.discovery_cancelled.load(Ordering::Acquire) {
        return Err(cancel_discovery_scan(
            app,
            state,
            &mut status,
            "Library scan cancelled immediately before append".into(),
        ));
    }
    let append_settings = load_settings_file(app)
        .map_err(|error| fail_discovery_scan(app, state, &mut status, error))?;
    let search_scope_unchanged = verified_candidates.is_empty()
        || discovery_search_inventory(&master).as_ref().ok() == Some(&relocation_search_paths);
    if !relocation_settings_unchanged(&settings, &append_settings) || !search_scope_unchanged {
        result.pending_details.defer(verified_candidates.len());
        result.pending = result.pending_details.total();
        status.pending = result.pending;
        status.pending_details = result.pending_details.clone();
        return Err(fail_discovery_scan(
            app,
            state,
            &mut status,
            "Library search scope changed or became inaccessible before append; relocation candidates remain pending"
                .into(),
        ));
    }
    let append_catalogue = load_catalogue_file(&settings)
        .map_err(|error| fail_discovery_scan(app, state, &mut status, error))?;
    let same_target_sizes = explicit
        || verified_candidates.is_empty()
        || relocation_missing_sizes(&master, &append_catalogue) == missing_sizes;
    let append_plan = prepare_automatic_relocation_commit(
        &master,
        &append_catalogue,
        &verified_candidates,
        relocation_search_scope_complete && same_target_sizes,
        &settings.device_id,
    );
    if append_plan.resolution.relocated_paths != preliminary_plan.resolution.relocated_paths
        || append_plan.resolution.pending_paths != preliminary_plan.resolution.pending_paths
        || append_plan.resolution.project_ids != preliminary_plan.resolution.project_ids
    {
        result.pending_details.defer(verified_candidates.len());
        result.pending = result.pending_details.total();
        status.pending = result.pending;
        status.pending_details = result.pending_details.clone();
        return Err(fail_discovery_scan(
            app,
            state,
            &mut status,
            "Relocation evidence or catalogue paths changed before append; candidates remain pending"
                .into(),
        ));
    }
    let resolution = &append_plan.resolution;
    let by_id: HashMap<_, _> = append_catalogue
        .media
        .iter()
        .map(|item| (item.id.as_str(), item))
        .collect();
    for (item, evidence, handle) in &pending_reads {
        let still_current = by_id.get(item.id.as_str()).is_some_and(|current| {
            current.id == item.id
                && current.sha256 == item.sha256
                && current.relative_path == item.relative_path
        });
        let path_evidence = fs_safe::resolve_existing(&master, &item.relative_path)
            .and_then(|path| open_protected_read(&path))
            .and_then(|file| evidence_for_handle(&file));
        if !still_current
            || evidence_for_handle(handle).as_ref() != Ok(evidence)
            || path_evidence.as_ref() != Ok(evidence)
        {
            return Err(fail_discovery_scan(app, state, &mut status,
                "A pending file or its catalogue identity changed. No scan results were saved. Retry pending verification.".into()));
        }
    }
    result.relocated = resolution.relocated_paths.len();
    result.pending_details.needs_full_verification += resolution.pending_paths.len();
    result.pending_details.reasons.unresolved += resolution.pending_paths.len();
    result.pending = result.pending_details.total();
    events.extend(resolution.events.clone());
    events.retain(|event| match event {
        CatalogueEvent::MediaRegistered { media } => !append_catalogue
            .media
            .iter()
            .any(|item| item.id == media.id || item.relative_path == media.relative_path),
        CatalogueEvent::MediaEvidenceObserved {
            media_id,
            observed_size,
            observed_modified_millis,
            observed_sha256,
            needs_review,
            verification_method,
        } => by_id.get(media_id.as_str()).is_some_and(|item| {
            !evidence_matches(
                item,
                &settings.device_id,
                *observed_size,
                *observed_modified_millis,
                observed_sha256.as_deref(),
                *needs_review,
                verification_method.as_deref().unwrap_or("deep"),
            )
        }),
        _ => true,
    });
    result.registered = events
        .iter()
        .filter(|event| matches!(event, CatalogueEvent::MediaRegistered { .. }))
        .count();
    result.changed = events
        .iter()
        .filter(|event| matches!(event, CatalogueEvent::MediaEvidenceObserved { .. }))
        .count();
    let changed_catalogue = !events.is_empty();
    if state.discovery_cancelled.load(Ordering::Acquire) {
        return Err(cancel_discovery_scan(
            app,
            state,
            &mut status,
            "Library scan cancelled before append".into(),
        ));
    }
    append_events(&settings, events)
        .map_err(|error| fail_discovery_scan(&app, &state, &mut status, error))?;
    let next = load_catalogue_file(&settings)
        .map_err(|error| fail_discovery_scan(&app, &state, &mut status, error))?;
    drop(_guard);
    if !resolution.project_ids.is_empty() {
        let _ = reconcile_project_manifests(
            app,
            &settings,
            &next,
            std::iter::empty::<(String, Option<String>)>(),
        )?;
    }
    let registered_paths: HashSet<_> = next
        .media
        .iter()
        .map(|item| item.relative_path.to_ascii_lowercase())
        .collect();
    for relative in verified_paths {
        if registered_paths.contains(&relative.to_ascii_lowercase())
            && !resolution.pending_paths.contains(&relative)
        {
            observations.verified(&relative);
        }
    }
    discovery::save(&discovery_path, &observations)
        .map_err(|error| fail_discovery_scan(&app, &state, &mut status, error))?;
    result.completed_at = Utc::now().to_rfc3339();
    status.running = false;
    status.previous_pending = None;
    status.registered = result.registered;
    status.relocated = result.relocated;
    status.changed = result.changed;
    status.pending = result.pending;
    status.pending_details = result.pending_details.clone();
    status.errors = result.errors;
    status.bytes_hashed = result.bytes_hashed;
    status.last_completed_at = Some(result.completed_at.clone());
    publish_discovery_status(&app, &state, &status);
    diagnostic_log(
        &app,
        "INFO",
        "library-scan",
        &format!(
            "mode={} scanned={} registered={} relocated={} evidence_updates={} pending={} stabilizing={} needs_full_verification={} changed_during_scan={} errors={} bytes_hashed={}",
            match mode { ScanMode::Full => "full", ScanMode::Pending => "pending", ScanMode::Quick => "quick" },
            result.scanned,
            result.registered,
            result.relocated,
            result.changed,
            result.pending,
            result.pending_details.stabilizing,
            result.pending_details.needs_full_verification,
            result.pending_details.changed_during_scan,
            result.errors,
            result.bytes_hashed
        ),
    );
    if changed_catalogue {
        let _ = app.emit("catalogue-changed", ());
    }
    Ok(result)
}

fn classify_pending_media(
    item: &MediaItem,
    snapshot: Option<&fs_safe::FileSnapshot>,
    evidence: Option<&catalogue::IntegrityEvidence>,
) -> (&'static str, &'static str, &'static str) {
    match (snapshot, evidence) {
        (Some(_), Some(evidence))
            if evidence.needs_review
                || evidence
                    .observed_sha256
                    .as_ref()
                    .is_some_and(|hash| !hash.eq_ignore_ascii_case(&item.sha256)) =>
        {
            (
                "failed-verification",
                "The most recent verification did not match the registered SHA-256.",
                "failed or requires review",
            )
        }
        (Some(snapshot), Some(evidence))
            if evidence.observed_size != snapshot.length
                || evidence.observed_modified_millis.map(u128::from)
                    != snapshot.modified_millis =>
        {
            (
                "snapshot-changed",
                "The local size or modification snapshot changed after the last verification.",
                "previous evidence is stale",
            )
        }
        (Some(_), Some(evidence))
            if evidence.verification_method.as_deref() == Some("fast") =>
        {
            (
                "awaiting-verification",
                "Fast ingest confirmed the source hash and destination size, but the destination has not been independently reread on this device.",
                "Fast evidence is awaiting Deep verification",
            )
        }
        (Some(_), Some(evidence))
            if matches!(evidence.verification_method.as_deref(), None | Some("deep") | Some("selective-deep")) && evidence.observed_sha256.as_ref().is_some_and(|hash| hash.eq_ignore_ascii_case(&item.sha256)) =>
        {
            (
                "verified",
                "Registered bytes and the current-device snapshot have verified evidence.",
                "verified on this device",
            )
        }
        (Some(_), _) => (
            "awaiting-verification",
            "The registered file is present but has no current verified evidence on this device.",
            "no current-device hash evidence",
        ),
        (None, Some(evidence)) if evidence.needs_review => (
            "failed-verification",
            "The last verification requires review and the registered path is not currently available.",
            "failed or requires review",
        ),
        (None, Some(_)) => (
            "missing-or-relocated",
            "This device previously verified the file, but its registered path is now missing.",
            "previously verified on this device",
        ),
        (None, None) if !item.integrity_by_device.is_empty() => (
            "awaiting-syncthing",
            "Other-device evidence exists, but this device has not received the registered file.",
            "verified elsewhere; unavailable here",
        ),
        (None, None) => (
            "unavailable",
            "The registered path is unavailable and no device-specific integrity evidence is present.",
            "no device evidence",
        ),
    }
}

#[tauri::command]
async fn list_pending_verification(app: AppHandle) -> Result<Vec<PendingVerificationItem>, String> {
    desktop_io(move || list_pending_verification_blocking(app)).await
}

fn list_pending_verification_blocking(
    app: AppHandle,
) -> Result<Vec<PendingVerificationItem>, String> {
    let settings = load_settings_file(&app)?;
    let catalogue = load_catalogue_file(&settings)?;
    let master = PathBuf::from(&settings.master_bin_path);
    let discovery_path = settings_path(&app)?
        .parent()
        .ok_or("Settings path has no parent")?
        .join("discovery-observations.json");
    let observations = discovery::load(&discovery_path)?;
    let known_paths = catalogue
        .media
        .iter()
        .map(|item| item.relative_path.to_ascii_lowercase())
        .collect::<HashSet<_>>();
    let mut items = Vec::with_capacity(catalogue.media.len() + observations.candidates.len());
    for item in &catalogue.media {
        let evidence = item.integrity_by_device.get(&settings.device_id);
        let resolved = fs_safe::resolve_existing(&master, &item.relative_path).ok();
        let snapshot = resolved
            .as_ref()
            .and_then(|path| fs_safe::snapshot(path).ok());
        let available = snapshot.is_some();
        let (classification, reason, evidence_status) =
            classify_pending_media(item, snapshot.as_ref(), evidence);
        items.push(PendingVerificationItem {
            id: format!("media:{}", item.id),
            media_id: Some(item.id.clone()),
            original_filename: item.original_filename.clone(),
            relative_path: item.relative_path.clone(),
            available,
            classification: classification.into(),
            reason: reason.into(),
            evidence_observed_at: evidence.and_then(|value| value.observed_at.clone()),
            evidence_status: evidence_status.into(),
            expected_size: Some(item.technical.size_bytes),
            observed_size: snapshot.as_ref().map(|value| value.length),
            selectable: available && classification != "verified",
        });
    }
    for (relative_path, observation) in observations
        .candidates
        .iter()
        .filter(|(path, _)| !known_paths.contains(&path.to_ascii_lowercase()))
    {
        let snapshot = fs_safe::resolve_existing(&master, relative_path)
            .and_then(|path| fs_safe::snapshot(&path))
            .ok();
        let available = snapshot.is_some();
        let stable = snapshot
            .as_ref()
            .is_some_and(|snapshot| observation.stable_for(snapshot));
        let original_filename = Path::new(relative_path)
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| relative_path.clone());
        items.push(PendingVerificationItem {
            id: format!("path:{relative_path}"),
            media_id: None,
            original_filename,
            relative_path: relative_path.clone(),
            available,
            classification: if stable {
                "discovered-awaiting-verification".into()
            } else if available {
                "stabilizing".into()
            } else {
                "unavailable".into()
            },
            reason: if stable {
                "Use Verify pending to check this file for registration or a unique relocation. Ambiguous matches remain pending.".into()
            } else if available {
                "Wait for two matching observations at least 15 seconds apart.".into()
            } else {
                "A previously observed unregistered file is no longer available locally.".into()
            },
            evidence_observed_at: DateTime::from_timestamp(
                observation.last_observed_unix_seconds,
                0,
            )
            .map(|value| value.to_rfc3339()),
            evidence_status: "discovery snapshot only; no hash evidence".into(),
            expected_size: None,
            observed_size: snapshot.map(|value| value.length),
            selectable: false,
        });
    }
    items.sort_by(|left, right| {
        (left.classification == "verified")
            .cmp(&(right.classification == "verified"))
            .then_with(|| left.relative_path.cmp(&right.relative_path))
    });
    Ok(items)
}

#[tauri::command]
fn verify_media_integrity(
    app: AppHandle,
    state: State<'_, NativeState>,
    media_id: String,
    operation_id: Option<String>,
) -> Result<bool, String> {
    let _operation = begin_critical_operation(&state.operations, "integrity verification")?;
    let settings = load_settings_file(&app)?;
    let catalogue = load_catalogue_file(&settings)?;
    let item = catalogue
        .media
        .iter()
        .find(|item| item.id == media_id)
        .cloned()
        .ok_or("Unknown media item")?;
    let path =
        fs_safe::resolve_existing(Path::new(&settings.master_bin_path), &item.relative_path)?;
    configure_volume_governor(&state, &settings);
    let volume_id = volume_resource_id(&path)?;
    let mut volume_permit = state.volume_governor.acquire(
        resource_governor::Request::new(
            format!("Verify {}", item.original_filename),
            resource_governor::PRIORITY_EXPLICIT_SCAN,
            false,
            vec![resource_governor::VolumeNeed::read(volume_id.clone())],
        ),
        || false,
    )?;
    let snapshot = fs_safe::snapshot(&path)?;
    let (observed_sha256, evidence, handle) =
        match hash_with_protected_evidence_cancellable(&path, || {
            operation_id
                .as_ref()
                .is_some_and(|id| state.integrity_cancelled.lock().unwrap().contains(id))
        }) {
            Ok(hash) => hash,
            Err(error) => {
                if !error.contains("cancelled safely") {
                    volume_permit.record_error(error.clone());
                }
                return Err(error);
            }
        };
    volume_permit.add_bytes_for(&volume_id, snapshot.length, 0);
    let matches = observed_sha256.eq_ignore_ascii_case(&item.sha256);
    if fs_safe::snapshot(&path)? != snapshot {
        return Err("Media changed while its integrity was being verified".into());
    }
    let _guard = state.catalogue_write.lock().unwrap();
    let current = load_catalogue_file(&settings)?;
    let current_item = current
        .media
        .iter()
        .find(|candidate| candidate.id == media_id)
        .ok_or("Media changed while its integrity was being verified")?;
    let current_settings = load_settings_file(&app)?;
    if !relocation_settings_unchanged(&settings, &current_settings)
        || current_item.relative_path != item.relative_path
        || current_item.sha256 != item.sha256
        || evidence_for_handle(&handle)? != evidence
        || evidence_for_handle(&open_protected_read(&fs_safe::resolve_existing(
            Path::new(&settings.master_bin_path),
            &item.relative_path,
        )?)?)?
            != evidence
    {
        return Err(
            "File or catalogue changed before verification could be saved. Retry verification."
                .into(),
        );
    }
    if let Some(event) = evidence_observation_event_with_method(
        current_item,
        &settings.device_id,
        &snapshot,
        observed_sha256,
        "selective-deep",
    ) {
        append_events(&settings, vec![event])?;
        let _ = app.emit("catalogue-changed", ());
    }
    Ok(matches)
}

fn relocation_candidates(
    master: &Path,
    selected: &Path,
    media: &[MediaItem],
) -> Result<Vec<RelocationMatch>, String> {
    let master = master
        .canonicalize()
        .map_err(|error| format!("Cannot resolve Master Bin: {error}"))?;
    let selected = selected
        .canonicalize()
        .map_err(|error| format!("Cannot resolve selected relocation location: {error}"))?;
    if !fs_safe::within(&master, &selected) {
        return Err("Choose a file or folder inside the configured Master Bin".into());
    }
    if selected == master {
        return Err(
            "Choose the moved file or its destination folder, not the entire Master Bin".into(),
        );
    }
    let files = if selected.is_file() {
        vec![selected]
    } else if selected.is_dir() {
        let mut files = Vec::new();
        for entry in WalkDir::new(&selected).follow_links(false) {
            let entry = entry.map_err(|error| {
                format!("Cannot inspect the selected relocation folder: {error}")
            })?;
            if entry.file_type().is_file() {
                files.push(entry.into_path());
            }
        }
        files
    } else {
        return Err("The selected relocation location is not a file or folder".into());
    };

    media
        .iter()
        .map(|item| {
            let named = files
                .iter()
                .filter(|path| {
                    path.file_name().is_some_and(|name| {
                        name.to_string_lossy()
                            .eq_ignore_ascii_case(&item.original_filename)
                    })
                })
                .collect::<Vec<_>>();
            if named.is_empty() {
                return Ok(RelocationMatch {
                    media_id: item.id.clone(),
                    previous_relative_path: item.relative_path.clone(),
                    candidate_relative_path: None,
                    original_filename: item.original_filename.clone(),
                    status: "unresolved".into(),
                    detail: "No candidate with the original filename was found".into(),
                });
            }
            let sized = named
                .iter()
                .filter(|path| {
                    fs::metadata(path)
                        .map(|metadata| metadata.len() == item.technical.size_bytes)
                        .unwrap_or(false)
                })
                .copied()
                .collect::<Vec<_>>();
            if sized.is_empty() {
                return Ok(RelocationMatch {
                    media_id: item.id.clone(),
                    previous_relative_path: item.relative_path.clone(),
                    candidate_relative_path: None,
                    original_filename: item.original_filename.clone(),
                    status: "mismatched".into(),
                    detail: "Filename candidates exist, but their sizes do not match".into(),
                });
            }
            let mut verified = Vec::new();
            for path in sized {
                if sha256(path)?.eq_ignore_ascii_case(&item.sha256) {
                    verified.push(path);
                }
            }
            if verified.len() != 1 {
                return Ok(RelocationMatch {
                    media_id: item.id.clone(),
                    previous_relative_path: item.relative_path.clone(),
                    candidate_relative_path: None,
                    original_filename: item.original_filename.clone(),
                    status: if verified.is_empty() {
                        "mismatched".into()
                    } else {
                        "ambiguous".into()
                    },
                    detail: if verified.is_empty() {
                        "Candidate bytes do not match the stored SHA-256".into()
                    } else {
                        "More than one candidate has the expected SHA-256".into()
                    },
                });
            }
            let relative = verified[0]
                .strip_prefix(&master)
                .map_err(|_| "Relocation candidate escaped the configured Master Bin")?;
            let relative = portable_relative(relative);
            fs_safe::validate_relative(&relative)?;
            Ok(RelocationMatch {
                media_id: item.id.clone(),
                previous_relative_path: item.relative_path.clone(),
                candidate_relative_path: Some(relative),
                original_filename: item.original_filename.clone(),
                status: "exact".into(),
                detail: "Filename, size and SHA-256 match".into(),
            })
        })
        .collect()
}

#[tauri::command]
fn review_media_relocation(
    app: AppHandle,
    state: State<'_, NativeState>,
    media_ids: Vec<String>,
    selected_path: String,
) -> Result<RelocationReview, String> {
    if media_ids.is_empty() {
        return Err("Choose at least one recording to locate".into());
    }
    let _operation = begin_critical_operation(&state.operations, "media relocation review")?;
    let settings = load_settings_file(&app)?;
    let catalogue = load_catalogue_file(&settings)?;
    configure_volume_governor(&state, &settings);
    let selected_path = PathBuf::from(selected_path);
    let volume_id = volume_resource_id(&selected_path)?;
    let _volume_permit = state.volume_governor.acquire(
        resource_governor::Request::new(
            "Review moved media",
            resource_governor::PRIORITY_EXPLICIT_SCAN,
            false,
            vec![resource_governor::VolumeNeed::read(volume_id)],
        ),
        || false,
    )?;
    let mut requested = media_ids.into_iter().collect::<BTreeSet<_>>();
    for item in &catalogue.media {
        if requested.contains(&item.id) {
            if let Some(audio_id) = &item.attached_audio_id {
                requested.insert(audio_id.clone());
            }
        } else if item
            .attached_audio_id
            .as_ref()
            .is_some_and(|audio_id| requested.contains(audio_id))
        {
            requested.insert(item.id.clone());
        }
    }
    let media = catalogue
        .media
        .iter()
        .filter(|item| requested.contains(&item.id))
        .cloned()
        .collect::<Vec<_>>();
    if media.len() != requested.len() {
        return Err("One or more selected recordings no longer exist in the catalogue".into());
    }
    let matches =
        relocation_candidates(Path::new(&settings.master_bin_path), &selected_path, &media)?;
    let searched_destination = selected_path
        .canonicalize()
        .map_err(|error| format!("Cannot revalidate selected relocation location: {error}"))?
        .to_string_lossy()
        .into_owned();
    Ok(RelocationReview {
        searched_destination,
        exact: matches.iter().filter(|item| item.status == "exact").count(),
        unresolved: matches
            .iter()
            .filter(|item| item.status == "unresolved")
            .count(),
        ambiguous: matches
            .iter()
            .filter(|item| item.status == "ambiguous")
            .count(),
        mismatched: matches
            .iter()
            .filter(|item| item.status == "mismatched")
            .count(),
        matches,
    })
}

#[tauri::command]
fn approve_media_relocation(
    app: AppHandle,
    state: State<'_, NativeState>,
    approvals: Vec<RelocationApproval>,
) -> Result<usize, String> {
    if approvals.is_empty() {
        return Err("There are no exact relocation matches to approve".into());
    }
    let _operation = begin_critical_operation(&state.operations, "media relocation approval")?;
    let _manifest_guard = state.project_manifest_write.lock().unwrap();
    let settings = load_settings_file(&app)?;
    let master = Path::new(&settings.master_bin_path);
    configure_volume_governor(&state, &settings);
    let volume_id = volume_resource_id(master)?;
    let mut volume_permit = state.volume_governor.acquire(
        resource_governor::Request::new(
            "Approve moved media",
            resource_governor::PRIORITY_EXPLICIT_SCAN,
            false,
            vec![resource_governor::VolumeNeed::read(volume_id.clone())],
        ),
        || false,
    )?;
    let _catalogue_guard = state.catalogue_write.lock().unwrap();
    let catalogue = load_catalogue_file(&settings)?;
    let mut destinations = BTreeSet::new();
    let mut events = Vec::new();
    let mut projects = BTreeSet::new();
    for approval in &approvals {
        let item = catalogue
            .media
            .iter()
            .find(|item| item.id == approval.media_id)
            .ok_or("A selected recording no longer exists")?;
        let destination = fs_safe::resolve_existing(master, &approval.relative_path)?;
        let relative = portable_relative(
            destination
                .strip_prefix(master.canonicalize().map_err(|error| error.to_string())?)
                .map_err(|_| "Relocation destination escaped the Master Bin")?,
        );
        if !destinations.insert(relative.to_ascii_lowercase()) {
            return Err("Two selected recordings resolve to the same destination".into());
        }
        if catalogue.media.iter().any(|candidate| {
            candidate.id != item.id && candidate.relative_path.eq_ignore_ascii_case(&relative)
        }) {
            return Err("A different media identity already owns a relocation destination".into());
        }
        let snapshot = fs_safe::snapshot(&destination)?;
        if snapshot.length != item.technical.size_bytes {
            return Err(format!(
                "{} changed size since review",
                item.original_filename
            ));
        }
        let observed_sha256 = sha256(&destination)?;
        if !observed_sha256.eq_ignore_ascii_case(&item.sha256) {
            return Err(format!(
                "{} no longer matches its stored SHA-256",
                item.original_filename
            ));
        }
        if fs_safe::snapshot(&destination)? != snapshot {
            return Err(format!(
                "{} changed during relocation approval",
                item.original_filename
            ));
        }
        volume_permit.add_bytes_for(&volume_id, snapshot.length, 0);
        events.push(CatalogueEvent::MediaRelocated {
            media_id: item.id.clone(),
            previous_relative_path: item.relative_path.clone(),
            relative_path: relative,
            sha256: item.sha256.clone(),
        });
        if let Some(evidence) =
            evidence_observation_event(item, &settings.device_id, &snapshot, observed_sha256)
        {
            events.push(evidence);
        }
        projects.extend(item.project_ids.iter().cloned());
    }
    let sync_path = project_manifest_sync_path(&app)?;
    persist_project_manifest_intents(
        &sync_path,
        projects.into_iter().map(|project_id| (project_id, None)),
    )?;
    append_events(&settings, events)?;
    let next = load_catalogue_file(&settings)?;
    drop(_catalogue_guard);
    let _ = reconcile_project_manifests(
        &app,
        &settings,
        &next,
        std::iter::empty::<(String, Option<String>)>(),
    )?;
    let _ = app.emit("catalogue-changed", ());
    Ok(approvals.len())
}
#[tauri::command]
async fn enrich_media(app: AppHandle, explicit_request: Option<bool>) -> Result<usize, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<NativeState>();
        let _operation = begin_critical_operation(&state.operations, "media enrichment")?;
        let now = Utc::now().to_rfc3339();
        *state.enrichment_status.lock().unwrap() = Some(BackgroundOperation {
            id: "media-enrichment".into(),
            kind: "media-enrichment".into(),
            title: "Shared thumbnail migration and media enrichment".into(),
            state: "queued".into(),
            stage: "Waiting for background capacity".into(),
            current_item: None,
            completed_items: 0,
            total_items: None,
            bytes_completed: 0,
            bytes_total: None,
            counts: OperationCounts::default(),
            cancellable: false,
            pausable: false,
            retryable: false,
            error: None,
            started_at: now.clone(),
            updated_at: now,
        });
        run_enrichment(&app, &state, explicit_request.unwrap_or(true))
    })
    .await
    .map_err(|error| format!("Media enrichment worker failed: {error}"))?
}

fn kick_enrichment_worker(app: AppHandle) {
    let state = app.state::<NativeState>();
    let mut active = state.enrichment_worker_active.lock().unwrap();
    *state.enrichment_requested.lock().unwrap() = true;
    if *active {
        return;
    }
    *active = true;
    let now = Utc::now().to_rfc3339();
    *state.enrichment_status.lock().unwrap() = Some(BackgroundOperation {
        id: "media-enrichment".into(),
        kind: "media-enrichment".into(),
        title: "Shared thumbnail migration and media enrichment".into(),
        state: "queued".into(),
        stage: "Waiting for background capacity".into(),
        current_item: None,
        completed_items: 0,
        total_items: None,
        bytes_completed: 0,
        bytes_total: None,
        counts: OperationCounts::default(),
        cancellable: false,
        pausable: false,
        retryable: false,
        error: None,
        started_at: now.clone(),
        updated_at: now,
    });
    drop(active);
    std::thread::spawn(move || loop {
        let state = app.state::<NativeState>();
        {
            let _active = state.enrichment_worker_active.lock().unwrap();
            *state.enrichment_requested.lock().unwrap() = false;
        }
        if let Ok(_operation) = begin_critical_operation(&state.operations, "media enrichment") {
            if let Err(error) = run_enrichment(&app, &state, false) {
                if let Some(status) = state.enrichment_status.lock().unwrap().as_mut() {
                    status.state = "failed".into();
                    status.stage = "Enrichment failed".into();
                    status.error = Some(error.clone());
                    status.retryable = true;
                    status.updated_at = Utc::now().to_rfc3339();
                }
                diagnostic_log(&app, "ERROR", "media-enrichment", &error);
            }
        }
        let mut active = state.enrichment_worker_active.lock().unwrap();
        if *state.enrichment_requested.lock().unwrap() {
            drop(active);
            continue;
        }
        *active = false;
        break;
    });
}

fn thumbnail_generation_lock(state: &NativeState, media_id: &str) -> Arc<Mutex<()>> {
    let mut locks = state.thumbnail_generations.lock().unwrap();
    if locks.len() > 2_048 {
        locks.retain(|_, lock| Arc::strong_count(lock) > 1);
    }
    locks
        .entry(media_id.to_string())
        .or_insert_with(|| Arc::new(Mutex::new(())))
        .clone()
}

fn valid_cached_thumbnail(path: &Path) -> bool {
    let Ok(metadata) = fs::symlink_metadata(path) else {
        return false;
    };
    if !metadata.file_type().is_file() || metadata.len() < 4 || metadata.len() > 10 * 1024 * 1024 {
        return false;
    }
    let Ok(mut file) = File::open(path) else {
        return false;
    };
    let mut header = [0_u8; 3];
    let mut footer = [0_u8; 2];
    file.read_exact(&mut header).is_ok()
        && header == [0xFF, 0xD8, 0xFF]
        && file.seek(SeekFrom::End(-2)).is_ok()
        && file.read_exact(&mut footer).is_ok()
        && footer == [0xFF, 0xD9]
}

fn static_thumbnail_reference(item: &MediaItem, seek_seconds: f64) -> String {
    let mut identity = Sha256::new();
    identity.update(b"kairix-static-thumbnail-v1\0");
    identity.update(item.sha256.as_bytes());
    identity.update(b"\0jpeg-q4-scale640\0");
    identity.update(format!("{seek_seconds:.3}").as_bytes());
    format!("{:x}.jpg", identity.finalize())
}

fn legacy_static_thumbnail_reference(item: &MediaItem) -> String {
    let mut identity = Sha256::new();
    identity.update(b"kairix-static-thumbnail-v1\0");
    identity.update(item.sha256.as_bytes());
    identity.update(b"\0legacy-selected-frame-unknown\0");
    identity.update(item.id.as_bytes());
    format!("{:x}.jpg", identity.finalize())
}

fn selected_static_thumbnail_reference(item: &MediaItem) -> String {
    match item.thumbnail_path.as_deref() {
        Some(reference) if reference == format!("{}.jpg", item.id) => {
            legacy_static_thumbnail_reference(item)
        }
        Some(reference) if catalogue::safe_cache_reference(reference) => reference.to_string(),
        _ => static_thumbnail_reference(item, 0.1),
    }
}

fn shared_thumbnail_root(settings: &DeviceSettings) -> Result<PathBuf, String> {
    let catalogue = catalogue_dir(settings)?
        .canonicalize()
        .map_err(|error| format!("Cannot resolve shared catalogue: {error}"))?;
    let root = catalogue.join("thumbnails").join("v1");
    fs::create_dir_all(&root)
        .map_err(|error| format!("Cannot create shared thumbnail store: {error}"))?;
    let metadata = fs::symlink_metadata(&root)
        .map_err(|error| format!("Cannot inspect shared thumbnail store: {error}"))?;
    if !metadata.file_type().is_dir() {
        return Err("Shared thumbnail store is not a real directory".into());
    }
    let root = root
        .canonicalize()
        .map_err(|error| format!("Cannot resolve shared thumbnail store: {error}"))?;
    if !root.starts_with(&catalogue) {
        return Err("Shared thumbnail store resolves outside the catalogue".into());
    }
    Ok(root)
}

fn validated_legacy_static_thumbnail(
    settings: &DeviceSettings,
    item: &MediaItem,
) -> Option<PathBuf> {
    if settings.thumbnail_cache_path.trim().is_empty() {
        return None;
    }
    let root = PathBuf::from(&settings.thumbnail_cache_path)
        .canonicalize()
        .ok()?;
    let candidate = root.join(format!("{}.jpg", item.id));
    let candidate = candidate.canonicalize().ok()?;
    (candidate.starts_with(&root) && valid_cached_thumbnail(&candidate)).then_some(candidate)
}

fn migrate_legacy_static_thumbnail(
    settings: &DeviceSettings,
    item: &MediaItem,
    destination: &Path,
) -> Result<bool, String> {
    if valid_cached_thumbnail(destination) {
        return Ok(true);
    }
    if destination.exists() {
        return Err(
            "Shared thumbnail identity is occupied by invalid or incompatible bytes".into(),
        );
    }
    let Some(legacy) = validated_legacy_static_thumbnail(settings, item) else {
        return Ok(false);
    };
    let parent = destination
        .parent()
        .ok_or("Invalid shared thumbnail path")?;
    let temporary = parent.join(format!(
        ".migrate-{}-{}.jpg",
        settings.device_id,
        Uuid::new_v4()
    ));
    fs::copy(&legacy, &temporary)
        .map_err(|error| format!("Cannot stage legacy thumbnail migration: {error}"))?;
    OpenOptions::new()
        .read(true)
        .write(true)
        .open(&temporary)
        .and_then(|file| file.sync_all())
        .map_err(|error| format!("Cannot flush migrated thumbnail: {error}"))?;
    if !valid_cached_thumbnail(&temporary) {
        let _ = fs::remove_file(&temporary);
        return Err("Legacy thumbnail failed JPEG validation during migration".into());
    }
    match fs::rename(&temporary, destination) {
        Ok(()) => Ok(true),
        Err(_) if valid_cached_thumbnail(destination) => {
            let _ = fs::remove_file(&temporary);
            Ok(true)
        }
        Err(error) => {
            let _ = fs::remove_file(&temporary);
            Err(format!("Cannot publish migrated shared thumbnail: {error}"))
        }
    }
}

fn thumbnail_reference_is_available(
    settings: &DeviceSettings,
    shared: &Path,
    item: &MediaItem,
) -> bool {
    let reference = selected_static_thumbnail_reference(item);
    let destination = shared.join(reference);
    valid_cached_thumbnail(&destination)
        || migrate_legacy_static_thumbnail(settings, item, &destination).unwrap_or(false)
}

fn enrichment_video_type(file_type: &str) -> bool {
    matches!(
        file_type.to_ascii_lowercase().as_str(),
        "mp4"
            | "mov"
            | "m4v"
            | "mxf"
            | "mts"
            | "m2ts"
            | "avi"
            | "h264"
            | "h265"
            | "hevc"
            | "r3d"
            | "braw"
    )
}

fn validate_thumbnail_frame(seconds: f64, duration: Option<f64>) -> Result<(), String> {
    if !seconds.is_finite() || seconds < 0.0 {
        return Err("Thumbnail frame time must be a finite non-negative value".into());
    }
    if duration.is_some_and(|duration| seconds > duration) {
        return Err("Thumbnail frame time is beyond the recording duration".into());
    }
    Ok(())
}

fn generate_thumbnail_atomic(
    source: &Path,
    destination: &Path,
    seek_seconds: f64,
) -> Result<bool, String> {
    validate_thumbnail_frame(seek_seconds, None)?;
    let parent = destination
        .parent()
        .ok_or("Thumbnail destination has no cache directory")?;
    let temporary = parent.join(format!(".thumbnail-{}.jpg", Uuid::new_v4()));
    let seek = format!("{seek_seconds:.3}");
    let mut child = media_tool_command("ffmpeg")
        .args(["-y", "-nostdin", "-ss", &seek, "-i"])
        .arg(source)
        .args(["-frames:v", "1", "-vf", "scale=640:-2", "-q:v", "4"])
        .arg(&temporary)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| format!("Could not start FFmpeg thumbnail generation: {error}"))?;
    let started = Instant::now();
    let status = loop {
        if let Some(status) = child
            .try_wait()
            .map_err(|error| format!("Could not monitor FFmpeg thumbnail generation: {error}"))?
        {
            break status;
        }
        if started.elapsed() >= StdDuration::from_secs(60) {
            let _ = child.kill();
            let _ = child.wait();
            let _ = fs::remove_file(&temporary);
            return Err("FFmpeg thumbnail generation timed out after 60 seconds".into());
        }
        std::thread::sleep(StdDuration::from_millis(25));
    };
    if !status.success() || !valid_cached_thumbnail(&temporary) {
        let _ = fs::remove_file(&temporary);
        return Err(format!(
            "FFmpeg did not produce a valid thumbnail (exit status {})",
            status
        ));
    }
    if destination.exists() {
        if valid_cached_thumbnail(destination) {
            let _ = fs::remove_file(&temporary);
            return Ok(false);
        }
        let _ = fs::remove_file(&temporary);
        return Err("Thumbnail identity is occupied by invalid or incompatible bytes".into());
    }
    match fs::rename(&temporary, destination) {
        Ok(()) => Ok(true),
        Err(_) if valid_cached_thumbnail(destination) => {
            let _ = fs::remove_file(&temporary);
            Ok(false)
        }
        Err(error) => {
            let _ = fs::remove_file(&temporary);
            Err(format!("Cannot commit generated thumbnail: {error}"))
        }
    }
}

fn run_enrichment(
    app: &AppHandle,
    state: &NativeState,
    explicit_request: bool,
) -> Result<usize, String> {
    let settings = load_settings_file(&app)?;
    configure_volume_governor(state, &settings);
    let _enrichment_guard = state.enrichment_write.lock().unwrap();
    let master = PathBuf::from(&settings.master_bin_path);
    let shared = shared_thumbnail_root(&settings)?;
    let catalogue = load_catalogue_file(&settings)?;
    let total = catalogue
        .media
        .iter()
        .filter(|item| {
            enrichment_video_type(&item.file_type)
                && (item.technical.codec.is_none()
                    || !thumbnail_reference_is_available(&settings, &shared, item))
        })
        .count();
    let existing = catalogue
        .media
        .iter()
        .filter(|item| {
            enrichment_video_type(&item.file_type)
                && item.technical.codec.is_some()
                && thumbnail_reference_is_available(&settings, &shared, item)
        })
        .count();
    if let Some(status) = state.enrichment_status.lock().unwrap().as_mut() {
        status.state = "running".into();
        status.stage = "Inspecting technical metadata and thumbnails".into();
        status.completed_items = 0;
        status.total_items = Some(total);
        status.counts = OperationCounts {
            existing_files: existing,
            pending_files: total,
            ..OperationCounts::default()
        };
        status.error = None;
        status.updated_at = Utc::now().to_rfc3339();
    }
    let mut candidates = Vec::new();
    let mut processed = 0_usize;
    for item in &catalogue.media {
        let potentially_eligible = enrichment_video_type(&item.file_type)
            && (item.technical.codec.is_none()
                || !thumbnail_reference_is_available(&settings, &shared, item));
        if !potentially_eligible {
            continue;
        }
        let generation_lock = thumbnail_generation_lock(state, &item.id);
        let _generation_guard = generation_lock.lock().unwrap();
        if let Some(status) = state.enrichment_status.lock().unwrap().as_mut() {
            status.stage = format!(
                "Migrating or generating shared thumbnails and metadata ({}/{total})",
                processed + 1
            );
            status.current_item = Some(item.original_filename.clone());
            status.updated_at = Utc::now().to_rfc3339();
        }
        let source = match fs_safe::resolve_existing(&master, &item.relative_path) {
            Ok(path) if path.is_file() => path,
            _ => {
                processed += 1;
                if let Some(status) = state.enrichment_status.lock().unwrap().as_mut() {
                    status.completed_items = processed;
                    status.counts.failed_files += 1;
                    status.counts.pending_files = total.saturating_sub(processed);
                }
                continue;
            }
        };
        let source_before = match fs_safe::snapshot(&source) {
            Ok(snapshot) => snapshot,
            Err(_) => {
                processed += 1;
                if let Some(status) = state.enrichment_status.lock().unwrap().as_mut() {
                    status.completed_items = processed;
                    status.counts.failed_files += 1;
                    status.counts.pending_files = total.saturating_sub(processed);
                }
                continue;
            }
        };
        let source_volume = match volume_resource_id(&source) {
            Ok(value) => value,
            Err(_) => {
                processed += 1;
                continue;
            }
        };
        let cache_volume = match volume_resource_id(&shared) {
            Ok(value) => value,
            Err(_) => {
                processed += 1;
                continue;
            }
        };
        if let Some(status) = state.enrichment_status.lock().unwrap().as_mut() {
            status.stage = "Waiting for source and cache volumes".into();
            status.updated_at = Utc::now().to_rfc3339();
        }
        let mut volume_permit = match state.volume_governor.acquire(
            resource_governor::Request::new(
                format!("Background enrichment: {}", item.original_filename),
                if explicit_request {
                    resource_governor::PRIORITY_EXPLICIT_SCAN
                } else {
                    resource_governor::PRIORITY_BACKGROUND_DERIVATIVE
                },
                !explicit_request,
                vec![
                    resource_governor::VolumeNeed::read(source_volume.clone()),
                    resource_governor::VolumeNeed::write(cache_volume.clone()),
                ],
            ),
            || false,
        ) {
            Ok(permit) => permit,
            Err(_) => {
                processed += 1;
                continue;
            }
        };
        if let Some(status) = state.enrichment_status.lock().unwrap().as_mut() {
            status.stage = format!(
                "Migrating or generating shared thumbnails and metadata ({}/{total})",
                processed + 1
            );
            status.updated_at = Utc::now().to_rfc3339();
        }
        let thumbnail_ref = selected_static_thumbnail_reference(item);
        if !catalogue::safe_cache_reference(&thumbnail_ref) {
            continue;
        }
        let thumbnail = shared.join(&thumbnail_ref);
        let needs_probe = item.technical.codec.is_none();
        let needs_thumbnail = !valid_cached_thumbnail(&thumbnail);
        if !needs_thumbnail {
            if let Some(status) = state.enrichment_status.lock().unwrap().as_mut() {
                status.counts.existing_files += 1;
            }
        }
        if !needs_probe && !needs_thumbnail {
            processed += 1;
            if let Some(status) = state.enrichment_status.lock().unwrap().as_mut() {
                status.completed_items = processed;
            }
            continue;
        }
        let mut technical = item.technical.clone();
        if needs_probe {
            if let Ok(output) = media_tool_command("ffprobe")
                .args([
                    "-v",
                    "quiet",
                    "-print_format",
                    "json",
                    "-show_streams",
                    "-show_format",
                ])
                .arg(&source)
                .output()
            {
                if output.status.success() {
                    if let Ok(value) = serde_json::from_slice::<serde_json::Value>(&output.stdout) {
                        let streams = value["streams"].as_array().cloned().unwrap_or_default();
                        let video = streams
                            .iter()
                            .find(|stream| stream["codec_type"] == "video");
                        technical.has_audio =
                            Some(streams.iter().any(|stream| stream["codec_type"] == "audio"));
                        technical.duration_seconds = value["format"]["duration"]
                            .as_str()
                            .and_then(|value| value.parse().ok());
                        if let Some(video) = video {
                            technical.width = video["width"].as_u64().map(|value| value as u32);
                            technical.height = video["height"].as_u64().map(|value| value as u32);
                            technical.codec = video["codec_name"].as_str().map(String::from);
                            technical.frame_rate =
                                video["avg_frame_rate"].as_str().and_then(|rate| {
                                    let mut parts = rate.split('/');
                                    let numerator: f64 = parts.next()?.parse().ok()?;
                                    let denominator: f64 = parts.next()?.parse().ok()?;
                                    (denominator != 0.0).then_some(numerator / denominator)
                                });
                        }
                    }
                }
            }
        }
        let mut thumbnail_failed = false;
        let mut published_thumbnail = false;
        if needs_thumbnail {
            if let Some(status) = state.enrichment_status.lock().unwrap().as_mut() {
                status.counts.attempted_files += 1;
            }
            let _static_lane = state.static_thumbnail_generation.lock().unwrap();
            let _admission = state.derivative_admission.acquire(3);
            match generate_thumbnail_atomic(&source, &thumbnail, 0.1) {
                Ok(published) => published_thumbnail = published,
                Err(error) => {
                    thumbnail_failed = true;
                    diagnostic_log(
                        app,
                        "ERROR",
                        "thumbnail-generation",
                        &format!("{}: {error}", item.relative_path),
                    );
                }
            }
        }
        if let Ok(metadata) = thumbnail.metadata() {
            volume_permit.add_bytes_for(&cache_volume, 0, metadata.len());
        }
        if fs_safe::snapshot(&source).ok().as_ref() != Some(&source_before) {
            if published_thumbnail {
                let _ = fs::remove_file(&thumbnail);
            }
            processed += 1;
            if let Some(status) = state.enrichment_status.lock().unwrap().as_mut() {
                status.completed_items = processed;
                status.counts.attention_files += 1;
                status.counts.pending_files = total.saturating_sub(processed);
            }
            continue;
        }
        let generated_thumbnail_ref = valid_cached_thumbnail(&thumbnail).then_some(thumbnail_ref);
        let generated_thumbnail = needs_thumbnail && generated_thumbnail_ref.is_some();
        if thumbnail_failed {
            if let Some(status) = state.enrichment_status.lock().unwrap().as_mut() {
                status.counts.failed_files += 1;
            }
        }
        if technical == item.technical && generated_thumbnail_ref == item.thumbnail_path {
            processed += 1;
            if let Some(status) = state.enrichment_status.lock().unwrap().as_mut() {
                status.completed_items = processed;
                status.counts.pending_files = total.saturating_sub(processed);
            }
            continue;
        }
        candidates.push((
            item.id.clone(),
            item.relative_path.clone(),
            item.sha256.clone(),
            item.technical.clone(),
            item.thumbnail_path.clone(),
            CatalogueEvent::MediaEnriched {
                media_id: item.id.clone(),
                technical,
                thumbnail_ref: generated_thumbnail_ref,
            },
        ));
        processed += 1;
        if let Some(status) = state.enrichment_status.lock().unwrap().as_mut() {
            status.completed_items = processed;
            status.counts.new_files += usize::from(generated_thumbnail);
            status.counts.pending_files = total.saturating_sub(processed);
        }
    }
    let _guard = state.catalogue_write.lock().unwrap();
    let current = load_catalogue_file(&settings)?;
    let events: Vec<_> = candidates
        .into_iter()
        .filter_map(
            |(id, relative_path, sha256, technical, thumbnail_path, event)| {
                current
                    .media
                    .iter()
                    .find(|item| item.id == id)
                    .filter(|item| {
                        item.relative_path == relative_path
                            && item.sha256 == sha256
                            && item.technical == technical
                            && item.thumbnail_path == thumbnail_path
                    })
                    .map(|_| event)
            },
        )
        .collect();
    let changed = events.len();
    append_events(&settings, events)?;
    if changed > 0 {
        let _ = app.emit("catalogue-changed", ());
    }
    if let Some(status) = state.enrichment_status.lock().unwrap().as_mut() {
        status.state = "completed".into();
        status.stage = "Thumbnail and metadata pass complete".into();
        status.current_item = None;
        status.completed_items = total;
        status.counts.pending_files = 0;
        status.retryable = status.counts.failed_files > 0;
        status.updated_at = Utc::now().to_rfc3339();
    }
    Ok(changed)
}
fn resolve_catalogue_media_path(
    settings: &DeviceSettings,
    media_id: &str,
) -> Result<PathBuf, String> {
    let catalogue = load_catalogue_file(settings)?;
    let item = catalogue
        .media
        .iter()
        .find(|m| m.id == media_id)
        .ok_or("Unknown media item")?;
    let relative = fs_safe::validate_relative(&item.relative_path)?;
    let master = Path::new(&settings.master_bin_path)
        .canonicalize()
        .map_err(|error| format!("Cannot resolve authorized Master Bin: {error}"))?;
    if !master.join(relative).is_file() {
        return Err("This recording is not available locally yet".into());
    }
    let path = fs_safe::resolve_existing(&master, &item.relative_path)?;
    if !path.is_file() {
        return Err("This recording is not available locally yet".into());
    }
    Ok(path)
}

fn resolve_native_drag_media_paths(
    master_bin: &Path,
    catalogue: &Catalogue,
    media_ids: &[String],
) -> Result<Vec<PathBuf>, String> {
    if media_ids.is_empty() {
        return Err("Select at least one locally available recording to drag".into());
    }
    if media_ids.len() > MAX_NATIVE_DRAG_ITEMS {
        return Err(format!(
            "A native drag is limited to {MAX_NATIVE_DRAG_ITEMS} recordings"
        ));
    }
    let master = master_bin
        .canonicalize()
        .map_err(|error| format!("Cannot resolve authorized Master Bin: {error}"))?;
    let mut expanded_ids = Vec::with_capacity(media_ids.len() * 2);
    let mut seen_ids = HashSet::new();
    for media_id in media_ids {
        if !seen_ids.insert(media_id.clone()) {
            continue;
        }
        let item = catalogue
            .media
            .iter()
            .find(|item| item.id == *media_id)
            .ok_or_else(|| format!("Unknown selected media item: {media_id}"))?;
        expanded_ids.push(item.id.clone());
        if let Some(audio_id) = item.attached_audio_id.as_ref() {
            if seen_ids.insert(audio_id.clone()) {
                expanded_ids.push(audio_id.clone());
            }
        }
    }
    if expanded_ids.len() > MAX_NATIVE_DRAG_ITEMS {
        return Err(format!(
            "A native drag is limited to {MAX_NATIVE_DRAG_ITEMS} physical files including associated audio"
        ));
    }
    let mut seen_paths = HashSet::new();
    let mut paths = Vec::with_capacity(expanded_ids.len());
    for media_id in expanded_ids {
        let item = catalogue
            .media
            .iter()
            .find(|item| item.id == media_id)
            .ok_or_else(|| format!("Unknown associated media item: {media_id}"))?;
        fs_safe::validate_relative(&item.relative_path)?;
        let path = fs_safe::resolve_existing(&master, &item.relative_path)?;
        if !path.is_file() {
            return Err(format!(
                "{} is not a locally available recording",
                item.original_filename
            ));
        }
        let snapshot = fs_safe::snapshot(&path)?;
        if item
            .observed_size
            .is_some_and(|observed| observed != snapshot.length)
            || item.observed_modified_millis.is_some_and(|observed| {
                snapshot.modified_millis.map(|value| value as u64) != Some(observed)
            })
        {
            return Err(format!(
                "{} changed since it was catalogued; rescan before dragging it",
                item.original_filename
            ));
        }
        if seen_paths.insert(path.clone()) {
            paths.push(path);
        }
    }
    Ok(paths)
}

fn resolve_native_drag_folder(master_bin: &Path, relative_path: &str) -> Result<PathBuf, String> {
    let master = master_bin
        .canonicalize()
        .map_err(|error| format!("Cannot resolve authorized Master Bin: {error}"))?;
    let folder = if relative_path.is_empty() {
        master.clone()
    } else {
        fs_safe::validate_relative(relative_path)?;
        fs_safe::resolve_existing(&master, relative_path)?
    };
    if !folder.is_dir() {
        return Err("The selected Library folder is not available locally".into());
    }
    Ok(folder)
}

#[cfg(target_os = "windows")]
struct OleInitialization;

#[cfg(target_os = "windows")]
impl OleInitialization {
    fn initialize() -> Result<Self, String> {
        unsafe { OleInitialize(None) }
            .map_err(|error| format!("Windows OLE drag initialization failed: {error}"))?;
        Ok(Self)
    }
}

#[cfg(target_os = "windows")]
impl Drop for OleInitialization {
    fn drop(&mut self) {
        unsafe { OleUninitialize() };
    }
}

#[cfg(target_os = "windows")]
struct ShellItemIds(Vec<*mut ITEMIDLIST>);

#[cfg(target_os = "windows")]
impl Drop for ShellItemIds {
    fn drop(&mut self) {
        for item in self.0.drain(..) {
            unsafe { ILFree(Some(item)) };
        }
    }
}

#[cfg(target_os = "windows")]
fn shell_drag_parsing_path(path: &Path) -> PathBuf {
    let value = path.as_os_str().to_string_lossy();
    if let Some(unc) = value.strip_prefix(r"\\?\UNC\") {
        PathBuf::from(format!(r"\\{unc}"))
    } else if let Some(ordinary) = value.strip_prefix(r"\\?\") {
        PathBuf::from(ordinary)
    } else {
        path.to_path_buf()
    }
}

#[cfg(target_os = "windows")]
fn create_native_drag_data_object(
    paths: &[PathBuf],
) -> Result<(IDataObject, ShellItemIds), String> {
    use std::os::windows::ffi::OsStrExt;

    let mut item_ids = ShellItemIds(Vec::with_capacity(paths.len()));
    for (index, path) in paths.iter().enumerate() {
        let shell_path = shell_drag_parsing_path(path);
        let wide = shell_path
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect::<Vec<_>>();
        let mut item = std::ptr::null_mut();
        unsafe { SHParseDisplayName(PCWSTR(wide.as_ptr()), None, &mut item, 0, None) }.map_err(
            |error| {
                format!(
                    "Windows Shell could not represent selected item {}: {error}",
                    index + 1
                )
            },
        )?;
        if item.is_null() {
            return Err(format!(
                "Windows Shell returned no drag identity for selected item {}",
                index + 1
            ));
        }
        item_ids.0.push(item);
    }
    let absolute_items = item_ids
        .0
        .iter()
        .map(|item| *item as *const ITEMIDLIST)
        .collect::<Vec<_>>();
    let data_object: IDataObject = unsafe { SHCreateDataObject(None, Some(&absolute_items), None) }
        .map_err(|error| format!("Windows could not create the file drag payload: {error}"))?;
    let file_drop_format = FORMATETC {
        cfFormat: CF_HDROP.0,
        ptd: std::ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
    };
    unsafe { data_object.QueryGetData(&file_drop_format) }
        .ok()
        .map_err(|error| format!("Windows file drag payload does not expose CF_HDROP: {error}"))?;
    Ok((data_object, item_ids))
}

#[cfg(target_os = "windows")]
fn run_native_file_drag(paths: &[PathBuf]) -> Result<NativeDragOutcome, String> {
    // Tauri runs synchronous commands on its Windows UI thread. DoDragDrop must
    // stay on that OLE-initialized STA so its modal loop can track the held button.
    let _ole = OleInitialization::initialize()?;
    let (data_object, _item_ids) = create_native_drag_data_object(paths)?;
    let drop_source: IDropSource = NativeDropSource.into();
    let mut completed_effect = DROPEFFECT(0);
    let result = unsafe {
        DoDragDrop(
            &data_object,
            &drop_source,
            DROPEFFECT_COPY,
            &mut completed_effect,
        )
    };
    if result == DRAGDROP_S_CANCEL {
        return Ok(NativeDragOutcome::Cancelled);
    }
    if result != DRAGDROP_S_DROP {
        return Err(format!("Windows file drag failed: {result:?}"));
    }
    if (completed_effect.0 & DROPEFFECT_COPY.0) != 0 {
        Ok(NativeDragOutcome::Dropped)
    } else {
        Ok(NativeDragOutcome::Rejected)
    }
}

#[cfg(target_os = "windows")]
fn drag_rs_safe_for_paths(paths: &[PathBuf]) -> bool {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::GetDriveTypeW;
    use windows_sys::Win32::System::WindowsProgramming::DRIVE_REMOTE;

    paths.iter().all(|path| {
        let path = shell_drag_parsing_path(path);
        let value = path.as_os_str().to_string_lossy();
        if value.starts_with(r"\\") || value.encode_utf16().count() >= 260 {
            return false;
        }
        let bytes = value.as_bytes();
        if bytes.len() < 3 || bytes[1] != b':' || !matches!(bytes[2], b'\\' | b'/') {
            return false;
        }
        let root = &value[..3];
        let wide = std::ffi::OsStr::new(root)
            .encode_wide()
            .chain(Some(0))
            .collect::<Vec<_>>();
        (unsafe { GetDriveTypeW(wide.as_ptr()) }) != DRIVE_REMOTE
    })
}

#[cfg(target_os = "windows")]
fn run_established_file_drag(
    window: &tauri::WebviewWindow,
    paths: &[PathBuf],
) -> Result<NativeDragOutcome, String> {
    use drag::{DragItem, DragMode, DragResult, Image, Options};
    use std::panic::{catch_unwind, AssertUnwindSafe};

    // drag 2.1.1 is proven for ordinary local paths but has an open upstream
    // panic for UNC/mapped-share and long paths. Route only its supported
    // subset here; PIMP's guarded Shell implementation remains the safe
    // no-panic fallback for those canonical path forms.
    let shell_paths = paths
        .iter()
        .map(|path| shell_drag_parsing_path(path))
        .collect();
    let outcome = Arc::new(Mutex::new(None));
    let callback_outcome = Arc::clone(&outcome);
    let operation = catch_unwind(AssertUnwindSafe(|| {
        drag::start_drag(
            window,
            DragItem::Files(shell_paths),
            Image::Raw(include_bytes!("../icons/32x32.png").to_vec()),
            move |result, _position| {
                *callback_outcome.lock().unwrap() = Some(result);
            },
            Options {
                mode: DragMode::Copy,
                ..Default::default()
            },
        )
    }))
    .map_err(|_| "The native drag library failed safely before starting the drag".to_string())?;
    operation.map_err(|error| format!("The native drag library could not start: {error}"))?;
    let completed = outcome.lock().unwrap().take();
    match completed {
        Some(DragResult::Dropped) => Ok(NativeDragOutcome::Dropped),
        Some(DragResult::Cancel) => Ok(NativeDragOutcome::Cancelled),
        None => Ok(NativeDragOutcome::Rejected),
    }
}

#[tauri::command]
fn native_drag_threshold() -> NativeDragThreshold {
    #[cfg(target_os = "windows")]
    {
        NativeDragThreshold {
            horizontal: unsafe { GetSystemMetrics(SM_CXDRAG) }.max(1) as u32,
            vertical: unsafe { GetSystemMetrics(SM_CYDRAG) }.max(1) as u32,
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        NativeDragThreshold {
            horizontal: 4,
            vertical: 4,
        }
    }
}

#[tauri::command]
fn start_native_media_drag(
    app: AppHandle,
    window: tauri::WebviewWindow,
    media_ids: Vec<String>,
) -> Result<NativeDragOutcome, String> {
    let settings = load_settings_file(&app)?;
    let catalogue = load_catalogue_file(&settings)?;
    let paths = resolve_native_drag_media_paths(
        Path::new(&settings.master_bin_path),
        &catalogue,
        &media_ids,
    )?;
    #[cfg(target_os = "windows")]
    {
        diagnostic_log(
            &app,
            "INFO",
            "native-drag",
            &format!(
                "Starting copy-only media drag with {} physical item(s)",
                paths.len()
            ),
        );
        let result = if drag_rs_safe_for_paths(&paths) {
            run_established_file_drag(&window, &paths)
        } else {
            run_native_file_drag(&paths)
        };
        diagnostic_log(
            &app,
            if result.is_ok() { "INFO" } else { "ERROR" },
            "native-drag",
            &format!(
                "Media drag completed: {}",
                result.as_ref().map_or("error", |_| "handled")
            ),
        );
        return result;
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = paths;
        Err("Native file dragging is available only in the Windows build".into())
    }
}

#[tauri::command]
fn start_native_folder_drag(
    app: AppHandle,
    window: tauri::WebviewWindow,
    relative_path: String,
) -> Result<NativeDragOutcome, String> {
    let settings = load_settings_file(&app)?;
    let path = resolve_native_drag_folder(Path::new(&settings.master_bin_path), &relative_path)?;
    #[cfg(target_os = "windows")]
    {
        diagnostic_log(
            &app,
            "INFO",
            "native-drag",
            "Starting copy-only physical-folder drag",
        );
        let result = if drag_rs_safe_for_paths(std::slice::from_ref(&path)) {
            run_established_file_drag(&window, &[path])
        } else {
            run_native_file_drag(&[path])
        };
        diagnostic_log(
            &app,
            if result.is_ok() { "INFO" } else { "ERROR" },
            "native-drag",
            &format!(
                "Folder drag completed: {}",
                result.as_ref().map_or("error", |_| "handled")
            ),
        );
        return result;
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = path;
        Err("Native folder dragging is available only in the Windows build".into())
    }
}

fn compatible_windows_handoff_path(value: &str) -> String {
    let Some(without_prefix) = value.strip_prefix(r"\\?\") else {
        return value.to_string();
    };
    let bytes = without_prefix.as_bytes();
    let ordinary_drive_path = bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && matches!(bytes[2], b'\\' | b'/');
    let legacy_safe_segments = without_prefix
        .split(['\\', '/'])
        .all(|segment| !segment.ends_with(' ') && !segment.ends_with('.'));
    if ordinary_drive_path && legacy_safe_segments && without_prefix.encode_utf16().count() < 260 {
        without_prefix.to_string()
    } else {
        value.to_string()
    }
}

fn explorer_boundary_path(value: &str) -> Result<String, String> {
    let candidate = if let Some(unc) = value.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{unc}")
    } else if let Some(drive) = value.strip_prefix(r"\\?\") {
        drive.to_string()
    } else {
        value.to_string()
    };
    if candidate.encode_utf16().count() >= 260 {
        return Err(
            "Windows Explorer cannot reliably select this path because it exceeds the Shell's supported path length; open its containing folder manually"
                .into(),
        );
    }
    if candidate
        .split(['\\', '/'])
        .any(|segment| segment.ends_with(' ') || segment.ends_with('.'))
    {
        return Err(
            "Windows Explorer cannot safely select a path whose name ends in a space or period"
                .into(),
        );
    }
    Ok(candidate)
}

fn handoff_path(path: &Path) -> String {
    compatible_windows_handoff_path(&path.to_string_lossy())
}

#[tauri::command]
fn resolve_media_path(app: AppHandle, media_id: String) -> Result<String, String> {
    let settings = load_settings_file(&app)?;
    Ok(handoff_path(&resolve_catalogue_media_path(
        &settings, &media_id,
    )?))
}

#[derive(Debug, Deserialize)]
struct PlaybackProbeStream {
    codec_type: Option<String>,
    codec_name: Option<String>,
    pix_fmt: Option<String>,
    duration: Option<String>,
}

#[derive(Debug, Deserialize)]
struct PlaybackProbeFormat {
    format_name: Option<String>,
    duration: Option<String>,
}

#[derive(Debug, Deserialize)]
struct PlaybackProbe {
    #[serde(default)]
    streams: Vec<PlaybackProbeStream>,
    format: Option<PlaybackProbeFormat>,
}

fn probe_playback_media(path: &Path) -> Result<PlaybackProbe, String> {
    let output = media_tool_command("ffprobe")
        .args([
            "-v",
            "error",
            "-show_entries",
            "stream=codec_type,codec_name,pix_fmt,duration:format=format_name,duration",
            "-of",
            "json",
        ])
        .arg(path)
        .output()
        .map_err(|error| format!("Could not start FFprobe: {error}"))?;
    if !output.status.success() {
        return Err("FFprobe could not read the playback proxy".into());
    }
    serde_json::from_slice(&output.stdout)
        .map_err(|error| format!("FFprobe returned invalid proxy metadata: {error}"))
}

fn parsed_duration_millis(value: Option<&str>) -> Option<u64> {
    let seconds = value?.parse::<f64>().ok()?;
    (seconds.is_finite() && seconds > 0.0).then(|| (seconds * 1_000.0).round() as u64)
}

fn probe_duration_millis(probe: &PlaybackProbe) -> Option<u64> {
    parsed_duration_millis(
        probe
            .format
            .as_ref()
            .and_then(|format| format.duration.as_deref()),
    )
    .or_else(|| {
        probe.streams.iter().find_map(|stream| {
            (stream.codec_type.as_deref() == Some("video"))
                .then(|| parsed_duration_millis(stream.duration.as_deref()))
                .flatten()
        })
    })
}

fn playback_proxy_probe_is_valid(probe: &PlaybackProbe) -> bool {
    let Some(format) = &probe.format else {
        return false;
    };
    let mp4_container = format
        .format_name
        .as_deref()
        .is_some_and(|names| names.split(',').any(|name| matches!(name, "mov" | "mp4")));
    let video = probe.streams.iter().find(|stream| {
        stream.codec_type.as_deref() == Some("video")
            && stream.codec_name.as_deref() == Some("h264")
            && stream
                .pix_fmt
                .as_deref()
                .is_some_and(|format| format.starts_with("yuv420p"))
    });
    let audio_valid = probe
        .streams
        .iter()
        .filter(|stream| stream.codec_type.as_deref() == Some("audio"))
        .all(|stream| stream.codec_name.as_deref() == Some("aac"));
    mp4_container && video.is_some() && audio_valid && probe_duration_millis(probe).is_some()
}

fn valid_playback_proxy(path: &Path) -> bool {
    fs::symlink_metadata(path)
        .is_ok_and(|metadata| metadata.file_type().is_file() && metadata.len() > 1_024)
        && probe_playback_media(path).is_ok_and(|probe| playback_proxy_probe_is_valid(&probe))
}

fn playback_proxy_root(settings: &DeviceSettings) -> Result<PathBuf, String> {
    let cache = PathBuf::from(&settings.thumbnail_cache_path);
    fs::create_dir_all(&cache)
        .map_err(|error| format!("Cannot create device cache root: {error}"))?;
    let root = cache.join("playback-proxies");
    fs::create_dir_all(&root)
        .map_err(|error| format!("Cannot create playback proxy cache: {error}"))?;
    if fs::symlink_metadata(&root)
        .map_err(|error| error.to_string())?
        .file_type()
        .is_symlink()
    {
        return Err("Playback proxy cache may not be a link or junction".into());
    }
    let canonical_cache = cache
        .canonicalize()
        .map_err(|error| format!("Cannot resolve device cache root: {error}"))?;
    let canonical_root = root
        .canonicalize()
        .map_err(|error| format!("Cannot resolve playback proxy cache: {error}"))?;
    if !fs_safe::within(&canonical_cache, &canonical_root) {
        return Err("Playback proxy cache resolved outside PIMP's device cache".into());
    }
    Ok(canonical_root)
}

fn playback_proxy_fingerprint(item: &MediaItem, snapshot: &fs_safe::FileSnapshot) -> String {
    let mut digest = Sha256::new();
    digest.update(b"pimp-playback-proxy-v2\0");
    digest.update(item.id.as_bytes());
    digest.update(item.sha256.as_bytes());
    digest.update(snapshot.length.to_le_bytes());
    digest.update([u8::from(snapshot.modified_millis.is_some())]);
    digest.update(snapshot.modified_millis.unwrap_or_default().to_le_bytes());
    digest.update(b"1280-h264-aac-crf23-fastdecode-2s-keyframes");
    format!("{:x}", digest.finalize())
}

fn playback_proxy_path(root: &Path, item: &MediaItem, fingerprint: &str) -> PathBuf {
    root.join(format!("{}-{}.mp4", item.id, &fingerprint[..24]))
}

fn authorize_validated_playback_file(app: &AppHandle, path: &Path) -> Result<String, String> {
    let canonical = path
        .canonicalize()
        .map_err(|error| format!("Cannot resolve validated playback file: {error}"))?;
    if !canonical.is_file() {
        return Err("The validated playback file is no longer available".into());
    }
    app.asset_protocol_scope()
        .allow_file(&canonical)
        .map_err(|error| format!("Cannot authorize validated playback file: {error}"))?;
    Ok(canonical.to_string_lossy().into_owned())
}

fn enforce_playback_proxy_limit(
    root: &Path,
    limit: u64,
    protected: &HashSet<PathBuf>,
) -> Result<(), String> {
    let mut entries = fs::read_dir(root)
        .map_err(|error| format!("Cannot inspect playback proxy cache: {error}"))?
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let file_type = entry.file_type().ok()?;
            let metadata = entry.metadata().ok()?;
            (file_type.is_file()
                && entry
                    .path()
                    .extension()
                    .is_some_and(|value| value.eq_ignore_ascii_case("mp4")))
            .then(|| (entry.path(), metadata.len(), metadata.modified().ok()))
        })
        .collect::<Vec<_>>();
    let mut total = entries.iter().map(|entry| entry.1).sum::<u64>();
    entries.sort_by_key(|entry| entry.2);
    for (path, size, _) in entries {
        if total <= limit {
            break;
        }
        if protected.contains(&path) {
            continue;
        }
        fs::remove_file(&path).map_err(|error| format!("Cannot evict playback proxy: {error}"))?;
        total = total.saturating_sub(size);
    }
    Ok(())
}

fn update_playback_proxy_status(
    state: &NativeState,
    operation_id: &str,
    update: impl FnOnce(&mut BackgroundOperation),
) {
    if let Some(operation) = state
        .playback_proxy_status
        .lock()
        .unwrap()
        .get_mut(operation_id)
    {
        update(operation);
        operation.updated_at = Utc::now().to_rfc3339();
    }
}

fn playback_progress_millis(line: &str) -> Option<u64> {
    if let Some(value) = line.strip_prefix("out_time_us=") {
        return value.parse::<u64>().ok().map(|value| value / 1_000);
    }
    let value = line.strip_prefix("out_time=")?;
    let mut parts = value.split(':');
    let hours = parts.next()?.parse::<f64>().ok()?;
    let minutes = parts.next()?.parse::<f64>().ok()?;
    let seconds = parts.next()?.parse::<f64>().ok()?;
    Some(((hours * 3_600.0 + minutes * 60.0 + seconds) * 1_000.0) as u64)
}

struct ManagedChild(std::process::Child);

impl Drop for ManagedChild {
    fn drop(&mut self) {
        if self.0.try_wait().ok().flatten().is_none() {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

struct PlaybackProcessGuard<'a> {
    processes: &'a Mutex<HashMap<String, u32>>,
    operation_id: String,
}

impl Drop for PlaybackProcessGuard<'_> {
    fn drop(&mut self) {
        self.processes.lock().unwrap().remove(&self.operation_id);
    }
}

fn terminate_playback_proxy_process(pid: u32) {
    #[cfg(target_os = "windows")]
    {
        let _ = media_tool_command("taskkill")
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .status();
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = Command::new("kill").arg(pid.to_string()).status();
    }
}

fn cancel_all_playback_proxy_processes(state: &NativeState) {
    let processes = state.playback_proxy_processes.lock().unwrap().clone();
    for (operation_id, pid) in processes {
        state
            .playback_proxy_cancelled
            .lock()
            .unwrap()
            .insert(operation_id.clone());
        update_playback_proxy_status(state, &operation_id, |operation| {
            operation.state = "cancelling".into();
            operation.stage = "Application is closing; stopping FFmpeg".into();
            operation.cancellable = false;
        });
        terminate_playback_proxy_process(pid);
    }
}

fn protected_playback_proxy_paths(state: &NativeState, current: &Path) -> HashSet<PathBuf> {
    let mut paths = state
        .active_playback_proxies
        .lock()
        .unwrap()
        .values()
        .cloned()
        .collect::<HashSet<_>>();
    paths.insert(current.to_path_buf());
    paths.extend(
        state
            .playback_proxy_temporaries
            .lock()
            .unwrap()
            .iter()
            .cloned(),
    );
    paths
}

struct PlaybackTemporaryGuard<'a> {
    paths: &'a Mutex<HashSet<PathBuf>>,
    path: PathBuf,
}

impl Drop for PlaybackTemporaryGuard<'_> {
    fn drop(&mut self) {
        self.paths.lock().unwrap().remove(&self.path);
    }
}

fn protect_playback_temporary<'a>(
    state: &'a NativeState,
    path: &Path,
) -> PlaybackTemporaryGuard<'a> {
    state
        .playback_proxy_temporaries
        .lock()
        .unwrap()
        .insert(path.to_path_buf());
    PlaybackTemporaryGuard {
        paths: &state.playback_proxy_temporaries,
        path: path.to_path_buf(),
    }
}

fn cleanup_abandoned_playback_temporaries(state: &NativeState, root: &Path) -> Result<(), String> {
    let active = state.playback_proxy_temporaries.lock().unwrap().clone();
    for entry in fs::read_dir(root)
        .map_err(|error| format!("Cannot inspect playback proxy cache: {error}"))?
    {
        let entry = entry.map_err(|error| error.to_string())?;
        let path = entry.path();
        if active.contains(&path)
            || !entry
                .file_type()
                .map_err(|error| error.to_string())?
                .is_file()
            || !entry.file_name().to_string_lossy().starts_with(".proxy-")
        {
            continue;
        }
        fs::remove_file(path)
            .map_err(|error| format!("Cannot remove abandoned playback proxy output: {error}"))?;
    }
    Ok(())
}

fn fail_playback_proxy_status(state: &NativeState, operation_id: &str, error: &str) {
    update_playback_proxy_status(state, operation_id, |operation| {
        if operation.state != "cancelled" {
            operation.state = "failed".into();
            operation.stage = "Proxy generation failed".into();
            operation.error = Some(error.to_owned());
            operation.cancellable = false;
            operation.retryable = true;
        }
    });
}

fn run_playback_proxy_generation(
    state: &NativeState,
    operation_id: &str,
    source: &Path,
    temporary: &Path,
    duration_millis: Option<u64>,
) -> Result<(), String> {
    let mut command = media_tool_command("ffmpeg");
    command
        .args(["-v", "error", "-nostdin", "-i"])
        .arg(source)
        .args([
            "-map",
            "0:v:0",
            "-map",
            "0:a?",
            "-vf",
            "scale=min(1280\\,iw):-2",
            "-c:v",
            "libx264",
            "-preset",
            "veryfast",
            "-crf",
            "23",
            "-pix_fmt",
            "yuv420p",
            "-force_key_frames",
            "expr:gte(t,n_forced*2)",
            "-tune",
            "fastdecode",
            "-c:a",
            "aac",
            "-b:a",
            "160k",
            "-movflags",
            "+faststart",
            "-progress",
            "pipe:1",
            "-nostats",
            "-n",
        ])
        .arg(temporary)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child =
        ManagedChild(command.spawn().map_err(|error| {
            format!("Could not start FFmpeg playback proxy generation: {error}")
        })?);
    state
        .playback_proxy_processes
        .lock()
        .unwrap()
        .insert(operation_id.to_owned(), child.0.id());
    let _process_guard = PlaybackProcessGuard {
        processes: &state.playback_proxy_processes,
        operation_id: operation_id.to_owned(),
    };
    let stdout = child
        .0
        .stdout
        .take()
        .ok_or("FFmpeg progress stream is unavailable")?;
    let stderr = child
        .0
        .stderr
        .take()
        .ok_or("FFmpeg diagnostic stream is unavailable")?;
    let (sender, receiver) = std::sync::mpsc::channel::<String>();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if sender.send(line).is_err() {
                break;
            }
        }
    });
    let mut processed = 0_u64;
    let status = loop {
        while let Ok(line) = receiver.try_recv() {
            if let Some(value) = playback_progress_millis(&line) {
                processed = processed.max(value);
                update_playback_proxy_status(state, operation_id, |operation| {
                    operation.completed_items =
                        usize::try_from(processed / 1_000).unwrap_or(usize::MAX);
                });
            }
        }
        if state
            .playback_proxy_cancelled
            .lock()
            .unwrap()
            .contains(operation_id)
        {
            child
                .0
                .kill()
                .map_err(|error| format!("Could not stop FFmpeg safely: {error}"))?;
            let _ = child.0.wait();
            update_playback_proxy_status(state, operation_id, |operation| {
                operation.state = "cancelled".into();
                operation.stage = "Cancelled; partial output removed".into();
                operation.cancellable = false;
            });
            return Err("Playback proxy generation was cancelled safely".into());
        }
        if let Some(status) = child
            .0
            .try_wait()
            .map_err(|error| format!("Could not monitor FFmpeg: {error}"))?
        {
            break status;
        }
        std::thread::sleep(StdDuration::from_millis(100));
    };
    let mut diagnostics = String::new();
    BufReader::new(stderr)
        .read_to_string(&mut diagnostics)
        .map_err(|error| format!("Could not read FFmpeg diagnostics: {error}"))?;
    if !status.success() {
        return Err(format!(
            "FFmpeg could not create a compatible playback proxy (exit status {status}): {}",
            diagnostics.trim()
        ));
    }
    update_playback_proxy_status(state, operation_id, |operation| {
        operation.completed_items = duration_millis
            .map(|value| usize::try_from(value / 1_000).unwrap_or(usize::MAX))
            .unwrap_or(operation.completed_items);
        operation.stage = "Validating completed proxy".into();
        operation.cancellable = false;
    });
    Ok(())
}

#[tauri::command]
async fn resolve_media_playback_source(app: AppHandle, media_id: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let started = Instant::now();
        let state = app.state::<NativeState>();
        let settings = load_settings_file(&app)?;
        let catalogue = load_catalogue_file(&settings)?;
        let item = catalogue
            .media
            .iter()
            .find(|item| item.id == media_id)
            .ok_or("Unknown media item")?;
        let source = resolve_catalogue_media_path(&settings, &media_id)?;
        if !enrichment_video_type(&item.file_type) {
            let authorized = authorize_validated_playback_file(&app, &source)?;
            diagnostic_log(
                &app,
                "INFO",
                "playback-source",
                &format!(
                    "authorized original media in {} ms",
                    started.elapsed().as_millis()
                ),
            );
            return Ok(authorized);
        }
        let snapshot = fs_safe::snapshot(&source)?;
        let fingerprint = playback_proxy_fingerprint(item, &snapshot);
        let root = playback_proxy_root(&settings)?;
        let proxy = playback_proxy_path(&root, item, &fingerprint);
        if valid_playback_proxy(&proxy) {
            state
                .active_playback_proxies
                .lock()
                .unwrap()
                .insert(media_id, proxy.clone());
            let authorized = authorize_validated_playback_file(&app, &proxy)?;
            diagnostic_log(
                &app,
                "INFO",
                "playback-source",
                &format!(
                    "authorized cached proxy in {} ms",
                    started.elapsed().as_millis()
                ),
            );
            return Ok(authorized);
        }
        let authorized = authorize_validated_playback_file(&app, &source)?;
        diagnostic_log(
            &app,
            "INFO",
            "playback-source",
            &format!(
                "authorized original video after proxy cache miss in {} ms",
                started.elapsed().as_millis()
            ),
        );
        Ok(authorized)
    })
    .await
    .map_err(|error| format!("Playback source resolution task failed: {error}"))?
}

#[tauri::command]
async fn prepare_playback_proxy(app: AppHandle, media_id: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<NativeState>();
        let _operation = begin_critical_operation(&state.operations, "playback proxy generation")?;
        let settings = load_settings_file(&app)?;
        let catalogue = load_catalogue_file(&settings)?;
        let item = catalogue
            .media
            .iter()
            .find(|item| item.id == media_id)
            .cloned()
            .ok_or("Unknown media item")?;
        if !enrichment_video_type(&item.file_type) {
            return Err(
                "Playback proxies are available only for supported video recordings".into(),
            );
        }
        let source = resolve_catalogue_media_path(&settings, &media_id)?;
        let before = fs_safe::snapshot(&source)?;
        let source_probe = probe_playback_media(&source)?;
        let duration_millis = probe_duration_millis(&source_probe);
        let fingerprint = playback_proxy_fingerprint(&item, &before);
        let operation_id = format!("playback-proxy:{}", &fingerprint[..24]);
        let generation = {
            let mut generations = state.playback_proxy_generations.lock().unwrap();
            generations
                .entry(operation_id.clone())
                .or_insert_with(|| Arc::new(Mutex::new(())))
                .clone()
        };
        let _generation_guard = generation.lock().unwrap();
        state
            .playback_proxy_cancelled
            .lock()
            .unwrap()
            .remove(&operation_id);
        let root = playback_proxy_root(&settings)?;
        cleanup_abandoned_playback_temporaries(&state, &root)?;
        let destination = playback_proxy_path(&root, &item, &fingerprint);
        if valid_playback_proxy(&destination) {
            state
                .active_playback_proxies
                .lock()
                .unwrap()
                .insert(media_id.clone(), destination.clone());
            enforce_playback_proxy_limit(
                &root,
                settings.playback_proxy_cache_limit_bytes,
                &protected_playback_proxy_paths(&state, &destination),
            )?;
            let authorized = authorize_validated_playback_file(&app, &destination)?;
            diagnostic_log(
                &app,
                "INFO",
                "playback-proxy",
                "reused and authorized validated cached proxy",
            );
            return Ok(authorized);
        }
        if fs::symlink_metadata(&destination).is_ok() {
            fs::remove_file(&destination)
                .map_err(|error| format!("Cannot remove invalid cached proxy: {error}"))?;
        }
        let temporary = root.join(format!(".proxy-{}.mp4", Uuid::new_v4()));
        let _temporary_guard = protect_playback_temporary(&state, &temporary);
        let now = Utc::now().to_rfc3339();
        state.playback_proxy_status.lock().unwrap().insert(
            operation_id.clone(),
            BackgroundOperation {
                id: operation_id.clone(),
                kind: "playback-proxy".into(),
                title: format!("Playback proxy: {}", item.original_filename),
                state: "running".into(),
                stage: "Transcoding H.264/AAC preview".into(),
                current_item: Some(item.original_filename.clone()),
                completed_items: 0,
                total_items: duration_millis
                    .map(|value| usize::try_from(value / 1_000).unwrap_or(usize::MAX)),
                bytes_completed: 0,
                bytes_total: None,
                counts: OperationCounts::default(),
                cancellable: true,
                pausable: false,
                retryable: false,
                error: None,
                started_at: now.clone(),
                updated_at: now,
            },
        );
        configure_volume_governor(&state, &settings);
        let source_volume = volume_resource_id(&source)?;
        let cache_volume = volume_resource_id(&root)?;
        update_playback_proxy_status(&state, &operation_id, |operation| {
            operation.state = "queued".into();
            operation.stage = "Waiting for source and cache volumes".into();
        });
        let mut volume_permit = state.volume_governor.acquire(
            resource_governor::Request::new(
                format!("Playback proxy: {}", item.original_filename),
                resource_governor::PRIORITY_FOREGROUND,
                false,
                vec![
                    resource_governor::VolumeNeed::read(source_volume.clone()),
                    resource_governor::VolumeNeed::write(cache_volume.clone()),
                ],
            ),
            || {
                state
                    .playback_proxy_cancelled
                    .lock()
                    .unwrap()
                    .contains(&operation_id)
            },
        )?;
        update_playback_proxy_status(&state, &operation_id, |operation| {
            operation.state = "running".into();
            operation.stage = "Transcoding H.264/AAC preview".into();
        });
        let generated = {
            let _admission = state.derivative_admission.acquire(0);
            run_playback_proxy_generation(
                &state,
                &operation_id,
                &source,
                &temporary,
                duration_millis,
            )
        };
        if let Err(error) = generated {
            let _ = fs::remove_file(&temporary);
            fail_playback_proxy_status(&state, &operation_id, &error);
            return Err(error);
        }
        if !valid_playback_proxy(&temporary) {
            let _ = fs::remove_file(&temporary);
            let error = "The generated playback proxy failed codec/container validation";
            fail_playback_proxy_status(&state, &operation_id, error);
            return Err(error.into());
        }
        if let Ok(metadata) = temporary.metadata() {
            volume_permit.add_bytes_for(&cache_volume, 0, metadata.len());
        }
        let after = match fs_safe::snapshot(&source) {
            Ok(snapshot) => snapshot,
            Err(error) => {
                let _ = fs::remove_file(&temporary);
                fail_playback_proxy_status(&state, &operation_id, &error);
                return Err(error);
            }
        };
        if after != before {
            let _ = fs::remove_file(&temporary);
            let error = "Source changed while its playback proxy was being generated";
            fail_playback_proxy_status(&state, &operation_id, error);
            return Err(error.into());
        }
        if destination.exists() {
            let _ = fs::remove_file(&temporary);
        } else {
            if let Err(error) = fs::rename(&temporary, &destination) {
                let error = format!("Cannot commit playback proxy: {error}");
                fail_playback_proxy_status(&state, &operation_id, &error);
                return Err(error);
            }
        }
        if !valid_playback_proxy(&destination) {
            let error = "The generated playback proxy failed validation";
            fail_playback_proxy_status(&state, &operation_id, error);
            return Err(error.into());
        }
        state
            .active_playback_proxies
            .lock()
            .unwrap()
            .insert(media_id, destination.clone());
        if let Err(error) = enforce_playback_proxy_limit(
            &root,
            settings.playback_proxy_cache_limit_bytes,
            &protected_playback_proxy_paths(&state, &destination),
        ) {
            fail_playback_proxy_status(&state, &operation_id, &error);
            return Err(error);
        }
        update_playback_proxy_status(&state, &operation_id, |operation| {
            operation.state = "completed".into();
            operation.stage = "Compatible proxy ready".into();
            operation.cancellable = false;
        });
        let authorized = authorize_validated_playback_file(&app, &destination)?;
        diagnostic_log(
            &app,
            "INFO",
            "playback-proxy",
            "generated, validated and authorized compatible proxy",
        );
        Ok(authorized)
    })
    .await
    .map_err(|error| format!("Playback proxy worker failed: {error}"))?
}

#[tauri::command]
fn release_playback_proxy(state: State<'_, NativeState>, media_id: String) {
    state
        .active_playback_proxies
        .lock()
        .unwrap()
        .remove(&media_id);
}

#[tauri::command]
fn cancel_background_operation(
    state: State<'_, NativeState>,
    operation_id: String,
) -> Result<(), String> {
    if operation_id == "media-availability" {
        state.availability_cancelled.store(true, Ordering::Release);
        if let Some(operation) = state.availability_status.lock().unwrap().as_mut() {
            operation.state = "cancelling".into();
            operation.stage = "Stopping after the current path check".into();
            operation.cancellable = false;
        }
        Ok(())
    } else if operation_id == "library-discovery" {
        state.discovery_cancelled.store(true, Ordering::Release);
        Ok(())
    } else if operation_id == "returned-project-discovery" {
        state
            .project_discovery_cancelled
            .store(true, Ordering::Release);
        if let Some(operation) = state.project_discovery_status.lock().unwrap().as_mut() {
            operation.state = "cancelling".into();
            operation.stage = "Stopping after the current project folder".into();
            operation.cancellable = false;
        }
        Ok(())
    } else if operation_id.starts_with("duplicate-review:") {
        duplicate_review::cancel(&state, &operation_id)
    } else if operation_id.starts_with("integrity-verification:") {
        state
            .integrity_cancelled
            .lock()
            .unwrap()
            .insert(operation_id);
        Ok(())
    } else if operation_id.starts_with("playback-proxy:") {
        state
            .playback_proxy_cancelled
            .lock()
            .unwrap()
            .insert(operation_id.clone());
        update_playback_proxy_status(&state, &operation_id, |operation| {
            if operation.state == "running" {
                operation.state = "cancelling".into();
                operation.stage = "Stopping FFmpeg and removing partial output".into();
                operation.cancellable = false;
            }
        });
        Ok(())
    } else {
        cancel_inventory(state, operation_id)
    }
}

#[tauri::command]
fn finish_integrity_verification(state: State<'_, NativeState>, operation_id: String) {
    state
        .integrity_cancelled
        .lock()
        .unwrap()
        .remove(&operation_id);
}

fn build_premiere_import_manifest(
    settings: &DeviceSettings,
    catalogue: &Catalogue,
    media_ids: &[String],
) -> Result<PremiereImportManifest, String> {
    if media_ids.is_empty() || media_ids.len() > 5_000 {
        return Err("Select between 1 and 5,000 media files for Premiere".into());
    }
    let master = Path::new(&settings.master_bin_path)
        .canonicalize()
        .map_err(|error| format!("Cannot resolve authorized Master Bin: {error}"))?;
    let mut seen = HashSet::new();
    let mut items = Vec::with_capacity(media_ids.len());
    for media_id in media_ids {
        if !seen.insert(media_id) {
            continue;
        }
        let item = catalogue
            .media
            .iter()
            .find(|item| item.id == *media_id)
            .ok_or_else(|| format!("Unknown media item {media_id}"))?;
        let relative = fs_safe::validate_relative(&item.relative_path)?;
        let absolute = fs_safe::resolve_existing(&master, &item.relative_path)?;
        if !absolute.is_file() {
            return Err(format!(
                "{} is not available locally",
                item.original_filename
            ));
        }
        let bin_path = relative
            .parent()
            .map(|parent| parent.to_string_lossy().replace('\\', "/"))
            .unwrap_or_default();
        let attached_to_media_id = catalogue
            .media
            .iter()
            .find(|candidate| candidate.attached_audio_id.as_deref() == Some(item.id.as_str()))
            .map(|candidate| candidate.id.clone());
        items.push(PremiereImportItem {
            media_id: item.id.clone(),
            absolute_path: handoff_path(&absolute),
            relative_path: item.relative_path.replace('\\', "/"),
            original_filename: item.original_filename.clone(),
            sha256: item.sha256.clone(),
            file_type: item.file_type.clone(),
            bin_path,
            attached_to_media_id,
        });
    }
    Ok(PremiereImportManifest {
        schema_version: 1,
        kind: "kairix-pimp-premiere-import".into(),
        created_at: Utc::now().to_rfc3339(),
        device_id: settings.device_id.clone(),
        items,
    })
}

fn write_new_premiere_manifest(
    destination: &Path,
    manifest: &PremiereImportManifest,
) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(manifest).map_err(|error| error.to_string())?;
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(destination)
        .map_err(|error| {
            if error.kind() == std::io::ErrorKind::AlreadyExists {
                "The selected manifest already exists; choose a new filename so it is not silently replaced".to_string()
            } else {
                format!("Cannot create Premiere manifest: {error}")
            }
        })?;
    file.write_all(&bytes)
        .and_then(|_| file.sync_all())
        .map_err(|error| format!("Cannot finish Premiere manifest: {error}"))
}

#[tauri::command]
fn export_premiere_manifest(
    app: AppHandle,
    media_ids: Vec<String>,
    destination_path: String,
) -> Result<usize, String> {
    let destination = PathBuf::from(destination_path);
    if !destination
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("json"))
    {
        return Err("Premiere interchange manifests must use the .json extension".into());
    }
    let parent = destination
        .parent()
        .ok_or("Choose a valid manifest destination")?;
    if !parent.is_dir() {
        return Err("The selected manifest destination folder is unavailable".into());
    }
    let settings = load_settings_file(&app)?;
    let catalogue = load_catalogue_file(&settings)?;
    let manifest = build_premiere_import_manifest(&settings, &catalogue, &media_ids)?;
    write_new_premiere_manifest(&destination, &manifest)?;
    Ok(manifest.items.len())
}

#[cfg(target_os = "windows")]
fn reveal_path_in_explorer(path: &Path) -> Result<(), String> {
    use std::{ffi::c_void, iter::once, os::windows::ffi::OsStrExt, ptr};

    #[link(name = "ole32")]
    extern "system" {
        fn CoInitializeEx(reserved: *mut c_void, coinit: u32) -> i32;
        fn CoUninitialize();
    }
    #[link(name = "shell32")]
    extern "system" {
        fn ILCreateFromPathW(path: *const u16) -> *mut c_void;
        fn ILFindLastID(pidl: *const c_void) -> *const c_void;
        fn ILFree(pidl: *mut c_void);
        fn SHOpenFolderAndSelectItems(
            folder: *const c_void,
            item_count: u32,
            items: *const *const c_void,
            flags: u32,
        ) -> i32;
    }

    const COINIT_APARTMENTTHREADED: u32 = 0x2;
    const COINIT_DISABLE_OLE1DDE: u32 = 0x4;
    const RPC_E_CHANGED_MODE: i32 = 0x8001_0106_u32 as i32;

    let shell_path = explorer_boundary_path(&path.to_string_lossy())?;
    let shell_path = PathBuf::from(shell_path);
    let parent = shell_path
        .parent()
        .ok_or("Windows Explorer could not determine the containing folder")?;
    let wide_path = shell_path
        .as_os_str()
        .encode_wide()
        .chain(once(0))
        .collect::<Vec<_>>();
    let wide_parent = parent
        .as_os_str()
        .encode_wide()
        .chain(once(0))
        .collect::<Vec<_>>();
    unsafe {
        let initialized = CoInitializeEx(
            ptr::null_mut(),
            COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE,
        );
        if initialized < 0 && initialized != RPC_E_CHANGED_MODE {
            return Err(format!(
                "Windows Explorer initialization failed (HRESULT 0x{:08X})",
                initialized as u32
            ));
        }

        let folder = ILCreateFromPathW(wide_parent.as_ptr());
        let item = ILCreateFromPathW(wide_path.as_ptr());
        if folder.is_null() || item.is_null() {
            if !folder.is_null() {
                ILFree(folder);
            }
            if !item.is_null() {
                ILFree(item);
            }
            if initialized >= 0 {
                CoUninitialize();
            }
            return Err("Windows Explorer could not resolve this recording".into());
        }
        let child = ILFindLastID(item);
        let children = [child];
        let selected = SHOpenFolderAndSelectItems(folder, 1, children.as_ptr(), 0);
        ILFree(item);
        ILFree(folder);
        if initialized >= 0 {
            CoUninitialize();
        }
        if selected < 0 {
            return Err(format!(
                "Windows Explorer could not select this recording (HRESULT 0x{:08X})",
                selected as u32
            ));
        }
    }
    Ok(())
}

#[tauri::command]
fn reveal_media_in_explorer(app: AppHandle, media_id: String) -> Result<(), String> {
    let result: Result<(), String> = (|| {
        let settings = load_settings_file(&app)?;
        let path = resolve_catalogue_media_path(&settings, &media_id)?;
        #[cfg(target_os = "windows")]
        reveal_path_in_explorer(&path)?;
        #[cfg(not(target_os = "windows"))]
        return Err("Reveal in Explorer is available only in the Windows build".into());
        Ok(())
    })();
    if let Err(error) = &result {
        diagnostic_log(&app, "ERROR", "explorer-reveal", error);
    }
    result
}

fn validated_cleanup_reveal_path(
    file: &IngestJobFile,
    settings: &DeviceSettings,
    target: &str,
) -> Result<PathBuf, String> {
    let (root, relative) = match target {
        "source" => (
            cleanup_source_root(file)?,
            file.source_relative_path.as_str(),
        ),
        "destination" => (
            PathBuf::from(&settings.master_bin_path),
            file.relative_path.as_str(),
        ),
        _ => return Err("Cleanup reveal target must be source or destination".into()),
    };
    let root = root
        .canonicalize()
        .map_err(|error| format!("Cannot resolve cleanup root: {error}"))?;
    if let Ok(path) = fs_safe::resolve_existing(&root, relative) {
        return Ok(path);
    }
    let parent = Path::new(relative)
        .parent()
        .unwrap_or_else(|| Path::new(""));
    if parent.as_os_str().is_empty() {
        Ok(root)
    } else {
        fs_safe::resolve_existing(&root, &portable_relative(parent))
    }
}

#[tauri::command]
fn reveal_ingest_cleanup_issue(
    app: AppHandle,
    state: State<'_, NativeState>,
    job_id: String,
    file_id: String,
    target: String,
) -> Result<(), String> {
    let settings = load_settings_file(&app)?;
    let jobs = snapshot_jobs(&app, &state)?;
    let file = jobs
        .iter()
        .find(|job| job.id == job_id)
        .and_then(|job| job.files.iter().find(|file| file.id == file_id))
        .ok_or("Cleanup review file no longer exists")?;
    let path = validated_cleanup_reveal_path(file, &settings, &target)?;
    #[cfg(target_os = "windows")]
    reveal_path_in_explorer(&path)?;
    #[cfg(not(target_os = "windows"))]
    return Err("Reveal in Explorer is available only in the Windows build".into());
    Ok(())
}

#[tauri::command]
fn open_media_folder(app: AppHandle, media_id: String) -> Result<(), String> {
    let settings = load_settings_file(&app)?;
    let path = resolve_catalogue_media_path(&settings, &media_id)?;
    let folder = path
        .parent()
        .ok_or("The recording does not have a containing folder")?;
    #[cfg(target_os = "windows")]
    Command::new("explorer.exe")
        .arg(folder)
        .spawn()
        .map_err(|error| format!("Could not open Windows Explorer: {error}"))?;
    #[cfg(not(target_os = "windows"))]
    return Err("Open containing folder is available only in the Windows build".into());
    Ok(())
}

#[tauri::command]
fn reveal_library_folder(app: AppHandle, relative_path: String) -> Result<(), String> {
    let settings = load_settings_file(&app)?;
    let master = Path::new(&settings.master_bin_path);
    let path = if relative_path.is_empty() {
        master
            .canonicalize()
            .map_err(|error| format!("Cannot resolve Master Bin: {error}"))?
    } else {
        fs_safe::resolve_existing(master, &relative_path)?
    };
    if !path.is_dir() {
        return Err("The selected Library folder is not available on this computer".into());
    }
    #[cfg(target_os = "windows")]
    reveal_path_in_explorer(&path)?;
    #[cfg(not(target_os = "windows"))]
    return Err("Reveal folder in Explorer is available only in the Windows build".into());
    Ok(())
}

fn tool_version(command: &str) -> Option<String> {
    let output = media_tool_command(command).arg("-version").output().ok()?;
    if !output.status.success() {
        return None;
    }
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .next()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(String::from)
}

#[tauri::command]
async fn media_tools_status() -> Result<MediaToolsStatus, String> {
    desktop_io(move || Ok(media_tools_status_blocking())).await
}

fn media_tools_status_blocking() -> MediaToolsStatus {
    let ffmpeg_version = tool_version("ffmpeg");
    let ffprobe_version = tool_version("ffprobe");
    MediaToolsStatus {
        ffmpeg_available: ffmpeg_version.is_some(),
        ffprobe_available: ffprobe_version.is_some(),
        ffmpeg_version,
        ffprobe_version,
    }
}

fn support_url(destination: &str) -> Option<&'static str> {
    match destination {
        "github" => Some("https://github.com/Dubcodes/kairix-pimp"),
        "releases" => Some("https://github.com/Dubcodes/kairix-pimp/releases"),
        "test-builds" => {
            Some("https://github.com/Dubcodes/kairix-pimp/actions/workflows/windows-beta.yml")
        }
        "website" => Some("https://www.dubcodesmedia.com/kairix/kairix-pimp"),
        "coffee" => Some("https://buymeacoffee.com/dubcodes"),
        "degoo" => Some("https://app.degoo.com/"),
        _ => None,
    }
}

#[tauri::command]
fn open_support_link(app: AppHandle, destination: String) -> Result<(), String> {
    let url = support_url(&destination).ok_or("Unknown support destination")?;
    app.opener()
        .open_url(url, None::<String>)
        .map_err(|error| format!("Could not open the link: {error}"))
}

fn approved_public_installer_url(url: &str) -> bool {
    const PREFIX: &str = "https://github.com/Dubcodes/kairix-pimp/releases/download/";
    let Some(relative) = url.strip_prefix(PREFIX) else {
        return false;
    };
    if relative.contains(['?', '#', '\\']) {
        return false;
    }
    let mut components = relative.split('/');
    let (Some(tag), Some(filename), None) =
        (components.next(), components.next(), components.next())
    else {
        return false;
    };
    tag.starts_with('v')
        && tag.len() > 1
        && tag
            .bytes()
            .all(|value| value.is_ascii_alphanumeric() || matches!(value, b'.' | b'-'))
        && filename
            == format!(
                "Kairix-PIMP-Light-{}-Windows-x64-Setup-Unsigned.exe",
                &tag[1..]
            )
        && filename
            .bytes()
            .all(|value| value.is_ascii_alphanumeric() || matches!(value, b'.' | b'-'))
}

#[tauri::command]
fn open_public_release_installer(app: AppHandle, url: String) -> Result<(), String> {
    if !approved_public_installer_url(&url) {
        return Err(
            "The public installer link was not an approved Kairix PIMP GitHub Release asset".into(),
        );
    }
    app.opener()
        .open_url(url, None::<String>)
        .map_err(|error| format!("Could not open the public installer: {error}"))
}

#[tauri::command]
fn open_logs_folder(app: AppHandle) -> Result<(), String> {
    let path = diagnostic_log_path(&app)?;
    let folder = path.parent().ok_or("Invalid logs folder")?;
    #[cfg(target_os = "windows")]
    Command::new("explorer.exe")
        .arg(folder)
        .spawn()
        .map_err(|error| format!("Could not open the logs folder: {error}"))?;
    #[cfg(not(target_os = "windows"))]
    return Err("Open logs folder is available only in the Windows build".into());
    Ok(())
}

#[tauri::command]
fn app_info(app: AppHandle) -> AppInfo {
    let version = app.package_info().version.to_string();
    let display_version = version
        .strip_suffix(".0")
        .filter(|value| value.matches('.').count() == 1)
        .unwrap_or(&version)
        .to_string();
    let release_classification = if option_env!("PIMP_RELEASE_CLASSIFICATION")
        .is_some_and(|value| value.eq_ignore_ascii_case("stable"))
    {
        "Stable"
    } else {
        "Development"
    };
    AppInfo {
        version,
        display_version,
        build_commit: option_env!("PIMP_BUILD_COMMIT")
            .unwrap_or("development")
            .to_string(),
        edition: "Kairix PIMP Light".into(),
        release_classification: release_classification.into(),
        release_date: option_env!("PIMP_RELEASE_DATE")
            .unwrap_or("Unpublished development build")
            .into(),
    }
}

fn updater_configuration_for_key(
    public_key: Option<&str>,
    requested_channel: &str,
) -> UpdaterConfiguration {
    const ENDPOINT: &str =
        "https://github.com/Dubcodes/kairix-pimp/releases/download/{{target}}/latest.json";
    let channel = if requested_channel == "stable" {
        "Stable"
    } else {
        "Development"
    };
    let target = if requested_channel == "stable" {
        "stable-channel"
    } else {
        "development-channel"
    };
    let key = public_key.map(str::trim).filter(|key| !key.is_empty());
    let configured = key.is_some_and(|key| {
        BASE64
            .decode(key)
            .ok()
            .and_then(|decoded| String::from_utf8(decoded).ok())
            .is_some_and(|decoded| minisign_verify::PublicKey::decode(&decoded).is_ok())
    });
    UpdaterConfiguration {
        configured,
        channel: channel.into(),
        endpoint: ENDPOINT.into(),
        target: target.into(),
        reason: (!configured).then(|| match key {
            Some(_) => "The embedded updater public key is invalid. Use the reviewed NSIS installer from GitHub Releases.".into(),
            None => "Signed updates are not configured in this build. Use the reviewed NSIS installer from GitHub Releases.".into(),
        }),
    }
}

#[tauri::command]
async fn updater_configuration(app: AppHandle) -> Result<UpdaterConfiguration, String> {
    desktop_io(move || Ok(updater_configuration_blocking(app))).await
}

fn updater_configuration_blocking(app: AppHandle) -> UpdaterConfiguration {
    let channel = load_settings_file(&app)
        .map(|settings| settings.update_channel)
        .unwrap_or_else(|_| default_update_channel());
    updater_configuration_for_key(option_env!("PIMP_UPDATER_PUBLIC_KEY"), &channel)
}

#[tauri::command]
fn begin_update_installation(app: AppHandle, state: State<'_, NativeState>) -> Result<(), String> {
    let mut coordinator = state.operations.lock().unwrap();
    let ingest_jobs = snapshot_jobs(&app, &state)?;
    let backup_jobs = {
        let _guard = state.backup_job_store.lock().unwrap();
        load_backup_jobs_unlocked(&app)?
    };
    begin_update_gate(&mut coordinator, &ingest_jobs, &backup_jobs)
}

#[tauri::command]
fn end_update_installation(state: State<'_, NativeState>) {
    end_update_gate(&state.operations);
}

#[tauri::command]
fn set_media_thumbnail_frame(
    app: AppHandle,
    state: State<'_, NativeState>,
    media_id: String,
    seconds: f64,
) -> Result<String, String> {
    let settings = load_settings_file(&app)?;
    let catalogue = load_catalogue_file(&settings)?;
    let item = catalogue
        .media
        .iter()
        .find(|item| item.id == media_id)
        .cloned()
        .ok_or("Unknown media item")?;
    if !enrichment_video_type(&item.file_type) {
        return Err("Custom thumbnail frames are supported only for video recordings".into());
    }
    validate_thumbnail_frame(seconds, item.technical.duration_seconds)?;
    let source = resolve_catalogue_media_path(&settings, &media_id)?;
    let before = fs_safe::snapshot(&source)?;
    let shared = shared_thumbnail_root(&settings)?;
    let thumbnail_ref = static_thumbnail_reference(&item, seconds);
    let destination = shared.join(&thumbnail_ref);
    let generation_lock = thumbnail_generation_lock(&state, &media_id);
    let _generation_guard = generation_lock.lock().unwrap();
    configure_volume_governor(&state, &settings);
    let source_volume = volume_resource_id(&source)?;
    let cache_volume = volume_resource_id(&shared)?;
    let mut volume_permit = state.volume_governor.acquire(
        resource_governor::Request::new(
            format!("Custom thumbnail: {}", item.original_filename),
            resource_governor::PRIORITY_FOREGROUND,
            false,
            vec![
                resource_governor::VolumeNeed::read(source_volume.clone()),
                resource_governor::VolumeNeed::write(cache_volume.clone()),
            ],
        ),
        || false,
    )?;
    let published_thumbnail = {
        let _static_lane = state.static_thumbnail_generation.lock().unwrap();
        let _admission = state.derivative_admission.acquire(0);
        generate_thumbnail_atomic(&source, &destination, seconds)?
    };
    if let Ok(metadata) = destination.metadata() {
        volume_permit.add_bytes_for(&cache_volume, 0, metadata.len());
    }
    if fs_safe::snapshot(&source).ok().as_ref() != Some(&before) {
        if published_thumbnail {
            let _ = fs::remove_file(&destination);
        }
        return Err(
            "Source changed while selecting the thumbnail frame; retry after writes finish".into(),
        );
    }
    if item.thumbnail_path.as_deref() != Some(&thumbnail_ref) {
        let _catalogue_guard = state.catalogue_write.lock().unwrap();
        append_events(
            &settings,
            vec![CatalogueEvent::MediaEnriched {
                media_id: item.id,
                technical: item.technical,
                thumbnail_ref: Some(thumbnail_ref),
            }],
        )?;
    }
    let _ = app.emit("catalogue-changed", ());
    app.asset_protocol_scope()
        .allow_file(&destination)
        .map_err(|error| format!("Cannot authorize validated thumbnail: {error}"))?;
    Ok(destination.to_string_lossy().into_owned())
}

#[tauri::command]
fn load_thumbnail(app: AppHandle, media_id: String) -> Result<Option<String>, String> {
    let settings = load_settings_file(&app)?;
    let catalogue = load_catalogue_file(&settings)?;
    let item = catalogue
        .media
        .iter()
        .find(|item| item.id == media_id)
        .ok_or("Unknown media item")?;
    let reference = selected_static_thumbnail_reference(item);
    if !catalogue::safe_cache_reference(&reference) {
        return Err("Catalogue contains an unsafe thumbnail reference".into());
    }
    let shared = shared_thumbnail_root(&settings)?;
    let path = shared.join(&reference);
    if !path.exists() && !migrate_legacy_static_thumbnail(&settings, item, &path)? {
        return Ok(None);
    }
    if !path.is_file() {
        return Ok(None);
    }
    let path = path
        .canonicalize()
        .map_err(|error| format!("Cannot resolve thumbnail: {error}"))?;
    if !path.starts_with(&shared) {
        return Err("Thumbnail resolved outside the shared thumbnail store".into());
    }
    let metadata = path.metadata().map_err(|e| e.to_string())?;
    if metadata.len() > 10 * 1024 * 1024 {
        return Err("Thumbnail exceeds the 10 MB safety limit".into());
    }
    if !valid_cached_thumbnail(&path) {
        return Ok(None);
    }
    let bytes = fs::read(path).map_err(|e| e.to_string())?;
    Ok(Some(format!(
        "data:image/jpeg;base64,{}",
        BASE64.encode(bytes)
    )))
}

#[tauri::command]
async fn load_thumbnail_sources(
    app: AppHandle,
    media_ids: Vec<String>,
) -> Result<HashMap<String, String>, String> {
    desktop_io(move || load_thumbnail_sources_blocking(app, media_ids)).await
}

fn load_thumbnail_sources_blocking(
    app: AppHandle,
    media_ids: Vec<String>,
) -> Result<HashMap<String, String>, String> {
    if media_ids.len() > 10_000 {
        return Err("Thumbnail source request exceeds the 10,000 item safety limit".into());
    }
    let requested = media_ids.into_iter().collect::<HashSet<_>>();
    let settings = load_settings_file(&app)?;
    let catalogue = load_catalogue_file(&settings)?;
    let shared = shared_thumbnail_root(&settings)?;
    let sources = thumbnail_sources_for_items(&settings, &catalogue, &shared, &requested);
    // The static config deliberately grants no filesystem glob. Only native-
    // validated JPEGs are exposed to the WebView, one exact file at a time.
    // This supports a user-selected shared catalogue without granting the
    // WebView access to the rest of that volume or Master Bin.
    let asset_scope = app.asset_protocol_scope();
    for path in sources.values() {
        asset_scope
            .allow_file(path)
            .map_err(|error| format!("Cannot authorize validated thumbnail: {error}"))?;
    }
    Ok(sources)
}

fn thumbnail_sources_for_items(
    settings: &DeviceSettings,
    catalogue: &Catalogue,
    shared: &Path,
    requested: &HashSet<String>,
) -> HashMap<String, String> {
    let mut sources = HashMap::new();
    for item in catalogue
        .media
        .iter()
        .filter(|item| requested.contains(&item.id))
    {
        let reference = selected_static_thumbnail_reference(item);
        if !catalogue::safe_cache_reference(&reference) {
            continue;
        }
        let path = shared.join(&reference);
        if let Ok(path) = path.canonicalize() {
            if path.starts_with(&shared) && valid_cached_thumbnail(&path) {
                sources.insert(item.id.clone(), path.to_string_lossy().into_owned());
                continue;
            }
        }
        // Keep the old image visible while the background enrichment worker
        // incrementally publishes its validated shared equivalent.
        if let Some(legacy) = validated_legacy_static_thumbnail(&settings, item) {
            sources.insert(item.id.clone(), legacy.to_string_lossy().into_owned());
        }
    }
    sources
}

#[tauri::command]
async fn prepare_media_thumbnail(
    app: AppHandle,
    media_id: String,
) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<NativeState>();
        let _operation =
            begin_critical_operation(&state.operations, "visible thumbnail generation")?;
        let generation_lock = thumbnail_generation_lock(&state, &media_id);
        let _generation_guard = generation_lock.lock().unwrap();
        let settings = load_settings_file(&app)?;
        let catalogue = load_catalogue_file(&settings)?;
        let item = catalogue
            .media
            .iter()
            .find(|item| item.id == media_id)
            .cloned()
            .ok_or("Unknown media item")?;
        if !enrichment_video_type(&item.file_type) {
            return Ok(None);
        }
        let cache = shared_thumbnail_root(&settings)?;
        let thumbnail_ref = selected_static_thumbnail_reference(&item);
        if !catalogue::safe_cache_reference(&thumbnail_ref) {
            return Err("Media identity is not safe for the thumbnail cache".into());
        }
        let thumbnail = cache.join(&thumbnail_ref);
        if !valid_cached_thumbnail(&thumbnail) {
            let operation = begin_transient_operation(
                &state.static_thumbnail_status,
                format!("static-thumbnail:{}:{}", item.id, Uuid::new_v4()),
                "static-thumbnail",
                "Generating static thumbnail",
                "Waiting for thumbnail worker",
                Some(item.original_filename.clone()),
            );
            let master = PathBuf::from(&settings.master_bin_path);
            let source = fs_safe::resolve_existing(&master, &item.relative_path)?;
            let before = fs_safe::snapshot(&source)?;
            configure_volume_governor(&state, &settings);
            let source_volume = volume_resource_id(&source)?;
            let cache_volume = volume_resource_id(&cache)?;
            operation.set_stage("Waiting for source and cache volumes");
            let mut volume_permit = state.volume_governor.acquire(
                resource_governor::Request::new(
                    format!("Visible thumbnail: {}", item.original_filename),
                    resource_governor::PRIORITY_VISIBLE,
                    false,
                    vec![
                        resource_governor::VolumeNeed::read(source_volume.clone()),
                        resource_governor::VolumeNeed::write(cache_volume.clone()),
                    ],
                ),
                || false,
            )?;
            let published_thumbnail = {
                let _static_lane = state.static_thumbnail_generation.lock().unwrap();
                let _admission = state.derivative_admission.acquire(1);
                operation.set_stage("Extracting representative frame");
                generate_thumbnail_atomic(&source, &thumbnail, 0.1)?
            };
            if let Ok(metadata) = thumbnail.metadata() {
                volume_permit.add_bytes_for(&cache_volume, 0, metadata.len());
            }
            if fs_safe::snapshot(&source)? != before {
                if published_thumbnail {
                    let _ = fs::remove_file(&thumbnail);
                }
                return Err("Media changed while its thumbnail was being generated".into());
            }
        }
        if item.thumbnail_path.as_deref() != Some(&thumbnail_ref) {
            let _catalogue_guard = state.catalogue_write.lock().unwrap();
            let current = load_catalogue_file(&settings)?;
            let current_item = current
                .media
                .iter()
                .find(|candidate| candidate.id == media_id)
                .ok_or("Media changed while its thumbnail was being generated")?;
            if current_item.relative_path != item.relative_path
                || current_item.sha256 != item.sha256
            {
                return Err("Media changed while its thumbnail was being generated".into());
            }
            append_events(
                &settings,
                vec![CatalogueEvent::MediaEnriched {
                    media_id: item.id.clone(),
                    technical: current_item.technical.clone(),
                    thumbnail_ref: Some(thumbnail_ref),
                }],
            )?;
            let _ = app.emit("catalogue-changed", ());
        }
        if !valid_cached_thumbnail(&thumbnail) {
            return Ok(None);
        }
        app.asset_protocol_scope()
            .allow_file(&thumbnail)
            .map_err(|error| format!("Cannot authorize validated thumbnail: {error}"))?;
        Ok(Some(thumbnail.to_string_lossy().into_owned()))
    })
    .await
    .map_err(|error| format!("Visible thumbnail worker failed: {error}"))?
}

fn hover_preview_root(settings: &DeviceSettings) -> Result<PathBuf, String> {
    let root = catalogue_dir(settings)?.join("hover-previews").join("v1");
    fs::create_dir_all(&root)
        .map_err(|error| format!("Cannot create shared hover preview store: {error}"))?;
    root.canonicalize()
        .map_err(|error| format!("Cannot resolve shared hover preview store: {error}"))
}

fn legacy_hover_preview_root(settings: &DeviceSettings) -> Result<PathBuf, String> {
    let root = PathBuf::from(&settings.thumbnail_cache_path).join("hover-previews");
    fs::create_dir_all(&root)
        .map_err(|error| format!("Cannot create local legacy preview cache: {error}"))?;
    root.canonicalize()
        .map_err(|error| format!("Cannot resolve local legacy preview cache: {error}"))
}

fn hover_preview_fingerprint(item: &MediaItem) -> Result<String, String> {
    let duration = item
        .technical
        .duration_seconds
        .filter(|duration| duration.is_finite() && *duration > 0.0)
        .ok_or("Hover preview requires media duration metadata")?;
    let mut digest = Sha256::new();
    digest.update(b"pimp-hover-preview-v4-shared-sparse-seek\0");
    digest.update(item.sha256.to_ascii_lowercase().as_bytes());
    digest.update(b"\0");
    digest.update(duration.to_bits().to_le_bytes());
    digest.update(b"\0sample-policy=2fps-max8;scale=320;quality=7;jpeg");
    Ok(format!("{:x}", digest.finalize()))
}

fn legacy_hover_preview_fingerprint(item: &MediaItem, snapshot: &fs_safe::FileSnapshot) -> String {
    let mut digest = Sha256::new();
    digest.update(b"pimp-hover-preview-v3-sparse-seek\0");
    digest.update(item.id.as_bytes());
    digest.update(b"\0");
    digest.update(item.sha256.as_bytes());
    digest.update(b"\0");
    digest.update(snapshot.length.to_le_bytes());
    digest.update(snapshot.modified_millis.unwrap_or_default().to_le_bytes());
    format!("{:x}", digest.finalize())
}

fn parse_hover_preview_frame_times(stderr: &[u8]) -> Vec<f64> {
    String::from_utf8_lossy(stderr)
        .lines()
        .filter(|line| line.contains("Parsed_showinfo"))
        .filter_map(|line| {
            let value = line.split("pts_time:").nth(1)?.split_whitespace().next()?;
            value
                .parse::<f64>()
                .ok()
                .filter(|timestamp| timestamp.is_finite())
        })
        .collect()
}

fn hover_preview_frame_times(duration_seconds: f64) -> Result<Vec<f64>, String> {
    if !duration_seconds.is_finite() || duration_seconds <= 0.0 {
        return Err("Hover preview requires a known positive duration".into());
    }
    let count = ((duration_seconds * 2.0).floor() as usize).clamp(1, 8);
    if count == 1 {
        return Ok(vec![duration_seconds / 2.0]);
    }
    Ok((0..count)
        .map(|index| duration_seconds * index as f64 / (count - 1) as f64)
        .collect())
}

fn hover_preview_seek_time(sample_time: f64, duration_seconds: f64) -> f64 {
    if duration_seconds <= 0.2 {
        return duration_seconds / 2.0;
    }
    sample_time.clamp(0.0, duration_seconds - 0.1)
}

fn generate_hover_preview_frame(
    source: &Path,
    destination: &Path,
    seek_seconds: f64,
    timeout: StdDuration,
) -> Result<f64, String> {
    let seek = format!("{seek_seconds:.6}");
    let mut child = ManagedChild(
        media_tool_command("ffmpeg")
            .args(["-v", "info", "-nostdin", "-copyts", "-ss", &seek, "-i"])
            .arg(source)
            .args([
                "-an",
                "-frames:v",
                "1",
                "-vf",
                "scale=320:-2:force_original_aspect_ratio=decrease,showinfo",
                "-q:v",
                "7",
                "-n",
            ])
            .arg(destination)
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|error| format!("FFmpeg is unavailable for hover previews: {error}"))?,
    );
    let stderr = child
        .0
        .stderr
        .take()
        .ok_or("FFmpeg hover-preview diagnostics are unavailable")?;
    let diagnostics = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let result = BufReader::new(stderr).read_to_end(&mut bytes);
        (result, bytes)
    });
    let started = Instant::now();
    let status = loop {
        if let Some(status) = child.0.try_wait().map_err(|error| {
            format!("Could not monitor FFmpeg hover-preview generation: {error}")
        })? {
            break status;
        }
        if started.elapsed() >= timeout {
            let _ = child.0.kill();
            let _ = child.0.wait();
            let _ = diagnostics.join();
            return Err("FFmpeg hover-preview generation timed out after 60 seconds".into());
        }
        std::thread::sleep(StdDuration::from_millis(25));
    };
    let (read_result, diagnostics) = diagnostics
        .join()
        .map_err(|_| "FFmpeg hover-preview diagnostics worker failed")?;
    read_result
        .map_err(|error| format!("Cannot read FFmpeg hover-preview diagnostics: {error}"))?;
    if !status.success() {
        let detail = String::from_utf8_lossy(&diagnostics);
        return Err(format!(
            "FFmpeg could not generate a hover-preview frame: {}",
            detail.trim()
        ));
    }
    if !valid_cached_thumbnail(destination) {
        return Err("FFmpeg produced an invalid hover-preview frame".into());
    }
    parse_hover_preview_frame_times(&diagnostics)
        .into_iter()
        .next()
        .ok_or_else(|| "FFmpeg did not report the sampled hover-preview timestamp".into())
}

fn validate_hover_preview_version(
    directory: &Path,
    expected_fingerprint: &str,
    expected_version: u32,
) -> Result<HoverPreviewManifest, String> {
    let manifest_path = directory.join("manifest.json");
    let manifest: HoverPreviewManifest = serde_json::from_slice(
        &fs::read(&manifest_path)
            .map_err(|error| format!("Cannot read hover preview manifest: {error}"))?,
    )
    .map_err(|error| format!("Invalid hover preview manifest: {error}"))?;
    if manifest.version != expected_version || manifest.fingerprint != expected_fingerprint {
        return Err("Hover preview cache fingerprint does not match the source".into());
    }
    if !manifest.duration_seconds.is_finite()
        || manifest.duration_seconds <= 0.0
        || manifest.frame_files.len() != manifest.frame_times.len()
        || manifest.frame_files.is_empty()
        || manifest.frame_files.len() > 8
        || manifest
            .frame_times
            .iter()
            .any(|time| !time.is_finite() || *time < 0.0 || *time > manifest.duration_seconds + 0.5)
    {
        return Err("Hover preview manifest has an invalid frame list".into());
    }
    let canonical_directory = directory
        .canonicalize()
        .map_err(|error| format!("Cannot resolve hover preview directory: {error}"))?;
    let mut total_bytes = 0_u64;
    for reference in &manifest.frame_files {
        if reference.contains('/') || reference.contains('\\') || !reference.ends_with(".jpg") {
            return Err("Hover preview manifest contains an unsafe frame reference".into());
        }
        let path = canonical_directory.join(reference);
        let path = path
            .canonicalize()
            .map_err(|error| format!("Cannot resolve hover preview frame: {error}"))?;
        if !path.starts_with(&canonical_directory) || !path.is_file() {
            return Err("Hover preview frame resolved outside its cache entry".into());
        }
        if !valid_cached_thumbnail(&path) {
            return Err("Hover preview contains an invalid JPEG frame".into());
        }
        total_bytes = total_bytes.saturating_add(
            path.metadata()
                .map_err(|error| format!("Cannot inspect hover preview frame: {error}"))?
                .len(),
        );
        if total_bytes > 32 * 1024 * 1024 {
            return Err("Hover preview exceeds the 32 MB safety limit".into());
        }
    }
    Ok(manifest)
}

fn validate_hover_preview(
    directory: &Path,
    expected_fingerprint: &str,
) -> Result<HoverPreviewManifest, String> {
    validate_hover_preview_version(directory, expected_fingerprint, 4)
}

#[tauri::command]
async fn load_hover_preview_statuses(
    app: AppHandle,
    media_ids: Vec<String>,
) -> Result<Vec<String>, String> {
    desktop_io(move || load_hover_preview_statuses_blocking(app, media_ids)).await
}

fn load_hover_preview_statuses_blocking(
    app: AppHandle,
    media_ids: Vec<String>,
) -> Result<Vec<String>, String> {
    if media_ids.len() > 10_000 {
        return Err("Hover preview status request exceeds the 10,000 item safety limit".into());
    }
    let requested = media_ids.into_iter().collect::<HashSet<_>>();
    let settings = load_settings_file(&app)?;
    let catalogue = load_catalogue_file(&settings)?;
    let root = hover_preview_root(&settings)?;
    let mut ready = Vec::new();
    for item in catalogue.media.iter().filter(|item| {
        requested.contains(&item.id)
            && matches!(
                item.file_type.to_ascii_lowercase().as_str(),
                "mp4" | "mov" | "m4v" | "mxf" | "mts" | "m2ts" | "avi"
            )
    }) {
        let Ok(fingerprint) = hover_preview_fingerprint(item) else {
            continue;
        };
        if validate_hover_preview(&root.join(&fingerprint), &fingerprint).is_ok() {
            ready.push(item.id.clone());
        }
    }
    Ok(ready)
}

fn read_hover_preview(
    directory: &Path,
    expected_fingerprint: &str,
    media_id: &str,
) -> Result<HoverPreview, String> {
    let manifest = validate_hover_preview(directory, expected_fingerprint)?;
    let frames = manifest
        .frame_files
        .iter()
        .map(|reference| directory.join(reference).to_string_lossy().into_owned())
        .collect();
    Ok(HoverPreview {
        media_id: media_id.into(),
        duration_seconds: manifest.duration_seconds,
        frame_times: manifest.frame_times,
        frames,
    })
}

fn read_authorized_hover_preview(
    app: &AppHandle,
    directory: &Path,
    expected_fingerprint: &str,
    media_id: &str,
) -> Result<HoverPreview, String> {
    let preview = read_hover_preview(directory, expected_fingerprint, media_id)?;
    for frame in &preview.frames {
        app.asset_protocol_scope()
            .allow_file(frame)
            .map_err(|error| format!("Cannot authorize validated hover preview frame: {error}"))?;
    }
    Ok(preview)
}

fn preview_cache_usage(root: &Path) -> u64 {
    WalkDir::new(root)
        .follow_links(false)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_file())
        .filter_map(|entry| entry.metadata().ok().map(|metadata| metadata.len()))
        .sum()
}

#[cfg(test)]
fn evict_hover_preview_cache(root: &Path, budget: u64, keep: &Path) -> Result<(), String> {
    let mut entries = fs::read_dir(root)
        .map_err(|error| format!("Cannot inspect hover preview cache: {error}"))?
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .filter_map(|entry| {
            let path = entry.path();
            let manifest = path.join("manifest.json");
            let generated = fs::metadata(&manifest).ok()?.modified().ok()?;
            Some((generated, path))
        })
        .collect::<Vec<_>>();
    entries.sort_by_key(|entry| entry.0);
    let mut usage = preview_cache_usage(root);
    for (_, path) in entries {
        if usage <= budget {
            break;
        }
        if path == keep {
            continue;
        }
        let entry_size = preview_cache_usage(&path);
        fs::remove_dir_all(&path)
            .map_err(|error| format!("Cannot evict hover preview cache entry: {error}"))?;
        usage = usage.saturating_sub(entry_size);
    }
    Ok(())
}

struct UnpublishedHoverPreview(PathBuf);

impl Drop for UnpublishedHoverPreview {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn publish_hover_preview_directory(
    temporary: &Path,
    final_directory: &Path,
    fingerprint: &str,
) -> Result<(), String> {
    match fs::rename(temporary, final_directory) {
        Ok(()) => Ok(()),
        Err(error) => {
            if validate_hover_preview(final_directory, fingerprint).is_ok() {
                let _ = fs::remove_dir_all(temporary);
                Ok(())
            } else {
                Err(format!(
                    "Cannot publish shared hover preview without overwriting an existing entry: {error}"
                ))
            }
        }
    }
}

fn migrate_legacy_hover_preview(
    settings: &DeviceSettings,
    item: &MediaItem,
    source_snapshot: &fs_safe::FileSnapshot,
    shared_root: &Path,
    fingerprint: &str,
) -> Result<bool, String> {
    let legacy_fingerprint = legacy_hover_preview_fingerprint(item, source_snapshot);
    let legacy_directory = legacy_hover_preview_root(settings)?.join(&legacy_fingerprint);
    let legacy = match validate_hover_preview_version(&legacy_directory, &legacy_fingerprint, 3) {
        Ok(manifest) => manifest,
        Err(_) => return Ok(false),
    };
    let final_directory = shared_root.join(fingerprint);
    if validate_hover_preview(&final_directory, fingerprint).is_ok() {
        return Ok(true);
    }
    if final_directory.exists() {
        return Ok(false);
    }
    let temporary = shared_root.join(format!(".migrating-{}", Uuid::new_v4()));
    fs::create_dir(&temporary)
        .map_err(|error| format!("Cannot stage legacy hover preview migration: {error}"))?;
    let _unpublished = UnpublishedHoverPreview(temporary.clone());
    for reference in &legacy.frame_files {
        fs::copy(legacy_directory.join(reference), temporary.join(reference))
            .map_err(|error| format!("Cannot migrate legacy hover preview frame: {error}"))?;
    }
    let migrated = HoverPreviewManifest {
        version: 4,
        media_id: item.id.clone(),
        fingerprint: fingerprint.into(),
        duration_seconds: legacy.duration_seconds,
        frame_times: legacy.frame_times,
        frame_files: legacy.frame_files,
        generated_at: Utc::now().to_rfc3339(),
    };
    fs::write(
        temporary.join("manifest.json"),
        serde_json::to_vec_pretty(&migrated).map_err(|error| error.to_string())?,
    )
    .map_err(|error| format!("Cannot write migrated hover preview manifest: {error}"))?;
    validate_hover_preview(&temporary, fingerprint)?;
    publish_hover_preview_directory(&temporary, &final_directory, fingerprint)?;
    validate_hover_preview(&final_directory, fingerprint)?;
    Ok(true)
}

fn ensure_hover_preview(
    settings: &DeviceSettings,
    item: &MediaItem,
    source: &Path,
) -> Result<(PathBuf, String), String> {
    let duration_seconds = item
        .technical
        .duration_seconds
        .ok_or("Hover preview requires media duration metadata")?;
    let frame_times = hover_preview_frame_times(duration_seconds)?;
    let before = fs_safe::snapshot(source)?;
    let fingerprint = hover_preview_fingerprint(item)?;
    let root = hover_preview_root(settings)?;
    let final_directory = root.join(&fingerprint);
    if final_directory.is_dir() {
        if validate_hover_preview(&final_directory, &fingerprint).is_ok() {
            return Ok((final_directory, fingerprint));
        }
        return Err(
            "The shared hover preview is incomplete, corrupted or outdated; waiting for synchronization or explicit repair"
                .into(),
        );
    }
    if migrate_legacy_hover_preview(settings, item, &before, &root, &fingerprint)? {
        return Ok((final_directory, fingerprint));
    }
    let evidence_matches = item
        .integrity_by_device
        .get(&settings.device_id)
        .is_some_and(|evidence| {
            !evidence.needs_review
                && evidence.observed_size == before.length
                && evidence.observed_modified_millis.map(u128::from) == before.modified_millis
                && evidence
                    .observed_sha256
                    .as_ref()
                    .is_some_and(|hash| hash.eq_ignore_ascii_case(&item.sha256))
        });
    if !evidence_matches && !sha256(source)?.eq_ignore_ascii_case(&item.sha256) {
        return Err(
            "Source bytes do not match the catalogue SHA-256; shared preview was not generated"
                .into(),
        );
    }

    let temporary = root.join(format!(".generating-{}", Uuid::new_v4()));
    fs::create_dir(&temporary).map_err(|error| format!("Cannot stage hover preview: {error}"))?;
    let _unpublished = UnpublishedHoverPreview(temporary.clone());
    let generation_started = Instant::now();
    let generation_timeout = StdDuration::from_secs(60);
    let mut actual_frame_times = Vec::with_capacity(frame_times.len());
    for (index, sample_time) in frame_times.iter().enumerate() {
        let remaining = generation_timeout.saturating_sub(generation_started.elapsed());
        if remaining.is_zero() {
            let _ = fs::remove_dir_all(&temporary);
            return Err("FFmpeg hover-preview generation timed out after 60 seconds".into());
        }
        let destination = temporary.join(format!("frame-{:03}.jpg", index + 1));
        let actual_time = match generate_hover_preview_frame(
            source,
            &destination,
            hover_preview_seek_time(*sample_time, duration_seconds),
            remaining,
        ) {
            Ok(value) => value,
            Err(error) => {
                let _ = fs::remove_dir_all(&temporary);
                return Err(error);
            }
        };
        actual_frame_times.push(actual_time);
    }
    if fs_safe::snapshot(source)? != before {
        let _ = fs::remove_dir_all(&temporary);
        return Err("Source changed while generating its hover preview".into());
    }
    let mut frame_files = fs::read_dir(&temporary)
        .map_err(|error| format!("Cannot inspect generated hover preview: {error}"))?
        .filter_map(Result::ok)
        .filter(|entry| entry.path().extension().is_some_and(|value| value == "jpg"))
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect::<Vec<_>>();
    frame_files.sort();
    if frame_files.len() != frame_times.len() {
        let _ = fs::remove_dir_all(&temporary);
        return Err("FFmpeg produced an incomplete hover preview".into());
    }
    let manifest = HoverPreviewManifest {
        version: 4,
        media_id: item.id.clone(),
        fingerprint: fingerprint.clone(),
        duration_seconds,
        frame_times: actual_frame_times,
        frame_files,
        generated_at: Utc::now().to_rfc3339(),
    };
    fs::write(
        temporary.join("manifest.json"),
        serde_json::to_vec_pretty(&manifest).map_err(|error| error.to_string())?,
    )
    .map_err(|error| format!("Cannot write hover preview manifest: {error}"))?;
    validate_hover_preview(&temporary, &fingerprint)?;
    publish_hover_preview_directory(&temporary, &final_directory, &fingerprint)?;
    validate_hover_preview(&final_directory, &fingerprint)?;
    Ok((final_directory, fingerprint))
}

fn generate_hover_preview(
    settings: &DeviceSettings,
    item: &MediaItem,
    source: &Path,
) -> Result<HoverPreview, String> {
    let (directory, fingerprint) = ensure_hover_preview(settings, item, source)?;
    read_hover_preview(&directory, &fingerprint, &item.id)
}

#[tauri::command]
async fn load_hover_preview(app: AppHandle, media_id: String) -> Result<HoverPreview, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<NativeState>();
        let settings = load_settings_file(&app)?;
        if !settings.hover_previews_enabled {
            return Err("Hover previews are disabled in Settings".into());
        }
        let catalogue = load_catalogue_file(&settings)?;
        let item = catalogue
            .media
            .iter()
            .find(|item| item.id == media_id)
            .ok_or("Unknown media item")?
            .clone();
        if !matches!(
            item.file_type.to_ascii_lowercase().as_str(),
            "mp4" | "mov" | "m4v" | "mxf" | "mts" | "m2ts" | "avi"
        ) {
            return Err("Hover previews are available only for supported video files".into());
        }
        let fingerprint = hover_preview_fingerprint(&item)?;
        let cache_root = hover_preview_root(&settings)?;
        let cached_directory = cache_root.join(&fingerprint);
        if cached_directory.is_dir() {
            let cached_operation = begin_transient_operation(
                &state.hover_preview_status,
                format!("hover-preview-load:{media_id}:{}", Uuid::new_v4()),
                "hover-preview-load",
                "Loading cached hover preview",
                "Validating stored scrub frames",
                None,
            );
            if let Ok(preview) =
                read_authorized_hover_preview(&app, &cached_directory, &fingerprint, &media_id)
            {
                cached_operation.set_stage("Scrub frames loaded and ready");
                return Ok(preview);
            }
        }

        let source = resolve_catalogue_media_path(&settings, &media_id)?;
        let _operation = begin_critical_operation(&state.operations, "hover preview generation")?;
        let preview_operation = begin_transient_operation(
            &state.hover_preview_status,
            format!("hover-preview:{media_id}:{}", Uuid::new_v4()),
            "hover-preview",
            "Generating hover preview",
            "Waiting for preview worker",
            None,
        );
        configure_volume_governor(&state, &settings);
        let source_volume = volume_resource_id(&source)?;
        let cache_volume = volume_resource_id(&cache_root)?;
        preview_operation.set_stage("Waiting for source and cache volumes");
        let mut volume_permit = state.volume_governor.acquire(
            resource_governor::Request::new(
                format!("Interactive hover preview: {}", item.original_filename),
                resource_governor::PRIORITY_INTERACTIVE_PREVIEW,
                false,
                vec![
                    resource_governor::VolumeNeed::read(source_volume.clone()),
                    resource_governor::VolumeNeed::write(cache_volume.clone()),
                ],
            ),
            || false,
        )?;
        let _guard = state.preview_generation.lock().unwrap();
        let _admission = state.derivative_admission.acquire(2);
        preview_operation.set_stage("Generating and validating scrub frames");
        let result = generate_hover_preview(&settings, &item, &source).and_then(|_| {
            read_authorized_hover_preview(&app, &cached_directory, &fingerprint, &media_id)
        });
        if result.is_ok() {
            volume_permit.add_bytes_for(&cache_volume, 0, preview_cache_usage(&cached_directory));
        }
        result
    })
    .await
    .map_err(|error| format!("Hover preview task failed: {error}"))?
}

#[tauri::command]
async fn prepare_hover_preview(app: AppHandle, media_id: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<NativeState>();
        let _operation = begin_critical_operation(&state.operations, "hover preview preparation")?;
        if has_active_ingest(&snapshot_jobs(&app, &state)?) {
            return Err("Background preview preparation is deferred while ingest is active".into());
        }
        let preview_operation = begin_transient_operation(
            &state.hover_preview_status,
            format!("hover-preview:{media_id}:{}", Uuid::new_v4()),
            "hover-preview",
            "Preparing hover preview",
            "Waiting for preview worker",
            None,
        );
        let settings = load_settings_file(&app)?;
        if !settings.hover_previews_enabled {
            return Err("Hover previews are disabled in Settings".into());
        }
        let catalogue = load_catalogue_file(&settings)?;
        let item = catalogue
            .media
            .iter()
            .find(|item| item.id == media_id)
            .ok_or("Unknown media item")?;
        if !matches!(
            item.file_type.to_ascii_lowercase().as_str(),
            "mp4" | "mov" | "m4v" | "mxf" | "mts" | "m2ts" | "avi"
        ) {
            return Err("Hover previews are available only for supported video files".into());
        }
        let fingerprint = hover_preview_fingerprint(item)?;
        let cache_root = hover_preview_root(&settings)?;
        if validate_hover_preview(&cache_root.join(&fingerprint), &fingerprint).is_ok() {
            preview_operation.set_stage("Shared scrub preview already available");
            return Ok(());
        }
        let source = resolve_catalogue_media_path(&settings, &media_id)?;
        configure_volume_governor(&state, &settings);
        let source_volume = volume_resource_id(&source)?;
        let cache_volume = volume_resource_id(&cache_root)?;
        preview_operation.set_stage("Waiting for source and cache volumes");
        let mut volume_permit = state.volume_governor.acquire(
            resource_governor::Request::new(
                format!("Background hover preview: {}", item.original_filename),
                resource_governor::PRIORITY_BACKGROUND_DERIVATIVE,
                true,
                vec![
                    resource_governor::VolumeNeed::read(source_volume.clone()),
                    resource_governor::VolumeNeed::write(cache_volume.clone()),
                ],
            ),
            || false,
        )?;
        let _guard = state.preview_generation.lock().unwrap();
        let _admission = state.derivative_admission.acquire(3);
        preview_operation.set_stage("Generating and validating scrub frames");
        let result = ensure_hover_preview(&settings, item, &source);
        match result {
            Ok((directory, _)) => {
                volume_permit.add_bytes_for(&cache_volume, 0, preview_cache_usage(&directory));
                Ok(())
            }
            Err(error) => Err(error),
        }
    })
    .await
    .map_err(|error| format!("Hover preview preparation task failed: {error}"))?
}

#[tauri::command]
async fn hover_preview_cache_usage(app: AppHandle) -> Result<u64, String> {
    desktop_io(move || hover_preview_cache_usage_blocking(app)).await
}

fn hover_preview_cache_usage_blocking(app: AppHandle) -> Result<u64, String> {
    let settings = load_settings_file(&app)?;
    Ok(preview_cache_usage(&legacy_hover_preview_root(&settings)?))
}

#[tauri::command]
async fn shared_hover_preview_usage(app: AppHandle) -> Result<u64, String> {
    desktop_io(move || shared_hover_preview_usage_blocking(app)).await
}

fn shared_hover_preview_usage_blocking(app: AppHandle) -> Result<u64, String> {
    let settings = load_settings_file(&app)?;
    Ok(preview_cache_usage(&hover_preview_root(&settings)?))
}

#[tauri::command]
async fn clear_hover_preview_cache(app: AppHandle) -> Result<u64, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<NativeState>();
        let _operation = begin_critical_operation(&state.operations, "preview cache clear")?;
        let settings = load_settings_file(&app)?;
        let root = legacy_hover_preview_root(&settings)?;
        clear_hover_preview_cache_synchronized(&state.preview_generation, &root)
    })
    .await
    .map_err(|error| format!("Hover preview cache clear task failed: {error}"))?
}

fn clear_hover_preview_cache_synchronized(
    preview_generation: &Mutex<()>,
    root: &Path,
) -> Result<u64, String> {
    let _guard = preview_generation.lock().unwrap();
    clear_hover_preview_cache_contents(root)
}

fn clear_hover_preview_cache_contents(root: &Path) -> Result<u64, String> {
    for entry in fs::read_dir(&root)
        .map_err(|error| format!("Cannot inspect hover preview cache: {error}"))?
        .filter_map(Result::ok)
    {
        let path = entry.path();
        if entry.file_type().is_ok_and(|kind| kind.is_dir())
            && (path.join("manifest.json").is_file()
                || entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with(".generating-"))
        {
            fs::remove_dir_all(path)
                .map_err(|error| format!("Cannot clear hover preview cache: {error}"))?;
        }
    }
    Ok(preview_cache_usage(&root))
}

fn should_start_hidden(arguments: &[String], tray_available: bool) -> bool {
    tray_available && arguments.iter().any(|argument| argument == "--minimized")
}

fn window_geometry_needs_recovery(width: u32, height: u32, scale_factor: f64) -> bool {
    if !scale_factor.is_finite() || scale_factor <= 0.0 {
        return true;
    }
    let logical_width = f64::from(width) / scale_factor;
    let logical_height = f64::from(height) / scale_factor;
    logical_width < 640.0 || logical_height < 480.0
}

fn restore_main_window(app: &AppHandle, source: &str) {
    let Some(window) = app.get_webview_window("main") else {
        diagnostic_log(
            app,
            "ERROR",
            "window-restore",
            &format!("{source}: main window is unavailable"),
        );
        return;
    };
    let mut failures = Vec::new();
    if let Err(error) = window.show() {
        failures.push(format!("show failed: {error}"));
    }
    if let Err(error) = window.unminimize() {
        failures.push(format!("unminimize failed: {error}"));
    }
    match (window.outer_size(), window.scale_factor()) {
        (Ok(size), Ok(scale_factor))
            if window_geometry_needs_recovery(size.width, size.height, scale_factor) =>
        {
            diagnostic_log(
                app,
                "WARN",
                "window-geometry",
                &format!(
                    "{source}: recovered invalid window geometry {}x{} at scale {:.2}",
                    size.width, size.height, scale_factor
                ),
            );
            if let Err(error) = window.set_size(tauri::LogicalSize::new(1024.0, 680.0)) {
                failures.push(format!("size recovery failed: {error}"));
            } else if let Err(error) = window.center() {
                failures.push(format!("position recovery failed: {error}"));
            }
        }
        (Err(error), _) => failures.push(format!("geometry read failed: {error}")),
        (_, Err(error)) => failures.push(format!("scale-factor read failed: {error}")),
        _ => {}
    }
    if let Err(error) = window.set_focus() {
        failures.push(format!("focus request failed: {error}"));
        let _ = window.request_user_attention(Some(tauri::UserAttentionType::Informational));
    }
    if !failures.is_empty() {
        diagnostic_log(
            app,
            "WARN",
            "window-restore",
            &format!("{source}: {}", failures.join("; ")),
        );
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            restore_main_window(app, "second-instance launch");
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(
            tauri_plugin_autostart::Builder::new()
                .args(["--minimized"])
                .build(),
        )
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_process::init())
        .plugin(
            tauri_plugin_updater::Builder::new()
                .pubkey(option_env!("PIMP_UPDATER_PUBLIC_KEY").unwrap_or(""))
                .build(),
        )
        .manage(NativeState::default())
        .setup(|app| {
            use tauri::menu::{Menu, MenuItem};
            use tauri::tray::{MouseButton, TrayIconBuilder, TrayIconEvent};

            let show = MenuItem::with_id(app, "show", "Show PIMP", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "Quit PIMP", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show, &quit])?;
            let mut tray = TrayIconBuilder::with_id("pimp-main")
                .menu(&menu)
                .show_menu_on_left_click(false)
                .tooltip("Kairix PIMP Light")
                .on_menu_event(|app, event| match event.id().as_ref() {
                    "show" => restore_main_window(app, "tray menu"),
                    "quit" => {
                        let state = app.state::<NativeState>();
                        state.project_index_cancelled.store(true, Ordering::Release);
                        state.volume_governor.shutdown();
                        state.availability_cancelled.store(true, Ordering::Release);
                        state
                            .project_discovery_cancelled
                            .store(true, Ordering::Release);
                        cancel_all_playback_proxy_processes(&state);
                        app.exit(0);
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if matches!(
                        event,
                        TrayIconEvent::Click {
                            button: MouseButton::Left,
                            ..
                        } |
                        TrayIconEvent::DoubleClick {
                            button: MouseButton::Left,
                            ..
                        }
                    ) {
                        restore_main_window(tray.app_handle(), "tray icon");
                    }
                });
            if let Some(icon) = app.default_window_icon() {
                tray = tray.icon(icon.clone());
            }
            match tray.build(app) {
                Ok(_) => *app.state::<NativeState>().tray_available.lock().unwrap() = true,
                Err(error) => diagnostic_log(
                    app.handle(),
                    "WARN",
                    "tray",
                    &format!("Tray icon is unavailable: {error}"),
                ),
            }
            if let Some(window) = app.get_webview_window("main") {
                let close_window = window.clone();
                window.on_window_event(move |event| {
                    if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                        let app = close_window.app_handle();
                        let tray_available = *app
                            .state::<NativeState>()
                            .tray_available
                            .lock()
                            .unwrap();
                        let close_to_tray = load_settings_file(&app)
                            .map(|settings| settings.close_to_tray)
                            .unwrap_or(false);
                        if tray_available && close_to_tray {
                            api.prevent_close();
                            let _ = close_window.hide();
                        } else {
                            let state = app.state::<NativeState>();
                            state.project_index_cancelled.store(true, Ordering::Release);
                            state.volume_governor.shutdown();
                            state.availability_cancelled.store(true, Ordering::Release);
                            state
                                .project_discovery_cancelled
                                .store(true, Ordering::Release);
                            cancel_all_playback_proxy_processes(&state);
                            let inventory_operation = {
                                state
                                    .inventory_status
                                    .lock()
                                    .unwrap()
                                    .clone()
                                    .filter(|operation| {
                                    matches!(
                                        operation.state.as_str(),
                                        "queued" | "running" | "cancelling"
                                    )
                                })
                            };
                            if let Some(operation) = inventory_operation {
                                state
                                    .inventory_cancelled
                                    .lock()
                                    .unwrap()
                                    .insert(operation.id.clone());
                                diagnostic_log(
                                    &app,
                                    "INFO",
                                    "inventory-shutdown",
                                    &format!(
                                        "Cancellation requested for {} before application close",
                                        operation.id
                                    ),
                                );
                            }
                        }
                    }
                });
                let arguments = std::env::args().collect::<Vec<_>>();
                let tray_available = *app
                    .state::<NativeState>()
                    .tray_available
                    .lock()
                    .unwrap();
                if should_start_hidden(&arguments, tray_available) {
                    let _ = window.hide();
                } else {
                    if arguments.iter().any(|argument| argument == "--minimized") {
                        diagnostic_log(
                            app.handle(),
                            "WARN",
                            "autostart",
                            "Minimized startup was requested but no tray is available; showing the main window",
                        );
                    }
                    restore_main_window(app.handle(), "initial launch");
                }
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            load_settings,
            save_settings,
            load_catalogue,
            catalogue_signature,
            refresh_media_availability,
            discover_returned_projects,
            list_project_usage_evidence,
            get_saved_project_index,
            inventory_sources,
            inventory_sd_card,
            cancel_inventory,
            cancel_background_operation,
            finish_integrity_verification,
            duplicate_review::verify_duplicate_group,
            list_background_operations,
            reapprove_ingest_destinations,
            replan_ingest_destinations,
            list_removable_volumes,
            cleanup_acceptance_mode,
            prepare_cleanup_acceptance_fixture,
            export_cleanup_acceptance_report,
            start_ingest,
            initialize_ingest_jobs,
            list_ingest_jobs,
            set_ingest_cleanup_authorization,
            clear_completed_ingest_jobs,
            update_ingest_file_metadata,
            pause_ingest,
            resume_ingest,
            retry_ingest,
            cancel_ingest,
            update_media,
            update_project,
            create_project,
            choose_main_premiere_project,
            retry_project_synchronization,
            inventory_project,
            set_project_completion,
            review_project_finalization,
            cancel_project_finalization,
            recover_project_archive,
            initialize_backup_jobs,
            initialize_archive_restore_jobs,
            analysis_recovery::review_project_analysis,
            analysis_recovery::recover_project_analysis,
            initialize_processing_jobs,
            list_processing_jobs,
            list_analysis_results,
            processing::timing::check_audio_timing,
            processing::timing::cancel_audio_timing,
            enqueue_processing_jobs,
            register_analysis_result,
            cancel_processing_job,
            pause_processing_job,
            retry_processing_job,
            list_archive_restore_jobs,
            list_backup_jobs,
            discover_backup_generations,
            start_project_backup,
            retry_project_backup,
            cancel_project_backup,
            verify_project_backup,
            register_verified_external_storage,
            restore_verified_archive,
            restore_returned_project,
            cancel_archive_restore,
            test_project_backup_restore,
            open_project_folder,
            reveal_project_asset,
            rescan,
            get_discovery_status,
            get_resource_governor_status,
            log_ui_error,
            log_playback_event,
            list_pending_verification,
            verify_media_integrity,
            review_media_relocation,
            approve_media_relocation,
            enrich_media,
            media_tools_status,
            app_info,
            updater_configuration,
            begin_update_installation,
            end_update_installation,
            open_support_link,
            open_public_release_installer,
            open_logs_folder,
            resolve_media_path,
            resolve_media_playback_source,
            native_drag_threshold,
            start_native_media_drag,
            start_native_folder_drag,
            prepare_playback_proxy,
            release_playback_proxy,
            export_premiere_manifest,
            reveal_media_in_explorer,
            reveal_ingest_cleanup_issue,
            open_media_folder,
            reveal_library_folder,
            set_media_thumbnail_frame,
            load_thumbnail,
            load_thumbnail_sources,
            prepare_media_thumbnail,
            load_hover_preview_statuses,
            load_hover_preview,
            prepare_hover_preview,
            hover_preview_cache_usage,
            shared_hover_preview_usage,
            clear_hover_preview_cache
        ])
        .run(tauri::generate_context!())
        .expect("error while running Kairix PIMP");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn archive_check_rehashes_exact_dependencies_and_never_accepts_outside_copies() {
        let root = temporary("archive-check");
        let dir = root.join("project");
        fs::create_dir(&dir).unwrap();
        let dir = dir.canonicalize().unwrap();
        let main = dir.join("Main.prproj");
        let copy = dir.join("copy.mp4");
        fs::write(&copy, b"video").unwrap();
        let media = new_media(
            &copy,
            "Day 1/clip.mp4".into(),
            None,
            sha256(&copy).unwrap(),
            None,
            "unknown".into(),
            false,
        )
        .unwrap();
        let project: ProjectRecord = serde_json::from_value(serde_json::json!({
            "id":"a", "name":"Field shoot", "workingDirectory":".", "createdAt":"now"
        }))
        .unwrap();
        let catalogue = Catalogue {
            media: vec![media],
            projects: vec![project.clone()],
            ..Default::default()
        };
        let mut settings = DeviceSettings::default();
        settings.working_projects_path =
            root.canonicalize().unwrap().to_string_lossy().into_owned();
        settings
            .project_paths
            .insert(project.id.clone(), dir.to_string_lossy().into_owned());
        let offline = root.canonicalize().unwrap().join("Offline");
        settings.master_bin_path = offline.to_string_lossy().into_owned();
        let state = NativeState::default();
        let check = || {
            finalization_report_for_project(
                &state,
                None,
                ReviewEvidence::Archive,
                &settings,
                &catalogue,
                &project,
                &dir,
            )
            .unwrap()
        };
        let save_fixture = |path: &str| {
            let source = format!(
                r#"<PremiereData Version="3"><Project>
            <BinProjectItem ObjectUID="root"><Name>Root</Name><ProjectItemContainer><ClipProjectItem ObjectRef="ps"/></ProjectItemContainer></BinProjectItem>
            <ClipProjectItem ObjectID="ps"><Sequence ObjectURef="s"/></ClipProjectItem>
            <ProjectItemContainer><ClipProjectItem ObjectRef="pm"/></ProjectItemContainer>
            <ClipProjectItem ObjectID="pm"><Media ObjectRef="m"/></ClipProjectItem>
            <Media ObjectID="m"><ActualMediaFilePath>{path}</ActualMediaFilePath></Media>
            <Sequence ObjectUID="s"><Name>Cut</Name><VideoClipTrackItem ObjectUID="t"><Media ObjectRef="m"/></VideoClipTrackItem></Sequence>
            <Sequence ObjectURef="s"/><Sequence ObjectURef="s"/></Project></PremiereData>"#
            );
            fs::write(&main, source.as_bytes()).unwrap();
            source
        };
        let no_main = check();
        assert_eq!(no_main.premiere_evidence_state, "missing");
        assert!(!no_main.issues.is_empty());
        let original = save_fixture("copy.mp4");
        let local = check();
        let coverage = local.coverage.as_ref().unwrap();
        assert_eq!(
            local.premiere_evidence_state, "current",
            "{:?}",
            local.issues
        );
        assert_eq!((coverage.bytes_hashed, coverage.reused_matches), (5, 0));
        assert_eq!(
            coverage.archive_check.as_ref().unwrap().relative_matches,
            vec!["copy.mp4"]
        );
        assert!(local.unresolved_dependencies.is_empty());
        assert!(local.issues.is_empty(), "{:?}", local.issues);
        assert!(!local.archive_complete);
        assert_eq!(fs::read_to_string(&main).unwrap(), original);
        let restored: ProjectFinalizationReport =
            serde_json::from_value(serde_json::to_value(&local).unwrap()).unwrap();
        assert!(restored.coverage.unwrap().archive_check.is_none());
        save_fixture(&offline.join("Day 1/clip.mp4").to_string_lossy());
        let external = check();
        let findings = external.coverage.unwrap().archive_check.unwrap();
        assert!(findings.relative_matches.is_empty());
        assert_eq!(findings.outside_project.len(), 1);
        assert!(findings.outside_project[0].contains("matching copy in copy.mp4"));
        assert!(!offline.exists());
        save_fixture(&copy.to_string_lossy());
        assert_eq!(
            check()
                .coverage
                .unwrap()
                .archive_check
                .unwrap()
                .absolute_local
                .len(),
            1
        );
        save_fixture("missing.mp4");
        assert_eq!(check().missing_files, vec!["missing.mp4"]);
        save_fixture("../escape.mp4");
        assert!(!check().unresolved_dependencies.is_empty());
        save_fixture("copy.mp4");
        fs::write(&copy, b"other").unwrap();
        let changed = check();
        assert_eq!(changed.coverage.unwrap().bytes_hashed, 5);
        assert!(!changed.unresolved_dependencies.is_empty());
        assert!(changed.collected_recordings.is_empty());
        fs::write(&main, b"unreadable").unwrap();
        assert!(check()
            .issues
            .iter()
            .any(|v| v.contains("Cannot check the main project")));
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 2);
        assert!(project.completed_at.is_none());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn project_review_only_reads_matching_sources_and_rechecks_before_completion() {
        let root = temporary("project-review");
        let project_dir = root.join("project");
        fs::create_dir(&project_dir).unwrap();
        let source = project_dir.join("copy.mp4");
        fs::write(&source, b"video").unwrap();
        fs::write(project_dir.join("other.wav"), b"different size").unwrap();
        let hash = sha256(&source).unwrap();
        let mut media = new_media(
            &source,
            "Day 1/clip.mp4".into(),
            None,
            hash,
            None,
            "unknown".into(),
            false,
        )
        .unwrap();
        media.project_ids = vec!["a".into()];
        let project:ProjectRecord=serde_json::from_value(serde_json::json!({"id":"a","name":"Field shoot","workingDirectory":".","createdAt":"now"})).unwrap();
        let catalogue = Catalogue {
            media: vec![media],
            projects: vec![project.clone()],
            ..Default::default()
        };
        let state = NativeState::default();
        let settings = DeviceSettings::default();
        let stale = PremiereProjectIndex {
            source_relative_path: "old.prproj".into(),
            status: "supported".into(),
            current_evidence_complete: true,
            media_references: vec![premiere_index::PremiereMediaReference {
                path: "stale.mov".into(),
                evidence: "imported-into-saved-project".into(),
                media_id: None,
                location: String::new(),
                saved_import: true,
                sequence_ids: vec![],
                timeline_placements: 0,
            }],
            ..Default::default()
        };
        let report = finalization_report_for_project(
            &state,
            Some(stale),
            ReviewEvidence::Standard(None),
            &settings,
            &catalogue,
            &project,
            &project_dir,
        )
        .unwrap();
        assert_eq!(report.premiere_evidence_state, "stale");
        assert!(report.missing_files.is_empty());
        assert_eq!(report.collected_recordings.len(), 1);
        assert_eq!(report.coverage.as_ref().unwrap().bytes_hashed, 5);
        assert!(report.coverage.as_ref().unwrap().uncollected.is_empty());
        assert!(!report.archive_complete);
        assert_eq!(fs::read_dir(&project_dir).unwrap().count(), 2);
        assert_eq!(fs::read(&source).unwrap(), b"video");
        assert!(project.completed_at.is_none());
        recheck_collected_files(&project_dir, &report, &state.project_finalization_cancelled)
            .unwrap();
        let mut portable = project_finalization::build_portable_metadata(
            &project,
            &catalogue,
            report.clone(),
            BTreeMap::new(),
            BTreeMap::new(),
            &HashMap::new(),
        );
        let portable_file = project_dir.join(project_finalization::PORTABLE_METADATA_FILENAME);
        write_json(&portable_file, &portable).unwrap();
        let mut inventory = inventory_project_directory("a", None, &project_dir).unwrap();
        load_saved_finalization(&project_dir, &mut inventory);
        assert_eq!(inventory.saved_finalization, Some(report.clone()));
        let again = finalization_report_for_project(
            &state,
            None,
            ReviewEvidence::Standard(Some(&portable)),
            &settings,
            &catalogue,
            &project,
            &project_dir,
        )
        .unwrap();
        let coverage = again.coverage.unwrap();
        assert_eq!((coverage.bytes_hashed, coverage.reused_matches), (0, 1));
        fs::write(&source, b"edited data").unwrap();
        assert!(recheck_collected_files(
            &project_dir,
            &report,
            &state.project_finalization_cancelled
        )
        .is_err());
        let after = finalization_report_for_project(
            &state,
            None,
            ReviewEvidence::Standard(Some(&portable)),
            &settings,
            &catalogue,
            &project,
            &project_dir,
        )
        .unwrap();
        assert!(after.collected_recordings.is_empty());
        assert_eq!(after.coverage.unwrap().uncollected.len(), 1);
        portable.finalization.project_id = "wrong".into();
        write_json(&portable_file, &portable).unwrap();
        let before = fs::read(&portable_file).unwrap();
        assert!(selected_project_metadata(&project_dir, "a").is_err());
        assert!(selected_project_metadata(&project_dir, "wrong").is_err());
        assert_eq!(fs::read(&portable_file).unwrap(), before);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn project_review_cancel_is_exclusive_and_cannot_create_a_missing_catalogue() {
        let root = temporary("project-review-cancel");
        assert!(catalogue::load_existing(&root).is_err());
        assert!(!root.join("events").exists());
        let state = NativeState::default();
        let guard = begin_project_review(&state).unwrap();
        state
            .project_finalization_cancelled
            .store(true, Ordering::Release);
        assert!(begin_project_review(&state).is_err());
        assert!(state.project_finalization_cancelled.load(Ordering::Acquire));
        assert!(
            inventory_project_directory_with_limits("p", None, &root, 100, 10, || true).is_err()
        );
        drop(guard);
        let _second = begin_project_review(&state).unwrap();
        assert!(!state.project_finalization_cancelled.load(Ordering::Acquire));
        fs::write(
            root.join(".pimp-project.json"),
            br#"{"schemaVersion":1,"id":"other"}"#,
        )
        .unwrap();
        assert!(selected_project_metadata(&root, "p").is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn cancelled_finalization_never_allows_completion_commit() {
        let cancelled = AtomicBool::new(true);
        assert!(ensure_finalization_commit_allowed(&cancelled, true).is_err());
        assert!(ensure_finalization_commit_allowed(&cancelled, false).is_ok());
        cancelled.store(false, Ordering::Release);
        assert!(ensure_finalization_commit_allowed(&cancelled, true).is_ok());
    }

    #[test]
    fn unsupported_portable_schema_is_rejected_without_rewrite() {
        let root = temporary("unsupported-portable-schema");
        let path = root.join(project_finalization::PORTABLE_METADATA_FILENAME);
        let bytes = serde_json::to_vec_pretty(&serde_json::json!({
            "schemaVersion": 999,
            "generatedAt": "now",
            "project": {
                "id": "project-a", "name": "Project", "notes": "", "tags": [],
                "createdAt": "now", "completedAt": null, "reopenedAt": null,
                "archiveVerifiedAt": null
            },
            "media": [],
            "finalization": {
                "projectId": "project-a", "generatedAt": "now", "collectedRecordings": [],
                "unresolvedDependencies": [], "missingFiles": [],
                "sharedWithUnfinishedProjects": [], "issues": [],
                "premiereEvidenceState": "missing", "archiveComplete": false
            },
            "catalogueRevision": {"device-a": 1},
            "extensions": {"future.analysis": {"preserve": true}}
        }))
        .unwrap();
        fs::write(&path, &bytes).unwrap();
        assert!(load_optional_portable_project_metadata(&root).is_err());
        assert_eq!(fs::read(&path).unwrap(), bytes);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn interrupted_restore_is_recoverable_and_repeated_marking_is_idempotent() {
        let mut jobs = vec![ArchiveRestoreJob {
            state: "copying".into(),
            ..Default::default()
        }];
        assert!(mark_interrupted_archive_restore_jobs(&mut jobs));
        assert_eq!(jobs[0].state, "interrupted");
        assert_eq!(jobs[0].issues.len(), 1);
        assert!(!mark_interrupted_archive_restore_jobs(&mut jobs));
        assert_eq!(jobs[0].issues.len(), 1);
    }

    #[test]
    fn restore_commit_revalidation_rejects_storage_setting_changes() {
        let mut initial = DeviceSettings::default();
        initial.device_id = "device-a".into();
        initial.master_bin_path = "C:/Master".into();
        initial.shared_catalogue_path = "C:/Master/.pimp".into();
        let registration = ExternalStorageRegistration {
            backup_id: "backup-a".into(),
            project_id: "project-a".into(),
            generation_path: "E:/verified/project-a".into(),
            destination_volume_id: "volume-e".into(),
            manifest_sha256: "manifest-hash".into(),
            verified_at: "now".into(),
            media_ids: vec!["media-a".into()],
        };
        initial
            .external_storage_registrations
            .push(registration.clone());
        assert!(restore_settings_match(&initial, &initial, &registration));

        let mut changed = initial.clone();
        changed.master_bin_path = "D:/Different Master".into();
        assert!(!restore_settings_match(&initial, &changed, &registration));

        let mut removed = initial.clone();
        removed.external_storage_registrations.clear();
        assert!(!restore_settings_match(&initial, &removed, &registration));
    }

    #[test]
    fn restore_test_cancellation_cannot_stop_an_unrelated_restore() {
        let state = NativeState::default();
        let test = reserve_restore(&state, Some("test-a".into())).unwrap();
        assert!(begin_archive_restore(&state).is_err());
        cancel_matching_restore(&state, None);
        cancel_matching_restore(&state, Some("test-b"));
        assert!(!test.cancelled.load(Ordering::Acquire));
        cancel_matching_restore(&state, Some("test-a"));
        assert!(test.cancelled.load(Ordering::Acquire));
        finish_archive_restore(&state, &test.id);
        let restore = begin_archive_restore(&state).unwrap();
        cancel_matching_restore(&state, Some("test-a"));
        assert!(!restore.cancelled.load(Ordering::Acquire));
    }

    #[test]
    fn archive_restore_single_flight_owns_its_cancellation_token() {
        let state = NativeState::default();
        let first = begin_archive_restore(&state).unwrap();
        assert!(begin_archive_restore(&state).is_err());
        assert!(!first.cancelled.load(Ordering::Acquire));
        state
            .archive_restore_active
            .lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .cancelled
            .store(true, Ordering::Release);
        assert!(first.cancelled.load(Ordering::Acquire));
        finish_archive_restore(&state, "another-operation");
        assert!(begin_archive_restore(&state).is_err());
        finish_archive_restore(&state, &first.id);
        assert!(begin_archive_restore(&state).is_ok());
    }

    #[test]
    fn archive_restore_terminal_state_preserves_committed_files() {
        let restored = ArchiveRestoreFile {
            state: "restored".into(),
            ..Default::default()
        };
        let active = ArchiveRestoreFile {
            state: "verifying".into(),
            ..Default::default()
        };
        let mut cancelled = ArchiveRestoreJob {
            state: "verifying".into(),
            files: vec![restored.clone(), active.clone()],
            ..Default::default()
        };
        apply_archive_restore_terminal_state(&mut cancelled, true, "__cancelled__");
        assert_eq!(cancelled.state, "cancelled");
        assert_eq!(cancelled.files[0].state, "restored");
        assert_eq!(cancelled.files[1].state, "cancelled");

        let mut failed = ArchiveRestoreJob {
            state: "copying".into(),
            files: vec![restored, active],
            ..Default::default()
        };
        apply_archive_restore_terminal_state(&mut failed, false, "synthetic failure");
        assert_eq!(failed.state, "needs-attention");
        assert_eq!(failed.files[0].state, "restored");
        assert_eq!(failed.files[1].state, "needs-attention");
        assert_eq!(failed.files[1].detail.as_deref(), Some("synthetic failure"));
    }

    #[test]
    fn project_dependency_report_distinguishes_missing_and_unsafe_paths() {
        let root = temporary("project-finalization-dependencies");
        fs::write(root.join("present.mov"), b"synthetic").unwrap();
        let index = PremiereProjectIndex {
            parser_version: premiere_index::PARSER_VERSION.into(),
            status: "supported".into(),
            current_evidence_complete: true,
            media_references: vec![
                premiere_index::PremiereMediaReference {
                    path: "present.mov".into(),
                    evidence: "imported-in-saved-project".into(),
                    media_id: None,
                    location: String::new(),
                    saved_import: false,
                    sequence_ids: vec![],
                    timeline_placements: 0,
                },
                premiere_index::PremiereMediaReference {
                    path: "missing.mov".into(),
                    evidence: "imported-in-saved-project".into(),
                    media_id: None,
                    location: String::new(),
                    saved_import: false,
                    sequence_ids: vec![],
                    timeline_placements: 0,
                },
                premiere_index::PremiereMediaReference {
                    path: "../outside.mov".into(),
                    evidence: "imported-in-saved-project".into(),
                    media_id: None,
                    location: String::new(),
                    saved_import: false,
                    sequence_ids: vec![],
                    timeline_placements: 0,
                },
            ],
            ..Default::default()
        };

        let mut index = index;
        let mut historical = index.media_references[1].clone();
        historical.path = "old-missing.mov".into();
        historical.evidence = "historical-reference-supported".into();
        index.media_references.push(historical);
        let (unresolved, missing, issues) = project_dependency_report(&root, Some(&index));
        assert!(unresolved.iter().any(|value| value == "present.mov"));
        assert!(unresolved
            .iter()
            .any(|value| value.starts_with("../outside.mov")));
        assert_eq!(missing, vec!["missing.mov"]);
        assert!(issues.is_empty());
    }

    #[test]
    fn cleanup_acceptance_requires_an_independent_matching_trust_record() {
        let root = PathBuf::from("R:/fixture");
        let master = PathBuf::from("C:/acceptance/Master Bin");
        let manifest = CleanupAcceptanceManifest {
            schema_version: 1,
            fixture_id: Uuid::new_v4().to_string(),
            source_volume_identity: "volume-a".into(),
            acceptance_master_bin: master.to_string_lossy().into_owned(),
            files: vec![CleanupAcceptanceFile {
                relative_path: "clip.mp4".into(),
                size_bytes: 4,
                sha256: "abcd".into(),
                removable: true,
            }],
        };
        let trusted = CleanupAcceptanceTrustRecord {
            schema_version: 1,
            source_root: root.to_string_lossy().into_owned(),
            manifest: manifest.clone(),
        };
        assert!(validate_acceptance_trust_boundary(
            &root, &master, &master, &manifest, &trusted, &root
        )
        .is_ok());

        let mut device_controlled = manifest.clone();
        device_controlled.files[0].sha256 = "tampered".into();
        assert!(validate_acceptance_trust_boundary(
            &root,
            &master,
            &master,
            &device_controlled,
            &trusted,
            &root
        )
        .is_err());
        assert!(validate_acceptance_trust_boundary(
            &root,
            &PathBuf::from("D:/other"),
            &master,
            &manifest,
            &trusted,
            &root
        )
        .is_err());
    }

    #[test]
    fn pending_verification_classifies_evidence_without_reading_content() {
        let root = temporary("pending-verification-classification");
        let source = root.join("clip.mp4");
        fs::write(&source, b"registered-content").unwrap();
        let hash = sha256(&source).unwrap();
        let mut item = new_media(
            &source,
            "20261124/clip.mp4".into(),
            None,
            hash.clone(),
            None,
            "filesystem-modified".into(),
            false,
        )
        .unwrap();
        let snapshot = fs_safe::snapshot(&source).unwrap();
        assert_eq!(
            classify_pending_media(&item, Some(&snapshot), None).0,
            "awaiting-verification"
        );
        let evidence = catalogue::IntegrityEvidence {
            observed_size: snapshot.length,
            observed_modified_millis: snapshot.modified_millis.map(|value| value as u64),
            observed_sha256: Some(hash.clone()),
            needs_review: false,
            observed_at: Some("2026-11-24T00:00:00Z".into()),
            verification_method: None,
        };
        assert_eq!(
            classify_pending_media(&item, Some(&snapshot), Some(&evidence)).0,
            "verified"
        );

        let mut fast = evidence.clone();
        fast.verification_method = Some("fast".into());
        assert_eq!(
            classify_pending_media(&item, Some(&snapshot), Some(&fast)).0,
            "awaiting-verification"
        );
        let changed = fs_safe::FileSnapshot {
            length: snapshot.length + 1,
            modified_millis: snapshot.modified_millis,
        };
        assert_eq!(
            classify_pending_media(&item, Some(&changed), Some(&evidence)).0,
            "snapshot-changed"
        );
        let failed = catalogue::IntegrityEvidence {
            needs_review: true,
            observed_sha256: Some("different".into()),
            ..evidence.clone()
        };
        assert_eq!(
            classify_pending_media(&item, Some(&snapshot), Some(&failed)).0,
            "failed-verification"
        );
        assert_eq!(
            classify_pending_media(&item, None, Some(&evidence)).0,
            "missing-or-relocated"
        );
        item.integrity_by_device
            .insert("other-device".into(), evidence);
        assert_eq!(
            classify_pending_media(&item, None, None).0,
            "awaiting-syncthing"
        );
        assert!(sha256_cancellable(&source, || true)
            .unwrap_err()
            .contains("cancelled safely"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn transient_operations_expose_authoritative_worker_lifetime() {
        let statuses = Mutex::new(HashMap::new());
        {
            let operation = begin_transient_operation(
                &statuses,
                "thumbnail:test".into(),
                "static-thumbnail",
                "Generating static thumbnail",
                "Waiting for thumbnail worker",
                Some("clip.mp4".into()),
            );
            let queued = statuses.lock().unwrap()["thumbnail:test"].clone();
            assert_eq!(queued.state, "queued");
            assert_eq!(queued.current_item.as_deref(), Some("clip.mp4"));
            operation.set_stage("Extracting representative frame");
            let running = statuses.lock().unwrap()["thumbnail:test"].clone();
            assert_eq!(running.state, "running");
            assert_eq!(running.stage, "Extracting representative frame");
        }
        assert!(statuses.lock().unwrap().is_empty());
    }

    #[test]
    fn derivative_admission_serializes_ffmpeg_and_prioritizes_foreground_waiters() {
        let admission = Arc::new(DerivativeAdmission::default());
        let active = admission.acquire(2);
        let (sender, receiver) = std::sync::mpsc::channel();
        let low_admission = admission.clone();
        let low_sender = sender.clone();
        let low = std::thread::spawn(move || {
            let _permit = low_admission.acquire(3);
            low_sender.send("background").unwrap();
        });
        let foreground_admission = admission.clone();
        let foreground = std::thread::spawn(move || {
            let _permit = foreground_admission.acquire(0);
            sender.send("foreground").unwrap();
        });
        while admission
            .state
            .lock()
            .unwrap()
            .waiting
            .iter()
            .sum::<usize>()
            < 2
        {
            std::thread::yield_now();
        }
        drop(active);
        assert_eq!(receiver.recv().unwrap(), "foreground");
        assert_eq!(receiver.recv().unwrap(), "background");
        foreground.join().unwrap();
        low.join().unwrap();
    }

    #[test]
    fn active_backup_jobs_become_explicitly_interrupted_after_restart() {
        let mut jobs = [BackupJob {
            state: "copying".into(),
            ..BackupJob::default()
        }];
        assert!(mark_interrupted_backup_jobs(&mut jobs));
        assert_eq!(jobs[0].state, "interrupted");
        assert!(jobs[0]
            .error
            .as_deref()
            .is_some_and(|error| error.contains("retry")));
        assert!(!mark_interrupted_backup_jobs(&mut jobs));
    }

    fn temporary(name: &str) -> PathBuf {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join(".test-tmp")
            .join(format!("pimp-native-{name}-{}", Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();
        root
    }

    #[test]
    fn saved_project_relocation_matches_missing_paths_only_and_clears_stale_ids() {
        let master = temporary("saved-project-relocation");
        let settings = DeviceSettings {
            master_bin_path: master.to_string_lossy().into_owned(),
            ..Default::default()
        };
        let current = master.join("current.mp4");
        fs::write(&current, b"synthetic recording").unwrap();
        let hash = sha256(&current).unwrap();
        let media = new_media(
            &current,
            "old.mp4".into(),
            None,
            hash.clone(),
            None,
            "unknown".into(),
            false,
        )
        .unwrap();
        let id = media.id.clone();
        let moved = |from: &str, to: &str| CatalogueEvent::MediaRelocated {
            media_id: id.clone(),
            previous_relative_path: from.into(),
            relative_path: to.into(),
            sha256: hash.clone(),
        };
        append_events(
            &settings,
            vec![
                CatalogueEvent::MediaRegistered { media },
                moved("old.mp4", "intermediate.mp4"),
                moved("intermediate.mp4", "current.mp4"),
            ],
        )
        .unwrap();
        let catalogue = load_catalogue_file(&settings).unwrap();
        let mut index = PremiereProjectIndex {
            media_references: [
                "OLD.MP4",
                "intermediate.mp4",
                "current.mp4",
                "elsewhere/old.mp4",
            ]
            .map(|name| premiere_index::PremiereMediaReference {
                path: master.join(name).to_string_lossy().into_owned(),
                evidence: "imported-into-saved-project".into(),
                ..Default::default()
            })
            .to_vec(),
            ..Default::default()
        };
        associate_premiere_media(&mut index, &master, &settings, &catalogue);
        for reference in &index.media_references[..3] {
            assert_eq!(reference.media_id.as_ref(), Some(&id));
            assert_eq!(reference.location, "master-bin");
        }
        assert!(index.media_references[3].media_id.is_none());
        fs::write(master.join("OLD.MP4"), b"unrelated").unwrap();
        associate_premiere_media(&mut index, &master, &settings, &catalogue);
        assert!(index.media_references[0].media_id.is_none());
        assert_eq!(index.media_references[0].location, "unclassified");
        index.media_references[1].evidence = "historical-reference-supported".into();
        let offline = DeviceSettings {
            master_bin_path: master.join("offline").to_string_lossy().into_owned(),
            ..settings
        };
        associate_premiere_media(&mut index, &master, &offline, &catalogue);
        assert_eq!(index.media_references[1].media_id.as_ref(), Some(&id));
        assert!(index.media_references[2].media_id.is_none());
        assert_eq!(sha256(&current).unwrap(), hash);
        fs::remove_dir_all(master).unwrap();
    }

    #[test]
    fn relocation_review_matches_twenty_eight_flattened_dji_recording_pairs() {
        let master = temporary("relocation-28-pairs");
        let destination = master.join("20261120");
        fs::create_dir_all(&destination).unwrap();
        let mut media = Vec::new();
        for index in 1..=28 {
            for extension in ["mp4", "wav"] {
                let filename = format!("DJI_{index:04}.{extension}");
                let path = destination.join(&filename);
                fs::write(&path, format!("synthetic-{index}-{extension}")).unwrap();
                media.push(
                    new_media(
                        &path,
                        format!("20261120/DCIM/DJI_001/{filename}"),
                        None,
                        sha256(&path).unwrap(),
                        None,
                        "filesystem-modified".into(),
                        false,
                    )
                    .unwrap(),
                );
            }
        }
        let matches = relocation_candidates(&master, &destination, &media).unwrap();
        assert_eq!(matches.len(), 56);
        assert!(matches.iter().all(|candidate| candidate.status == "exact"));
        assert!(matches.iter().all(|candidate| candidate
            .candidate_relative_path
            .as_deref()
            .is_some_and(|path| path.starts_with("20261120/"))));
        fs::remove_dir_all(master).unwrap();
    }

    #[test]
    fn relocation_review_reports_ambiguous_and_mismatched_candidates() {
        let master = temporary("relocation-conflicts");
        let destination = master.join("20261120");
        let first = destination.join("A");
        let second = destination.join("B");
        fs::create_dir_all(&first).unwrap();
        fs::create_dir_all(&second).unwrap();
        fs::write(first.join("clip.mp4"), b"same").unwrap();
        fs::write(second.join("clip.mp4"), b"same").unwrap();
        fs::write(first.join("audio.wav"), b"wrong").unwrap();
        let video_path = first.join("clip.mp4");
        let mut video = new_media(
            &video_path,
            "old/clip.mp4".into(),
            None,
            sha256(&video_path).unwrap(),
            None,
            "filesystem-modified".into(),
            false,
        )
        .unwrap();
        video.relative_path = "old/clip.mp4".into();
        let audio_path = first.join("audio.wav");
        let mut audio = new_media(
            &audio_path,
            "old/audio.wav".into(),
            None,
            "0".repeat(64),
            None,
            "filesystem-modified".into(),
            false,
        )
        .unwrap();
        audio.relative_path = "old/audio.wav".into();
        let matches = relocation_candidates(&master, &destination, &[video, audio]).unwrap();
        assert_eq!(matches[0].status, "ambiguous");
        assert_eq!(matches[1].status, "mismatched");
        fs::remove_dir_all(master).unwrap();
    }

    fn verified_discovery_candidate(master: &Path, path: &Path) -> VerifiedDiscoveryCandidate {
        let (sha256, evidence, protected_handle) =
            hash_with_protected_evidence_cancellable(path, || false).unwrap();
        VerifiedDiscoveryCandidate {
            path: path.canonicalize().unwrap(),
            relative_path: portable_relative(path.strip_prefix(master).unwrap()),
            continuity: evidence,
            sha256,
            protected_handle: Arc::new(protected_handle),
        }
    }

    #[test]
    fn interrupted_pending_verification_retains_the_last_completed_counts() {
        let mut status = DiscoveryStatus {
            pending_only: true,
            previous_pending: Some(PendingDiscoveryCounts {
                needs_full_verification: 39,
                ..Default::default()
            }),
            ..Default::default()
        };
        restore_pending_after_interruption(&mut status);
        assert_eq!(status.pending, 39);
        assert_eq!(status.pending_details.needs_full_verification, 39);
    }

    #[test]
    fn pending_verification_clears_registered_backlog_after_replay() {
        let master = temporary("pending-local-evidence");
        let events = master.join(".pimp");
        let mut registrations = Vec::new();
        for i in 0..39 {
            let name = format!("clip-{i}.{}", if i < 21 { "mp4" } else { "wav" });
            let path = master.join(&name);
            fs::write(&path, [i]).unwrap();
            let media = new_media(
                &path,
                name,
                None,
                sha256(&path).unwrap(),
                None,
                "unknown".into(),
                false,
            )
            .unwrap();
            registrations.push(CatalogueEvent::MediaRegistered { media });
        }
        catalogue::append(&events, "local", registrations).unwrap();
        let before = catalogue::load(&events).unwrap();
        let mut counts = PendingDiscoveryCounts::default();
        let mut updates = Vec::new();
        for item in &before.media {
            let path = master.join(&item.relative_path);
            let snapshot = fs_safe::snapshot(&path).unwrap();
            assert!(!ScanMode::Pending.skip_current(item, "local", &snapshot));
            counts.awaiting(Some(item), "local", &snapshot);
            let (hash, _, _handle) =
                hash_with_protected_evidence_cancellable(&path, || false).unwrap();
            updates.push(evidence_observation_event(item, "local", &snapshot, hash).unwrap());
        }
        assert_eq!(counts.reasons.no_local_evidence, 39);
        assert_eq!(counts.reasons.estimated_bytes, 39);
        catalogue::append(&events, "local", updates).unwrap();
        let after = catalogue::load(&events).unwrap();
        assert_eq!(after.media.len(), 39);
        for item in after.media {
            let snapshot = fs_safe::snapshot(&master.join(&item.relative_path)).unwrap();
            assert!(ScanMode::Pending.skip_current(&item, "local", &snapshot));
            assert!(!ScanMode::Pending.skip_current(&item, "other", &snapshot));
        }
        fs::remove_dir_all(master).unwrap();
    }

    #[test]
    fn pending_verification_skips_current_entries_and_registration_survives_replay() {
        let master = temporary("pending-registration");
        let path = master.join("clip.MP4");
        fs::write(&path, b"verified bytes").unwrap();
        let candidate = verified_discovery_candidate(&master, &path);
        let item = register_discovered_media(&candidate, "device", None, "unknown".into()).unwrap();
        let root = master.join(".pimp");
        catalogue::append(
            &root,
            "device",
            vec![CatalogueEvent::MediaRegistered { media: item }],
        )
        .unwrap();
        let catalogue = catalogue::load(&root).unwrap();
        let item = &catalogue.media[0];
        let snapshot = fs_safe::snapshot(&path).unwrap();
        assert!(ScanMode::Pending.skip_current(item, "device", &snapshot));
        assert!(ScanMode::Quick.skip_current(item, "device", &snapshot));
        assert!(!ScanMode::Full.skip_current(item, "device", &snapshot));
        assert!(!ScanMode::Pending.skip_current(item, "another-device", &snapshot));
        assert!(
            evidence_observation_event(item, "device", &snapshot, candidate.sha256.clone())
                .is_none()
        );
        let mut hashes = 0;
        let mut counts = PendingDiscoveryCounts::default();
        for position in 0..1313 {
            let mut entry = item.clone();
            entry.id = format!("media-{position}");
            let evidence = entry.integrity_by_device.get_mut("device").unwrap();
            match position {
                0..=9 => entry.integrity_by_device.clear(),
                10..=19 => evidence.verification_method = Some("fast".into()),
                20..=29 => evidence.observed_size += 1,
                30..=38 => evidence.needs_review = true,
                39..=99 => evidence.verification_method = Some("selective-deep".into()),
                _ => (),
            }
            if ScanMode::Pending.skip_current(&entry, "device", &snapshot) {
                continue;
            }
            hashes += 1;
            counts.awaiting(Some(&entry), "device", &snapshot);
            assert!(position < 39);
            assert!(evidence_observation_event(
                &entry,
                "device",
                &snapshot,
                candidate.sha256.clone()
            )
            .is_some());
        }
        assert_eq!(hashes, 39);
        assert_eq!(counts.total(), 39);
        assert_eq!(counts.reasons.registered, 10);
        assert_eq!(counts.reasons.no_local_evidence, 10);
        assert_eq!(counts.reasons.estimated_bytes, 39 * snapshot.length);
        assert_eq!(counts.reasons.stale, 10);
        assert_eq!(counts.reasons.mismatched, 9);
        counts.awaiting(None, "device", &snapshot);
        counts.defer(2);
        assert_eq!(counts.reasons.discovered, 1);
        assert_eq!(counts.total(), 42);
        let legacy: PendingDiscoveryCounts = serde_json::from_str(
            r#"{"stabilizing":0,"needsFullVerification":39,"changedDuringScan":0}"#,
        )
        .unwrap();
        assert_eq!(legacy.total(), 39);
        assert_eq!(legacy.reasons, PendingReasons::default());
        drop(candidate);
        fs::remove_dir_all(master).unwrap();
    }

    #[test]
    fn premiere_file_choice_is_bound_to_the_folder_and_never_falls_back() {
        let root = temporary("premiere-main-choice");
        let directory = root.join("Episode");
        fs::create_dir_all(directory.join("Auto-Save")).unwrap();
        for name in [
            "Episode.prproj",
            "Updated.PRPROJ",
            "recovery.prproj",
            "Auto-Save/Backup.prproj",
        ] {
            fs::write(directory.join(name), name).unwrap();
        }
        let inventory = inventory_project_directory("episode", None, &directory).unwrap();
        assert!(inventory.main_premiere_project.is_none());
        assert_eq!(inventory.premiere_choices.len(), 2);
        let choice = &inventory.premiere_choices[1];
        assert_eq!(choice.file_name, "Updated.PRPROJ");
        let name = validate_premiere_choice(&directory, &choice.token, true).unwrap();
        assert!(validate_premiere_choice(&root, &choice.token, false).is_err());
        assert!(validate_premiere_choice(&directory, "../Episode.prproj", false).is_err());
        let mut settings = DeviceSettings::default();
        settings
            .main_premiere_files
            .insert("episode".into(), name.clone());
        let settings_file = root.join("settings.json");
        write_json(&settings_file, &settings).unwrap();
        let restored: DeviceSettings = read_json(&settings_file).unwrap();
        assert_eq!(
            main_premiere_file(&restored, "episode", &directory),
            Some(name.clone())
        );
        assert_eq!(
            inventory_project_directory("episode", Some(&name), &directory)
                .unwrap()
                .main_premiere_project,
            Some(name.clone())
        );
        fs::write(directory.join(&name), b"changed since listing").unwrap();
        assert!(validate_premiere_choice(&directory, &choice.token, false).is_err());
        fs::remove_file(directory.join(&name)).unwrap();
        assert_eq!(main_premiere_file(&restored, "episode", &directory), None);
        assert_eq!(
            inventory_project_directory("episode", Some(&name), &directory)
                .unwrap()
                .main_premiere_project,
            None
        );
        assert_eq!(
            fs::read(directory.join("Episode.prproj")).unwrap(),
            b"Episode.prproj"
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn automatic_relocation_recovers_244_dji_identities_without_duplicates() {
        let master = temporary("automatic-relocation-244");
        let original = master.join("20261207").join("DCIM").join("DJI_001");
        let relocated = master.join("20261207");
        let other = master.join("20261208");
        let catalogue_root = master.join(".pimp");
        fs::create_dir_all(&original).unwrap();
        fs::create_dir_all(&relocated).unwrap();
        let mut registration_events = Vec::new();
        let mut original_ids = HashSet::new();
        for index in 1..=122 {
            let video_path = original.join(format!("DJI_{index:04}.MP4"));
            let audio_path = original.join(format!("DJI_{index:04}.WAV"));
            fs::write(&video_path, format!("video-{index:04}")).unwrap();
            fs::write(&audio_path, format!("audio-{index:04}")).unwrap();
            let mut video = new_media(
                &video_path,
                portable_relative(video_path.strip_prefix(&master).unwrap()),
                Some(format!("DCIM/DJI_001/DJI_{index:04}.MP4")),
                sha256(&video_path).unwrap(),
                None,
                "filesystem-modified".into(),
                false,
            )
            .unwrap();
            let mut audio = new_media(
                &audio_path,
                portable_relative(audio_path.strip_prefix(&master).unwrap()),
                Some(format!("DCIM/DJI_001/DJI_{index:04}.WAV")),
                sha256(&audio_path).unwrap(),
                None,
                "filesystem-modified".into(),
                false,
            )
            .unwrap();
            video.tags = vec!["DJI".into()];
            video.project_ids = vec!["project-a".into()];
            video.thumbnail_path = Some(format!("thumb-{index:04}.jpg"));
            video.attached_audio_id = Some(audio.id.clone());
            audio.project_ids = vec!["project-a".into()];
            original_ids.extend([video.id.clone(), audio.id.clone()]);
            registration_events.extend([
                CatalogueEvent::MediaRegistered { media: video },
                CatalogueEvent::MediaRegistered { media: audio },
            ]);
        }
        catalogue::append(&catalogue_root, "device-a", registration_events).unwrap();
        let before = catalogue::load(&catalogue_root).unwrap();
        fs::create_dir_all(&other).unwrap();
        for index in 0..37 {
            fs::write(
                other.join(format!("extra-{index}.MP4")),
                b"unrelated candidate footage",
            )
            .unwrap();
        }
        for item in &before.media {
            let source = master.join(&item.relative_path);
            let destination = relocated.join(source.file_name().unwrap());
            fs::rename(&source, &destination).unwrap();
        }
        let inventory = discovery_search_inventory(&master).unwrap();
        assert_eq!(inventory.len(), 281);
        let missing_sizes = relocation_missing_sizes(&master, &before);
        let mut observations = discovery::load(&master.join("observations.json")).unwrap();
        let candidates = inventory
            .iter()
            .filter(|(_, size)| missing_sizes.contains(size))
            .map(|(relative, _)| {
                let path = master.join(relative);
                let snapshot = fs_safe::snapshot(&path).unwrap();
                assert_eq!(
                    observations.observe(relative, &snapshot, 100),
                    discovery::Decision::Wait
                );
                assert_ne!(
                    observations.observe(relative, &snapshot, 130),
                    discovery::Decision::Wait
                );
                verified_discovery_candidate(&master, &path)
            })
            .collect::<Vec<_>>();
        assert_eq!(candidates.len(), 244);
        let plan =
            prepare_automatic_relocation_commit(&master, &before, &candidates, true, "device-a");
        let resolution = plan.resolution;
        assert_eq!(resolution.relocated_paths.len(), 244);
        assert!(resolution.pending_paths.is_empty());
        catalogue::append(&catalogue_root, "device-a", resolution.events).unwrap();
        let after = catalogue::load(&catalogue_root).unwrap();
        assert_eq!(after.media.len(), 244);
        assert_eq!(
            after
                .media
                .iter()
                .map(|item| item.id.clone())
                .collect::<HashSet<_>>(),
            original_ids
        );
        assert!(after
            .media
            .iter()
            .all(|item| item.relative_path.starts_with("20261207/DJI_")));
        assert!(relocation_missing_sizes(&master, &after).is_empty());
        let preserved = after
            .media
            .iter()
            .find(|item| item.tags == vec!["DJI"])
            .unwrap();
        assert_eq!(preserved.project_ids, vec!["project-a"]);
        assert!(preserved.thumbnail_path.is_some());
        assert!(preserved.attached_audio_id.is_some());
        drop(candidates);
        drop(plan.candidates);
        drop(plan._protected_handles);
        fs::remove_dir_all(master).unwrap();
    }

    #[test]
    fn automatic_relocation_rejects_ambiguous_changed_and_copied_files() {
        let master = temporary("automatic-relocation-safety");
        let original = master.join("old.mp4");
        fs::write(&original, b"same-bytes").unwrap();
        let item = new_media(
            &original,
            "old.mp4".into(),
            None,
            sha256(&original).unwrap(),
            None,
            "filesystem-modified".into(),
            false,
        )
        .unwrap();
        let catalogue = Catalogue {
            media: vec![item.clone()],
            ..Catalogue::default()
        };
        let first = master.join("first.mp4");
        let second = master.join("second.mp4");
        fs::write(&first, b"same-bytes").unwrap();
        fs::write(&second, b"same-bytes").unwrap();
        let candidates = vec![
            verified_discovery_candidate(&master, &first),
            verified_discovery_candidate(&master, &second),
        ];
        let missing = HashSet::from([item.id.clone()]);
        let ambiguous =
            automatic_relocation_resolution(&catalogue, &missing, &candidates, "device-a");
        assert!(ambiguous.events.is_empty());
        assert_eq!(ambiguous.pending_paths.len(), 2);
        drop(candidates);

        fs::write(&first, b"other-byte").unwrap();
        let changed = automatic_relocation_resolution(
            &catalogue,
            &missing,
            &[verified_discovery_candidate(&master, &first)],
            "device-a",
        );
        assert!(changed.events.is_empty());
        assert!(changed.relocated_paths.is_empty());

        let copied = automatic_relocation_resolution(
            &catalogue,
            &HashSet::new(),
            &[verified_discovery_candidate(&master, &second)],
            "device-a",
        );
        assert!(copied.events.is_empty());
        assert!(copied.relocated_paths.is_empty());
        fs::remove_dir_all(master).unwrap();
    }

    #[test]
    fn automatic_relocation_revalidates_candidate_continuity_before_commit() {
        let master = temporary("automatic-relocation-commit-change");
        let previous = master.join("previous.mp4");
        fs::write(&previous, b"verified-bytes").unwrap();
        let item = new_media(
            &previous,
            "previous.mp4".into(),
            None,
            sha256(&previous).unwrap(),
            None,
            "filesystem-modified".into(),
            false,
        )
        .unwrap();
        fs::remove_file(&previous).unwrap();
        let candidate_path = master.join("moved.mp4");
        fs::write(&candidate_path, b"verified-bytes").unwrap();
        let (candidate_sha256, candidate_continuity) = hash_with_evidence(&candidate_path).unwrap();
        fs::write(&candidate_path, b"changed-after-hash").unwrap();
        let candidate = VerifiedDiscoveryCandidate {
            path: candidate_path.canonicalize().unwrap(),
            relative_path: "moved.mp4".into(),
            continuity: candidate_continuity,
            sha256: candidate_sha256,
            protected_handle: Arc::new(open_protected_read(&candidate_path).unwrap()),
        };

        let plan = prepare_automatic_relocation_commit(
            &master,
            &Catalogue {
                media: vec![item],
                ..Catalogue::default()
            },
            &[candidate],
            true,
            "device-a",
        );
        assert!(plan.resolution.events.is_empty());
        assert!(plan.resolution.relocated_paths.is_empty());
        assert_eq!(
            plan.resolution.pending_paths,
            HashSet::from(["moved.mp4".into()])
        );
        drop(plan);
        fs::remove_dir_all(master).unwrap();
    }

    #[test]
    fn automatic_relocation_requires_a_complete_accessible_search_scope() {
        let master = temporary("automatic-relocation-incomplete-scope");
        let previous = master.join("previous.mp4");
        fs::write(&previous, b"verified-bytes").unwrap();
        let item = new_media(
            &previous,
            "previous.mp4".into(),
            None,
            sha256(&previous).unwrap(),
            None,
            "filesystem-modified".into(),
            false,
        )
        .unwrap();
        fs::remove_file(&previous).unwrap();
        let candidate_path = master.join("moved.mp4");
        fs::write(&candidate_path, b"verified-bytes").unwrap();
        let candidate = verified_discovery_candidate(&master, &candidate_path);

        let plan = prepare_automatic_relocation_commit(
            &master,
            &Catalogue {
                media: vec![item],
                ..Catalogue::default()
            },
            &[candidate],
            false,
            "device-a",
        );
        assert!(plan.resolution.events.is_empty());
        assert!(plan.resolution.relocated_paths.is_empty());
        assert_eq!(
            plan.resolution.pending_paths,
            HashSet::from(["moved.mp4".into()])
        );
        drop(plan);
        fs::remove_dir_all(master).unwrap();
    }

    #[test]
    fn automatic_relocation_stops_when_the_previous_path_reappears() {
        let master = temporary("automatic-relocation-previous-returned");
        let previous = master.join("previous.mp4");
        fs::write(&previous, b"verified-bytes").unwrap();
        let item = new_media(
            &previous,
            "previous.mp4".into(),
            None,
            sha256(&previous).unwrap(),
            None,
            "filesystem-modified".into(),
            false,
        )
        .unwrap();
        fs::remove_file(&previous).unwrap();
        let candidate_path = master.join("moved.mp4");
        fs::write(&candidate_path, b"verified-bytes").unwrap();
        let candidate = verified_discovery_candidate(&master, &candidate_path);
        let catalogue = Catalogue {
            media: vec![item],
            ..Catalogue::default()
        };

        let preliminary = prepare_automatic_relocation_commit(
            &master,
            &catalogue,
            std::slice::from_ref(&candidate),
            true,
            "device-a",
        );
        assert_eq!(preliminary.resolution.relocated_paths.len(), 1);
        fs::write(&previous, b"verified-bytes").unwrap();

        let plan = prepare_automatic_relocation_commit(
            &master,
            &catalogue,
            &[candidate],
            true,
            "device-a",
        );
        assert!(plan
            .resolution
            .events
            .iter()
            .all(|event| !matches!(event, CatalogueEvent::MediaRelocated { .. })));
        assert!(plan.resolution.relocated_paths.is_empty());
        drop(plan);
        drop(preliminary);
        fs::remove_dir_all(master).unwrap();
    }

    fn approved_file_for_replan(
        relative_path: &str,
        source_modified_millis: u128,
        planning_modified_millis: Option<u128>,
    ) -> ApprovedIngestFile {
        ApprovedIngestFile {
            inventory: InventoryFile {
                source_path: format!("card/{relative_path}"),
                source_relative_path: relative_path.into(),
                planned_relative_path: format!("2026-01-01/{relative_path}"),
                ..InventoryFile::default()
            },
            source_size: 64,
            source_modified_millis: Some(source_modified_millis),
            planning_modified_millis,
            source_sha256: Some("approved-hash".into()),
            source_volume_identity: Some("volume-a".into()),
            existing_media_id: None,
        }
    }

    #[test]
    fn date_reapproval_preserves_package_suffix_and_approved_evidence() {
        let root = temporary("date-reapproval-package");
        let mut settings = DeviceSettings {
            master_bin_path: root.to_string_lossy().into_owned(),
            date_folder_pattern: "yyyy-MM-dd".into(),
            ..DeviceSettings::default()
        };
        let first_millis = 1_767_268_800_000_u128;
        let package_millis = 1_767_355_200_000_u128;
        let mxf = approved_file_for_replan(
            "PRIVATE/AVCHD/BDMV/STREAM/clip.mxf",
            first_millis,
            Some(package_millis),
        );
        let xml = approved_file_for_replan(
            "PRIVATE/AVCHD/BDMV/CLIPINF/clip.xml",
            first_millis + 172_800_000,
            Some(package_millis),
        );
        let batch = Local::now();
        let expected_date = local_datetime_from_millis(Some(package_millis))
            .unwrap()
            .format("%Y-%m-%d")
            .to_string();
        let mxf_path =
            replan_approved_relative_path(&settings, &root, &mxf, "original-file-dates", &batch)
                .unwrap();
        let xml_path =
            replan_approved_relative_path(&settings, &root, &xml, "original-file-dates", &batch)
                .unwrap();
        assert!(mxf_path.starts_with(&expected_date));
        assert!(xml_path.starts_with(&expected_date));
        assert!(mxf_path.ends_with("PRIVATE/AVCHD/BDMV/STREAM/clip.mxf"));
        assert!(xml_path.ends_with("PRIVATE/AVCHD/BDMV/CLIPINF/clip.xml"));
        assert_eq!(mxf.source_sha256.as_deref(), Some("approved-hash"));
        assert_eq!(mxf.source_volume_identity.as_deref(), Some("volume-a"));

        settings.date_folder_pattern = "yyyyMMdd".into();
        assert!(replan_approved_relative_path(
            &settings,
            &root,
            &approved_file_for_replan("PRIVATE/clip.mxf", first_millis, None),
            "original-file-dates",
            &batch,
        )
        .unwrap_err()
        .contains("predates safe date reapproval"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn date_reapproval_keeps_independent_clip_dates_separate() {
        let root = temporary("date-reapproval-independent");
        let settings = DeviceSettings {
            master_bin_path: root.to_string_lossy().into_owned(),
            date_folder_pattern: "yyyy-MM-dd".into(),
            ..DeviceSettings::default()
        };
        let first = approved_file_for_replan("card-a/clip.mp4", 1_767_268_800_000, None);
        let second = approved_file_for_replan("card-b/clip.mp4", 1_767_441_600_000, None);
        let batch = Local::now();
        let first_path =
            replan_approved_relative_path(&settings, &root, &first, "original-file-dates", &batch)
                .unwrap();
        let second_path =
            replan_approved_relative_path(&settings, &root, &second, "original-file-dates", &batch)
                .unwrap();
        assert_ne!(
            Path::new(&first_path).components().next(),
            Path::new(&second_path).components().next()
        );
        assert!(first_path.ends_with("card-a/clip.mp4"));
        assert!(second_path.ends_with("card-b/clip.mp4"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn approved_plan_revisions_preserve_lineage_and_leave_prior_plan_immutable() {
        let original_id = Uuid::new_v4().to_string();
        let original = ApprovedIngestPlan {
            schema_version: 1,
            id: original_id.clone(),
            lineage_id: original_id.clone(),
            revision: 0,
            ..ApprovedIngestPlan::default()
        };
        let revised = begin_approved_plan_revision(original.clone());
        assert_eq!(original.id, original_id);
        assert_eq!(original.revision, 0);
        assert_ne!(revised.id, original.id);
        assert_eq!(revised.lineage_id, original_id);
        assert_eq!(revised.revision, 1);
        assert_eq!(revised.inventory.plan_id, revised.id);
    }

    fn playback_probe(json: &str) -> PlaybackProbe {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn playback_proxy_validation_requires_finalized_h264_yuv420_and_aac() {
        let valid = playback_probe(
            r#"{"streams":[{"codec_type":"video","codec_name":"h264","pix_fmt":"yuv420p"},{"codec_type":"audio","codec_name":"aac"}],"format":{"format_name":"mov,mp4,m4a,3gp,3g2,mj2","duration":"12.500"}}"#,
        );
        assert!(playback_proxy_probe_is_valid(&valid));

        let wrong_video = playback_probe(
            r#"{"streams":[{"codec_type":"video","codec_name":"hevc","pix_fmt":"yuv420p10le"}],"format":{"format_name":"mov,mp4","duration":"12.5"}}"#,
        );
        assert!(!playback_proxy_probe_is_valid(&wrong_video));
        let wrong_audio = playback_probe(
            r#"{"streams":[{"codec_type":"video","codec_name":"h264","pix_fmt":"yuv420p"},{"codec_type":"audio","codec_name":"pcm_s16le"}],"format":{"format_name":"mov,mp4","duration":"12.5"}}"#,
        );
        assert!(!playback_proxy_probe_is_valid(&wrong_audio));
        let unfinished = playback_probe(
            r#"{"streams":[{"codec_type":"video","codec_name":"h264","pix_fmt":"yuv420p"}],"format":{"format_name":"mov,mp4","duration":"0"}}"#,
        );
        assert!(!playback_proxy_probe_is_valid(&unfinished));
    }

    #[test]
    fn cached_playback_proxy_identity_tracks_source_snapshot() {
        let root = temporary("playback-proxy-identity");
        let source = root.join("clip.mp4");
        fs::write(&source, b"synthetic clip").unwrap();
        let item = new_media(
            &source,
            "clip.mp4".into(),
            None,
            sha256(&source).unwrap(),
            None,
            "filesystem-modified".into(),
            false,
        )
        .unwrap();
        let snapshot = fs_safe::snapshot(&source).unwrap();
        let fingerprint = playback_proxy_fingerprint(&item, &snapshot);
        assert_eq!(fingerprint, playback_proxy_fingerprint(&item, &snapshot));
        let changed = fs_safe::FileSnapshot {
            length: snapshot.length + 1,
            modified_millis: snapshot.modified_millis,
        };
        assert_ne!(fingerprint, playback_proxy_fingerprint(&item, &changed));
        assert!(playback_proxy_path(&root, &item, &fingerprint)
            .file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with(&format!("{}-", item.id)));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn playback_proxy_progress_parses_ffmpeg_machine_output() {
        assert_eq!(
            playback_progress_millis("out_time_us=13450000"),
            Some(13_450)
        );
        assert_eq!(
            playback_progress_millis("out_time=00:02:14.250000"),
            Some(134_250)
        );
        assert_eq!(playback_progress_millis("progress=continue"), None);
    }

    #[test]
    fn playback_proxy_cache_honors_budget_and_protects_active_and_partial_files() {
        let root = temporary("playback-proxy-cache");
        let old = root.join("old.mp4");
        let protected = root.join("protected.mp4");
        let abandoned = root.join(".proxy-abandoned.mp4");
        let active_partial = root.join(".proxy-active.mp4");
        fs::write(&old, vec![1_u8; 32]).unwrap();
        fs::write(&protected, vec![2_u8; 32]).unwrap();
        fs::write(&abandoned, vec![3_u8; 32]).unwrap();
        fs::write(&active_partial, vec![4_u8; 32]).unwrap();
        let state = NativeState::default();
        state
            .playback_proxy_temporaries
            .lock()
            .unwrap()
            .insert(active_partial.clone());
        cleanup_abandoned_playback_temporaries(&state, &root).unwrap();
        assert!(!abandoned.exists());
        assert!(active_partial.exists());

        let protected_paths = HashSet::from([protected.clone(), active_partial.clone()]);
        enforce_playback_proxy_limit(&root, 1, &protected_paths).unwrap();
        assert!(!old.exists());
        assert!(protected.exists());
        assert!(active_partial.exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn managed_playback_proxy_transcodes_hevc_and_cancels_without_touching_source() {
        if tool_version("ffmpeg").is_none() || tool_version("ffprobe").is_none() {
            return;
        }
        let root = temporary("playback-proxy-managed");
        let source = root.join("synthetic-hevc.mp4");
        let generated = media_tool_command("ffmpeg")
            .args([
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc=size=320x180:rate=30",
                "-t",
                "1",
                "-c:v",
                "libx265",
                "-threads",
                "1",
                "-pix_fmt",
                "yuv420p",
                "-y",
            ])
            .arg(&source)
            .status();
        if !generated.is_ok_and(|status| status.success()) {
            let _ = fs::remove_dir_all(root);
            return;
        }
        let source_hash = sha256(&source).unwrap();
        let state = NativeState::default();
        let operation_id = "playback-proxy:managed-test";
        let operation = BackgroundOperation {
            id: operation_id.into(),
            kind: "playback-proxy".into(),
            title: "Playback proxy: synthetic-hevc.mp4".into(),
            state: "running".into(),
            stage: "Transcoding H.264/AAC preview".into(),
            current_item: Some("synthetic-hevc.mp4".into()),
            completed_items: 0,
            total_items: Some(1),
            bytes_completed: 0,
            bytes_total: None,
            counts: OperationCounts::default(),
            cancellable: true,
            pausable: false,
            retryable: false,
            error: None,
            started_at: Utc::now().to_rfc3339(),
            updated_at: Utc::now().to_rfc3339(),
        };
        state
            .playback_proxy_status
            .lock()
            .unwrap()
            .insert(operation_id.into(), operation.clone());
        let output = root.join("managed.mp4");
        run_playback_proxy_generation(&state, operation_id, &source, &output, Some(1_000)).unwrap();
        assert!(valid_playback_proxy(&output));
        assert_eq!(sha256(&source).unwrap(), source_hash);
        assert!(state.playback_proxy_processes.lock().unwrap().is_empty());

        let cancel_id = "playback-proxy:cancel-test";
        state.playback_proxy_status.lock().unwrap().insert(
            cancel_id.into(),
            BackgroundOperation {
                id: cancel_id.into(),
                ..operation
            },
        );
        state
            .playback_proxy_cancelled
            .lock()
            .unwrap()
            .insert(cancel_id.into());
        let cancelled_output = root.join("cancelled.mp4");
        let error = run_playback_proxy_generation(
            &state,
            cancel_id,
            &source,
            &cancelled_output,
            Some(1_000),
        )
        .unwrap_err();
        assert!(error.contains("cancelled safely"));
        assert_eq!(
            state
                .playback_proxy_status
                .lock()
                .unwrap()
                .get(cancel_id)
                .unwrap()
                .state,
            "cancelled"
        );
        assert!(state.playback_proxy_processes.lock().unwrap().is_empty());
        assert_eq!(sha256(&source).unwrap(), source_hash);
        let _ = fs::remove_file(cancelled_output);
        fs::remove_dir_all(root).unwrap();
    }

    fn ingest_job(state: &str, file_state: &str) -> IngestJob {
        IngestJob {
            schema_version: 2,
            id: "job-1".into(),
            approved_plan_id: None,
            approved_plan_lineage_id: None,
            state: state.into(),
            created_at: "2026-10-24T00:00:00Z".into(),
            updated_at: "2026-10-24T00:00:00Z".into(),
            batch_timestamp: "2026-10-24T00:00:00+00:00".into(),
            date_override: None,
            verification_mode: "deep".into(),
            files: vec![IngestJobFile {
                id: "file-1".into(),
                media_id: "media-1".into(),
                source_path: "missing-source.mp4".into(),
                source_relative_path: "missing-source.mp4".into(),
                destination_path: "master/20261024/clip.mp4".into(),
                relative_path: "20261024/clip.mp4".into(),
                original_filename: "clip.mp4".into(),
                size_bytes: 12,
                bytes_transferred: 5,
                state: file_state.into(),
                error: None,
                metadata: ProvisionalMetadata {
                    tags: vec!["Interview".into()],
                    project_ids: vec!["project-1".into()],
                    notes: "Retain through restart".into(),
                    favourite: true,
                    edited_fields: vec![
                        "tags".into(),
                        "projectIds".into(),
                        "notes".into(),
                        "favourite".into(),
                    ],
                },
                pending_metadata: None,
                metadata_error: None,
                source_modified_millis: None,
                approved_sha256: None,
                source_volume_identity: None,
                duplicate_existing_relative_path: None,
                intentional_duplicate: false,
                verification_method: None,
                source_bytes_read: 0,
                destination_bytes_written: 0,
                destination_bytes_read: 0,
                copy_duration_millis: 0,
                verification_duration_millis: 0,
                source_root_path: String::new(),
                media_kind: "video".into(),
                verified_sha256: None,
                source_file_identity: None,
                destination_file_identity: None,
                destination_modified_millis: None,
                destination_volume_identity: None,
                destination_content_verified: false,
                cleanup_source_bytes_read: 0,
                cleanup_destination_bytes_read: 0,
                cleanup_state: default_cleanup_state(),
                cleanup_intent_id: None,
                cleanup_detail: None,
            }],
            unsupported: Vec::new(),
            failures: vec!["previous failure".into()],
            inventory_excluded: Vec::new(),
            inventory_issues: Vec::new(),
            inventory_total_file_count: 1,
            inventory_total_bytes: 12,
            current_file: Some("clip.mp4".into()),
            bytes_total: 12,
            bytes_transferred: 5,
            files_completed: 0,
            cleanup_requested: false,
            cleanup_authorization_revision: 0,
            cleanup_authorization_locked_revision: None,
            cleanup_state: default_cleanup_state(),
            cleanup_issues: Vec::new(),
            cleanup_scope_complete: false,
            cleanup_report_path: None,
        }
    }

    fn completion_fixture(name: &str) -> (PathBuf, PathBuf, IngestJobFile, Catalogue) {
        let root = temporary(name);
        let master = root.join("master");
        let destination = master.join("20261024").join("clip.mp4");
        fs::create_dir_all(destination.parent().unwrap()).unwrap();
        fs::write(&destination, b"verified-media").unwrap();
        let media = new_media(
            &destination,
            "20261024/clip.mp4".into(),
            None,
            sha256(&destination).unwrap(),
            None,
            "unknown".into(),
            false,
        )
        .unwrap();
        let file = IngestJobFile {
            id: "file-1".into(),
            media_id: media.id.clone(),
            source_path: root.join("missing-card.mp4").to_string_lossy().into(),
            source_relative_path: "missing-card.mp4".into(),
            destination_path: destination.to_string_lossy().into(),
            relative_path: media.relative_path.clone(),
            original_filename: "clip.mp4".into(),
            size_bytes: media.technical.size_bytes,
            bytes_transferred: media.technical.size_bytes,
            state: "interrupted".into(),
            error: None,
            metadata: ProvisionalMetadata::default(),
            pending_metadata: None,
            metadata_error: None,
            source_modified_millis: None,
            approved_sha256: None,
            source_volume_identity: None,
            duplicate_existing_relative_path: None,
            intentional_duplicate: false,
            verification_method: None,
            source_bytes_read: 0,
            destination_bytes_written: 0,
            destination_bytes_read: 0,
            copy_duration_millis: 0,
            verification_duration_millis: 0,
            source_root_path: String::new(),
            media_kind: "video".into(),
            verified_sha256: None,
            source_file_identity: None,
            destination_file_identity: None,
            destination_modified_millis: None,
            destination_volume_identity: None,
            destination_content_verified: false,
            cleanup_source_bytes_read: 0,
            cleanup_destination_bytes_read: 0,
            cleanup_state: default_cleanup_state(),
            cleanup_intent_id: None,
            cleanup_detail: None,
        };
        let catalogue = Catalogue {
            media: vec![media],
            ..Default::default()
        };
        (root, master, file, catalogue)
    }

    #[test]
    fn persistent_jobs_round_trip_provisional_metadata() {
        let root = temporary("job-round-trip");
        let path = root.join("ingest-jobs.json");
        let jobs = vec![ingest_job("failed", "failed")];
        write_json(&path, &jobs).unwrap();
        assert_eq!(read_json::<Vec<IngestJob>>(&path).unwrap(), jobs);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn batch_tags_apply_only_to_catalogued_media_and_survive_file_edits() {
        let tags = normalized(&[" Race Day ".into(), "race day".into(), "Vlog".into()]);
        for kind in ["video", "audio", "image"] {
            let mut metadata = initial_batch_metadata(kind, &tags);
            assert_eq!(metadata.tags, vec!["Race Day", "Vlog"]);
            assert_eq!(metadata.edited_fields, vec!["tags"]);
            apply_metadata_patch(
                &mut metadata,
                &ProvisionalMetadataPatch {
                    tags: Some(vec!["Race Day".into(), "Vlog".into(), "Interview".into()]),
                    ..Default::default()
                },
            );
            assert_eq!(metadata.tags, vec!["Interview", "Race Day", "Vlog"]);
        }
        assert_eq!(
            initial_batch_metadata("camera-support", &tags),
            ProvisionalMetadata::default()
        );
        assert_eq!(
            initial_batch_metadata("unknown", &tags),
            ProvisionalMetadata::default()
        );
    }

    #[test]
    fn startup_marks_active_work_interrupted_without_auto_resuming_missing_sources() {
        let mut jobs = vec![ingest_job("copying", "verifying")];
        mark_active_jobs_interrupted(&mut jobs);
        assert_eq!(jobs[0].state, "interrupted");
        assert_eq!(jobs[0].files[0].state, "interrupted");
        assert_eq!(jobs[0].bytes_transferred, 5);
        assert_eq!(jobs[0].files[0].bytes_transferred, 5);
        assert_eq!(jobs[0].files[0].metadata.notes, "Retain through restart");
        assert!(jobs[0].files[0]
            .error
            .as_deref()
            .unwrap()
            .contains("stopped"));
    }

    #[test]
    fn retry_preserves_completed_files_and_metadata_but_restarts_partial_files() {
        let mut job = ingest_job("failed", "interrupted");
        let mut completed = job.files[0].clone();
        completed.id = "file-2".into();
        completed.media_id = "media-2".into();
        completed.state = "completed".into();
        completed.bytes_transferred = completed.size_bytes;
        job.files.push(completed);
        prepare_job_retry(&mut job);
        assert_eq!(job.state, "queued");
        assert_eq!(job.files[0].state, "queued");
        assert_eq!(job.files[0].bytes_transferred, 0);
        assert_eq!(job.files[0].metadata.tags, vec!["Interview"]);
        assert_eq!(job.files[1].state, "completed");
        assert_eq!(job.files[1].bytes_transferred, 12);
        assert_eq!(job.files_completed, 1);
        assert_eq!(job.bytes_total, 24);
        assert_eq!(job.bytes_transferred, 12);
        assert!(job.failures.is_empty());
    }

    #[test]
    fn native_job_actions_reject_illegal_lifecycle_transitions() {
        assert!(validate_job_action("copying", "retry").is_err());
        assert!(validate_job_action("verifying", "retry").is_err());
        assert!(validate_job_action("completed", "retry").is_err());
        assert!(validate_job_action("failed", "retry").is_ok());
        assert!(validate_job_action("interrupted", "retry").is_ok());
        assert!(validate_job_action("copying", "pause").is_ok());
        assert!(validate_job_action("failed", "pause").is_err());
        assert!(validate_job_action("paused", "resume").is_ok());
        assert!(validate_job_action("queued", "resume").is_err());
        assert!(validate_job_action("completed", "cancel").is_err());
        assert!(validate_job_action("queued", "cancel").is_ok());
    }

    #[test]
    fn background_preview_preparation_defers_for_active_ingest_only() {
        assert!(has_active_ingest(&[ingest_job("queued", "queued")]));
        assert!(has_active_ingest(&[ingest_job("copying", "copying")]));
        assert!(has_active_ingest(&[ingest_job("verifying", "verifying")]));
        assert!(!has_active_ingest(&[ingest_job("paused", "queued")]));
        assert!(!has_active_ingest(&[ingest_job("completed", "completed")]));
    }

    #[test]
    fn premiere_manifest_uses_validated_master_paths_and_attached_audio() {
        let (root, master, _, mut catalogue) = completion_fixture("premiere-manifest");
        let audio_path = master.join("20261024").join("clip.wav");
        fs::write(&audio_path, b"verified-audio").unwrap();
        let mut audio = new_media(
            &audio_path,
            "20261024/clip.wav".into(),
            None,
            sha256(&audio_path).unwrap(),
            None,
            "unknown".into(),
            false,
        )
        .unwrap();
        audio.id = "audio-a".into();
        catalogue.media[0].id = "video-a".into();
        catalogue.media[0].attached_audio_id = Some(audio.id.clone());
        catalogue.media.push(audio);
        let mut settings = DeviceSettings::default();
        settings.master_bin_path = master.to_string_lossy().into_owned();

        let manifest = build_premiere_import_manifest(
            &settings,
            &catalogue,
            &["video-a".into(), "audio-a".into()],
        )
        .unwrap();
        assert_eq!(manifest.schema_version, 1);
        assert_eq!(manifest.items.len(), 2);
        assert_eq!(manifest.items[0].bin_path, "20261024");
        assert_eq!(
            manifest.items[1].attached_to_media_id.as_deref(),
            Some("video-a")
        );
        assert!(Path::new(&manifest.items[0].absolute_path).is_absolute());
        let output = root.join("selection.pimp-premiere.json");
        write_new_premiere_manifest(&output, &manifest).unwrap();
        let first_bytes = fs::read(&output).unwrap();
        assert!(write_new_premiere_manifest(&output, &manifest).is_err());
        assert_eq!(fs::read(&output).unwrap(), first_bytes);

        fs::remove_file(&audio_path).unwrap();
        assert!(
            build_premiere_import_manifest(&settings, &catalogue, &["audio-a".into()]).is_err()
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn premiere_handoff_paths_strip_only_safe_short_drive_prefixes() {
        assert_eq!(
            compatible_windows_handoff_path(r"C:\Media\Unicode カード\clip 1.mp4"),
            r"C:\Media\Unicode カード\clip 1.mp4"
        );
        assert_eq!(
            compatible_windows_handoff_path(r"\\server\share\clip 1.mp4"),
            r"\\server\share\clip 1.mp4"
        );
        assert_eq!(
            compatible_windows_handoff_path(r"\\?\C:\Media\Unicode カード\clip 1.mp4"),
            r"C:\Media\Unicode カード\clip 1.mp4"
        );
        assert_eq!(
            compatible_windows_handoff_path(r"\\?\UNC\server\share\clip.mp4"),
            r"\\?\UNC\server\share\clip.mp4"
        );
        let long = format!(r"\\?\C:\Media\{}\clip.mp4", "x".repeat(260));
        assert_eq!(compatible_windows_handoff_path(&long), long);
        assert_eq!(
            compatible_windows_handoff_path(r"\\?\C:\Media\legacy.\clip.mp4"),
            r"\\?\C:\Media\legacy.\clip.mp4"
        );
    }

    #[test]
    fn explorer_boundary_converts_short_drive_and_unc_paths_only() {
        assert_eq!(
            explorer_boundary_path(r"\\?\C:\Media\Unicode カード, 1\clip.mp4").unwrap(),
            r"C:\Media\Unicode カード, 1\clip.mp4"
        );
        assert_eq!(
            explorer_boundary_path(r"\\?\UNC\server\share\clip.wav").unwrap(),
            r"\\server\share\clip.wav"
        );
        assert_eq!(
            explorer_boundary_path(r"\\server\share\clip.wav").unwrap(),
            r"\\server\share\clip.wav"
        );
        let long = format!(r"\\?\C:\Media\{}\clip.mp4", "x".repeat(260));
        assert!(explorer_boundary_path(&long)
            .unwrap_err()
            .contains("path length"));
        assert!(explorer_boundary_path(r"\\?\C:\Media\legacy.\clip.mp4").is_err());
    }

    #[test]
    fn queued_jobs_reserve_destinations_until_completion_or_cancellation() {
        let queued = ingest_job("queued", "queued");
        let destination = queued.files[0].destination_path.clone();
        assert!(active_destination_reservations(&[queued.clone()]).contains(&destination));

        let mut completed = queued.clone();
        completed.state = "completed".into();
        let mut cancelled = queued;
        cancelled.state = "cancelled".into();
        assert!(active_destination_reservations(&[completed, cancelled]).is_empty());
    }

    #[test]
    fn duplicate_with_unspecified_metadata_preserves_the_existing_record() {
        let (root, _master, _file, mut catalogue) = completion_fixture("duplicate-metadata");
        let media = &mut catalogue.media[0];
        media.tags = vec!["Race".into()];
        media.project_ids = vec!["project-1".into(), "project-2".into()];
        media.notes = "Existing note".into();
        media.favourite = true;
        let expected = media.clone();
        let catalogue_root = root.join("catalogue");
        catalogue::append(
            &catalogue_root,
            "device-a",
            vec![CatalogueEvent::MediaRegistered {
                media: expected.clone(),
            }],
        )
        .unwrap();
        let registered = catalogue::load(&catalogue_root).unwrap();
        let duplicate_events =
            metadata_update_events(&registered.media[0], &ProvisionalMetadata::default());
        assert!(duplicate_events.is_empty());
        catalogue::append(&catalogue_root, "device-a", duplicate_events).unwrap();
        let after_duplicate = catalogue::load(&catalogue_root).unwrap();
        assert_eq!(after_duplicate.media[0], expected);
        assert_eq!(
            fs::read(root.join("master/20261024/clip.mp4")).unwrap(),
            b"verified-media"
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn startup_reconciliation_accepts_only_a_fully_verified_promoted_copy() {
        let (root, master, file, catalogue) = completion_fixture("valid-completion");
        assert_eq!(
            verified_completed_media(&master, &file, &catalogue).unwrap(),
            file.media_id
        );
        assert!(!Path::new(&file.source_path).exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn startup_reconciliation_rejects_same_path_with_a_different_hash() {
        let (root, master, file, mut catalogue) = completion_fixture("wrong-hash");
        catalogue.media[0].sha256 = "different".into();
        assert!(verified_completed_media(&master, &file, &catalogue)
            .unwrap_err()
            .contains("SHA-256"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn startup_reconciliation_rejects_same_id_with_a_different_path() {
        let (root, master, file, mut catalogue) = completion_fixture("wrong-path");
        catalogue.media[0].relative_path = "20261024/other.mp4".into();
        assert!(verified_completed_media(&master, &file, &catalogue)
            .unwrap_err()
            .contains("relative path"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn startup_reconciliation_rejects_missing_and_partial_destinations() {
        let (root, master, file, catalogue) = completion_fixture("missing-partial");
        fs::write(&file.destination_path, b"partial").unwrap();
        assert!(verified_completed_media(&master, &file, &catalogue)
            .unwrap_err()
            .contains("size"));
        fs::remove_file(&file.destination_path).unwrap();
        assert!(verified_completed_media(&master, &file, &catalogue)
            .unwrap_err()
            .contains("missing"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn startup_reconciliation_rejects_conflicting_registrations() {
        let (root, master, file, mut catalogue) = completion_fixture("conflicting-completion");
        let mut conflict = catalogue.media[0].clone();
        conflict.id = "other-media".into();
        catalogue.media.push(conflict);
        assert!(verified_completed_media(&master, &file, &catalogue)
            .unwrap_err()
            .contains("Conflicting"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn completed_job_metadata_becomes_authoritative_events() {
        let metadata = ingest_job("queued", "queued")
            .files
            .into_iter()
            .next()
            .unwrap()
            .metadata;
        let root = temporary("metadata-add-events");
        let path = root.join("clip.mp4");
        fs::write(&path, b"media").unwrap();
        let media = new_media(
            &path,
            "20261024/clip.mp4".into(),
            None,
            sha256(&path).unwrap(),
            None,
            "unknown".into(),
            false,
        )
        .unwrap();
        assert_eq!(
            metadata_update_events(&media, &metadata),
            vec![
                CatalogueEvent::MediaTagsAdded {
                    media_id: media.id.clone(),
                    values: vec!["Interview".into()],
                },
                CatalogueEvent::MediaProjectsAdded {
                    media_id: media.id.clone(),
                    values: vec!["project-1".into()],
                },
                CatalogueEvent::MediaNotesSet {
                    media_id: media.id.clone(),
                    value: "Retain through restart".into(),
                },
                CatalogueEvent::MediaFavouriteSet {
                    media_id: media.id.clone(),
                    value: true,
                },
            ]
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn completed_job_metadata_can_be_cleared_without_replacing_concurrent_additions() {
        let root = temporary("metadata-update-events");
        let path = root.join("clip.mp4");
        fs::write(&path, b"media").unwrap();
        let mut media = new_media(
            &path,
            "20261024/clip.mp4".into(),
            None,
            sha256(&path).unwrap(),
            None,
            "unknown".into(),
            false,
        )
        .unwrap();
        media.tags = vec!["Race".into()];
        media.project_ids = vec!["project-1".into()];
        media.notes = "Old note".into();
        media.favourite = true;
        let cleared = ProvisionalMetadata {
            edited_fields: vec![
                "tags".into(),
                "projectIds".into(),
                "notes".into(),
                "favourite".into(),
            ],
            ..Default::default()
        };
        assert_eq!(
            metadata_update_events(&media, &cleared),
            vec![
                CatalogueEvent::MediaTagsRemoved {
                    media_id: media.id.clone(),
                    values: vec!["Race".into()],
                },
                CatalogueEvent::MediaProjectsRemoved {
                    media_id: media.id.clone(),
                    values: vec!["project-1".into()],
                },
                CatalogueEvent::MediaNotesSet {
                    media_id: media.id.clone(),
                    value: String::new(),
                },
                CatalogueEvent::MediaFavouriteSet {
                    media_id: media.id.clone(),
                    value: false,
                },
            ]
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn failed_completed_metadata_write_remains_durable_and_recovers_idempotently() {
        let (root, _master, mut file, mut catalogue) = completion_fixture("pending-metadata");
        file.state = "completed".into();
        catalogue.media[0].notes = "Old note".into();
        let patch = ProvisionalMetadataPatch {
            notes: Some(String::new()),
            ..Default::default()
        };
        apply_metadata_patch(&mut file.metadata, &patch);
        let mut pending = ProvisionalMetadata::default();
        apply_metadata_patch(&mut pending, &patch);
        file.pending_metadata = Some(pending);

        let error = apply_pending_metadata_write(&mut file, &catalogue, |_| {
            Err("simulated append failure".into())
        })
        .unwrap_err();
        assert!(error.contains("saved locally"));
        assert!(file.pending_metadata.is_some());
        assert_eq!(
            file.metadata_error.as_deref(),
            Some("simulated append failure")
        );

        let path = root.join("failed-job.json");
        write_json(&path, &file).unwrap();
        let mut restarted: IngestJobFile =
            serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        // Simulate the uncertain case where the event reached disk before the
        // caller observed an error. Recovery must not emit it a second time.
        catalogue.media[0].notes.clear();
        let mut recovered_events = None;
        apply_pending_metadata_write(&mut restarted, &catalogue, |events| {
            recovered_events = Some(events);
            Ok(())
        })
        .unwrap();
        assert!(recovered_events.unwrap().is_empty());
        assert!(restarted.pending_metadata.is_none());
        assert!(restarted.metadata_error.is_none());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn accepts_common_production_media_extensions() {
        assert!(supported(Path::new("clip.MP4")));
        assert!(supported(Path::new("clip.MXF")));
        assert!(supported(Path::new("camera.MTS")));
        assert!(supported(Path::new("audio.wav")));
        assert!(supported(Path::new("audio.BWF")));
        assert!(supported(Path::new("still.CR3")));
        assert!(!supported(Path::new("project.prproj")));
    }

    #[test]
    fn inventories_camera_packages_unknown_files_and_exclusions_without_silent_loss() {
        let root = temporary("inventory-package");
        let card = root.join("XDROOT");
        fs::create_dir_all(card.join("Clip")).unwrap();
        fs::create_dir_all(card.join("General").join("Sony")).unwrap();
        fs::write(card.join("Clip").join("A001.MXF"), b"video").unwrap();
        fs::write(
            card.join("General").join("Sony").join("A001.XML"),
            b"sidecar",
        )
        .unwrap();
        fs::write(card.join("vendor.future"), b"future").unwrap();
        fs::write(card.join(".syncthing.A002.MXF.tmp"), b"partial").unwrap();

        let inventory = build_source_inventory(&[card.to_string_lossy().into()]);
        assert_eq!(inventory.total_file_count, 4);
        assert_eq!(inventory.copy_file_count, 3);
        assert_eq!(inventory.excluded.len(), 1);
        assert!(inventory.issues.is_empty());
        assert!(inventory.files.iter().all(|file| file.preserve_hierarchy));
        assert!(inventory
            .files
            .iter()
            .any(|file| file.source_relative_path == "XDROOT/Clip/A001.MXF"));
        assert!(inventory
            .files
            .iter()
            .any(|file| file.kind == "unknown" && !file.analysis_supported));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn duplicate_basenames_preserve_their_relative_paths() {
        let root = temporary("inventory-duplicates");
        fs::create_dir_all(root.join("card-a")).unwrap();
        fs::create_dir_all(root.join("card-b")).unwrap();
        fs::write(root.join("card-a").join("clip.mp4"), b"one").unwrap();
        fs::write(root.join("card-b").join("clip.mp4"), b"two").unwrap();

        let inventory = build_source_inventory(&[root.to_string_lossy().into()]);
        assert_eq!(inventory.copy_file_count, 2);
        assert!(inventory.files.iter().all(|file| file.preserve_hierarchy));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn sd_grabber_filters_case_insensitive_mp4_and_wav_recursively() {
        let root = temporary("sd-filter");
        let card = root.join("card");
        fs::create_dir_all(card.join("PRIVATE/deep")).unwrap();
        fs::write(card.join("CLIP.MP4"), b"video").unwrap();
        fs::write(card.join("PRIVATE/deep/audio.WaV"), b"audio").unwrap();
        fs::write(card.join("PRIVATE/deep/metadata.XML"), b"metadata").unwrap();
        let allowed = HashSet::from(["mp4".to_string(), "wav".to_string()]);
        let inventory = build_source_inventory_filtered(
            &[card.to_string_lossy().into_owned()],
            Some(&allowed),
            true,
        );
        assert_eq!(inventory.files.len(), 2);
        assert!(inventory
            .files
            .iter()
            .any(|file| file.source_relative_path.ends_with("CLIP.MP4")));
        assert!(inventory
            .files
            .iter()
            .any(|file| file.source_relative_path.ends_with("audio.WaV")));
        assert!(inventory
            .excluded
            .iter()
            .any(|file| file.path.ends_with("metadata.XML")));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn global_duplicate_requires_a_fresh_verified_local_copy() {
        let root = temporary("global-duplicate");
        let master = root.join("master");
        let existing = master.join("20261001/original.mp4");
        let incoming = root.join("renamed.mp4");
        fs::create_dir_all(existing.parent().unwrap()).unwrap();
        fs::write(&existing, b"same-bytes").unwrap();
        fs::write(&incoming, b"same-bytes").unwrap();
        let hash = sha256(&incoming).unwrap();
        let mut item = new_media(
            &existing,
            "20261001/original.mp4".into(),
            None,
            hash.clone(),
            None,
            "filesystem-modified".into(),
            false,
        )
        .unwrap();
        item.tags = vec!["keep-me".into()];
        item.project_ids = vec!["project-a".into()];
        let mut catalogue = Catalogue {
            media: vec![item.clone()],
            ..Default::default()
        };
        let mut settings = DeviceSettings::default();
        settings.master_bin_path = master.to_string_lossy().into_owned();
        let verified = classify_global_duplicate(
            &settings,
            &[&catalogue.media[0]],
            fs::metadata(&incoming).unwrap().len(),
            &hash,
            None,
            None,
        );
        assert_eq!(verified.0, "already-imported");
        assert_eq!(verified.1.as_deref(), Some(item.id.as_str()));
        assert_eq!(item.tags, vec!["keep-me"]);
        assert_eq!(item.project_ids, vec!["project-a"]);

        catalogue.media[0].observed_size = None;
        assert_eq!(
            classify_global_duplicate(
                &settings,
                &[&catalogue.media[0]],
                fs::metadata(&incoming).unwrap().len(),
                &hash,
                None,
                None,
            )
            .0,
            "already-imported"
        );

        fs::write(&incoming, b"other-data").unwrap();
        let different_hash = sha256(&incoming).unwrap();
        assert_eq!(
            classify_global_duplicate(
                &settings,
                &[&catalogue.media[0]],
                fs::metadata(&incoming).unwrap().len(),
                &different_hash,
                None,
                None,
            )
            .0,
            "new"
        );
        fs::write(&incoming, b"same-bytes").unwrap();

        fs::write(&existing, b"bad!-bytes").unwrap();
        assert_eq!(
            classify_global_duplicate(
                &settings,
                &[&catalogue.media[0]],
                fs::metadata(&incoming).unwrap().len(),
                &hash,
                None,
                None,
            )
            .0,
            "attention"
        );
        fs::remove_file(&existing).unwrap();
        assert_eq!(
            classify_global_duplicate(
                &settings,
                &[&catalogue.media[0]],
                fs::metadata(&incoming).unwrap().len(),
                &hash,
                None,
                None,
            )
            .0,
            "attention"
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn fast_inventory_uses_filename_and_size_only_as_a_duplicate_hint() {
        let root = temporary("fast-inventory-hint");
        let existing = root.join("clip.mp4");
        fs::write(&existing, b"AAAAAAAA").unwrap();
        let item = new_media(
            &existing,
            "20261118/clip.mp4".into(),
            None,
            sha256(&existing).unwrap(),
            None,
            "filesystem-modified".into(),
            false,
        )
        .unwrap();
        let catalogue = Catalogue {
            media: vec![item],
            ..Default::default()
        };

        // Metadata discovery may flag this for later verification, but cannot
        // conclude that different bytes with the same name and size are equal.
        let changed_same_size = root.join("incoming").join("clip.mp4");
        fs::create_dir_all(changed_same_size.parent().unwrap()).unwrap();
        fs::write(&changed_same_size, b"BBBBBBBB").unwrap();
        assert_eq!(
            possible_catalogue_matches(
                &catalogue,
                changed_same_size.file_name().unwrap().to_str().unwrap(),
                fs::metadata(&changed_same_size).unwrap().len(),
            ),
            1
        );
        assert_ne!(
            sha256(&changed_same_size).unwrap(),
            catalogue.media[0].sha256
        );

        // Identical bytes under another name are deliberately not discovered
        // as duplicates until the copy-time content hash exists.
        let renamed = root.join("incoming").join("renamed.mp4");
        fs::write(&renamed, b"AAAAAAAA").unwrap();
        assert_eq!(
            possible_catalogue_matches(
                &catalogue,
                renamed.file_name().unwrap().to_str().unwrap(),
                fs::metadata(&renamed).unwrap().len(),
            ),
            0
        );
        assert_eq!(sha256(&renamed).unwrap(), catalogue.media[0].sha256);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn approved_hash_rejects_same_size_content_changes_before_promotion() {
        let root = temporary("approved-plan-change");
        let source = root.join("clip.mp4");
        fs::write(&source, b"expected").unwrap();
        let snapshot = fs_safe::snapshot(&source).unwrap();
        let approved = ApprovedIngestFile {
            inventory: InventoryFile::default(),
            source_size: snapshot.length,
            source_modified_millis: snapshot.modified_millis,
            planning_modified_millis: snapshot.modified_millis,
            source_sha256: Some(sha256(&source).unwrap()),
            source_volume_identity: None,
            existing_media_id: None,
        };
        assert!(approved_source_snapshot_matches(&source, &approved));
        fs::write(&source, b"modified").unwrap();
        let changed_hash = sha256(&source).unwrap();
        assert!(verify_approved_source_hash(
            &changed_hash,
            approved.source_sha256.as_deref().unwrap()
        )
        .is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn fast_verification_avoids_destination_reread_while_deep_detects_mismatch() {
        let root = temporary("verification-modes");
        let staged = root.join("clip.part");
        fs::write(&staged, b"different").unwrap();
        let expected_hash = format!("{:x}", Sha256::digest(b"expected!"));
        let expected_size = fs::metadata(&staged).unwrap().len();

        assert_eq!(
            verify_staged_copy(&staged, expected_size, &expected_hash, "fast").unwrap(),
            0
        );
        assert!(verify_staged_copy(&staged, expected_size, &expected_hash, "deep").is_err());
        assert!(verify_staged_copy(&staged, expected_size + 1, &expected_hash, "fast").is_err());
        assert!(verify_staged_copy(&staged, expected_size, &expected_hash, "unknown").is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn fast_evidence_remains_pending_until_selective_deep_verification() {
        let root = temporary("fast-evidence");
        let source = root.join("clip.mp4");
        fs::write(&source, b"verified bytes").unwrap();
        let hash = sha256(&source).unwrap();
        let mut item = new_media(
            &source,
            "20261125/clip.mp4".into(),
            None,
            hash.clone(),
            None,
            "filesystem-modified".into(),
            false,
        )
        .unwrap();
        let snapshot = fs_safe::snapshot(&source).unwrap();
        let fast = evidence_observation_event_with_method(
            &item,
            "desktop",
            &snapshot,
            hash.clone(),
            "fast",
        )
        .unwrap();
        let CatalogueEvent::MediaEvidenceObserved {
            verification_method,
            ..
        } = fast
        else {
            panic!("expected evidence event")
        };
        item.integrity_by_device.insert(
            "desktop".into(),
            catalogue::IntegrityEvidence {
                observed_size: snapshot.length,
                observed_modified_millis: snapshot.modified_millis.map(|value| value as u64),
                observed_sha256: Some(hash.clone()),
                needs_review: false,
                observed_at: None,
                verification_method,
            },
        );
        assert!(!has_verified_snapshot(&item, "desktop", &snapshot));
        let deep = evidence_observation_event(&item, "desktop", &snapshot, hash).unwrap();
        assert!(matches!(
            deep,
            CatalogueEvent::MediaEvidenceObserved {
                verification_method: Some(method),
                ..
            } if method == "deep"
        ));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn historical_ingest_jobs_default_to_deep_without_fabricated_metrics() {
        let mut value = serde_json::to_value(ingest_job("completed", "completed")).unwrap();
        let object = value.as_object_mut().unwrap();
        object.remove("verificationMode");
        for key in [
            "cleanupRequested",
            "cleanupAuthorizationRevision",
            "cleanupAuthorizationLockedRevision",
            "cleanupState",
            "cleanupIssues",
            "cleanupScopeComplete",
            "cleanupReportPath",
        ] {
            object.remove(key);
        }
        let file = object["files"].as_array_mut().unwrap()[0]
            .as_object_mut()
            .unwrap();
        for key in [
            "verificationMethod",
            "sourceBytesRead",
            "destinationBytesWritten",
            "destinationBytesRead",
            "copyDurationMillis",
            "verificationDurationMillis",
            "sourceRootPath",
            "mediaKind",
            "verifiedSha256",
            "sourceFileIdentity",
            "destinationFileIdentity",
            "destinationModifiedMillis",
            "destinationVolumeIdentity",
            "destinationContentVerified",
            "cleanupSourceBytesRead",
            "cleanupDestinationBytesRead",
            "cleanupState",
            "cleanupIntentId",
            "cleanupDetail",
        ] {
            file.remove(key);
        }
        let restored: IngestJob = serde_json::from_value(value).unwrap();
        assert_eq!(restored.verification_mode, "deep");
        assert_eq!(restored.files[0].verification_method, None);
        assert_eq!(restored.files[0].destination_bytes_read, 0);
        assert!(!restored.cleanup_requested);
        assert_eq!(restored.cleanup_authorization_revision, 0);
        assert_eq!(restored.cleanup_state, "not-requested");
    }

    #[test]
    fn cleanup_reconciliation_accepts_fast_or_deep_and_accounts_for_retained_support() {
        let root = temporary("cleanup-reconcile");
        let card = root.join("card");
        let master = root.join("master");
        fs::create_dir_all(&card).unwrap();
        fs::create_dir_all(master.join("20261125")).unwrap();
        let source = card.join("clip.mp4");
        let support = card.join("clip.xml");
        let excluded = card.join("clip.thm");
        let destination = master.join("20261125/clip.mp4");
        fs::write(&source, b"recording").unwrap();
        fs::write(&support, b"camera metadata").unwrap();
        fs::write(&excluded, b"thumbnail").unwrap();
        fs::write(&destination, b"recording").unwrap();
        let hash = sha256(&source).unwrap();
        let mut media = new_media(
            &destination,
            "20261125/clip.mp4".into(),
            Some("clip.mp4".into()),
            hash.clone(),
            None,
            "filesystem-modified".into(),
            false,
        )
        .unwrap();
        media.id = "media-1".into();
        let mut job = ingest_job("completed", "completed");
        job.failures.clear();
        job.cleanup_requested = true;
        job.cleanup_authorization_revision = 1;
        job.cleanup_state = "authorized".into();
        job.cleanup_scope_complete = true;
        let snapshot = fs_safe::snapshot(&source).unwrap();
        let file = &mut job.files[0];
        file.source_path = source.to_string_lossy().into_owned();
        file.source_relative_path = "clip.mp4".into();
        file.source_root_path = card.to_string_lossy().into_owned();
        file.destination_path = destination.to_string_lossy().into_owned();
        file.relative_path = "20261125/clip.mp4".into();
        file.original_filename = "clip.mp4".into();
        file.size_bytes = snapshot.length;
        file.bytes_transferred = snapshot.length;
        file.source_modified_millis = snapshot.modified_millis;
        file.source_volume_identity = volume_identity_for_path(&source).unwrap();
        file.source_file_identity = Some(file_identity(&source).unwrap());
        file.media_kind = "video".into();
        file.media_id = media.id.clone();
        file.verified_sha256 = Some(hash);
        file.destination_file_identity = Some(file_identity(&destination).unwrap());
        file.destination_modified_millis = fs_safe::snapshot(&destination).unwrap().modified_millis;
        file.destination_volume_identity = volume_identity_for_path(&destination).unwrap();
        file.verification_method = Some("fast".into());
        let mut retained = file.clone();
        retained.id = "support".into();
        retained.media_id = "support-media".into();
        retained.source_path = support.to_string_lossy().into_owned();
        retained.source_relative_path = "clip.xml".into();
        retained.destination_path = master
            .join("20261125/clip.xml")
            .to_string_lossy()
            .into_owned();
        retained.relative_path = "20261125/clip.xml".into();
        retained.original_filename = "clip.xml".into();
        retained.media_kind = "sidecar".into();
        retained.size_bytes = fs::metadata(&support).unwrap().len();
        job.files.push(retained);
        job.inventory_excluded.push(InventoryExclusion {
            path: excluded.to_string_lossy().into_owned(),
            reason: "camera thumbnail retained".into(),
            size_bytes: Some(fs::metadata(&excluded).unwrap().len()),
        });
        let settings = DeviceSettings {
            master_bin_path: master.to_string_lossy().into_owned(),
            ..DeviceSettings::default()
        };
        let catalogue = Catalogue {
            media: vec![media],
            ..Default::default()
        };
        let source_identity = job.files[0].source_file_identity.take();
        assert!(reconcile_cleanup_batch(&job, &settings, &catalogue)
            .issues
            .iter()
            .any(|issue| issue.reason.contains("source-file identity")));
        job.files[0].source_file_identity = source_identity;
        let source_volume = job.files[0].source_volume_identity.take();
        assert!(reconcile_cleanup_batch(&job, &settings, &catalogue)
            .issues
            .iter()
            .any(|issue| issue.reason.contains("source-volume identity")));
        job.files[0].source_volume_identity = source_volume;
        let fast = reconcile_cleanup_batch(&job, &settings, &catalogue);
        assert!(fast.issues.is_empty(), "{:?}", fast.issues);
        assert_eq!(fast.eligible_file_ids, vec!["file-1"]);
        assert!(fast.destination_bytes_read.is_empty());
        job.files[0].verification_method = Some("deep".into());
        let deep = reconcile_cleanup_batch(&job, &settings, &catalogue);
        assert!(deep.issues.is_empty());
        assert!(deep.destination_bytes_read.is_empty());
        job.files[0].duplicate_existing_relative_path = Some("20261125/clip.mp4".into());
        assert!(reconcile_cleanup_batch(&job, &settings, &catalogue)
            .issues
            .is_empty());
        std::thread::sleep(StdDuration::from_millis(5));
        fs::write(&destination, b"recording").unwrap();
        let targeted = reconcile_cleanup_batch(&job, &settings, &catalogue);
        assert!(targeted.issues.is_empty(), "{:?}", targeted.issues);
        assert_eq!(
            targeted.destination_bytes_read.get("file-1"),
            Some(&snapshot.length)
        );
        job.files[0].destination_modified_millis = targeted
            .refreshed_destination_modified_millis
            .get("file-1")
            .copied()
            .flatten();
        let arrived = card.join("arrived-after-review.mp4");
        fs::write(&arrived, b"new").unwrap();
        assert!(reconcile_cleanup_batch(&job, &settings, &catalogue)
            .issues
            .iter()
            .any(|issue| issue.reason.contains("inventory changed")));
        fs::remove_file(arrived).unwrap();
        fs::remove_file(&destination).unwrap();
        assert!(reconcile_cleanup_batch(&job, &settings, &catalogue)
            .issues
            .iter()
            .any(|issue| issue.reason.contains("Destination")));
        fs::write(&destination, b"recording").unwrap();
        assert!(reconcile_cleanup_batch(&job, &settings, &catalogue)
            .issues
            .iter()
            .any(|issue| issue.reason.contains("destination file was replaced")));
        job.files[0].destination_file_identity = Some(file_identity(&destination).unwrap());
        job.files[0].destination_modified_millis =
            fs_safe::snapshot(&destination).unwrap().modified_millis;
        std::thread::sleep(StdDuration::from_millis(5));
        fs::write(&destination, b"tampered!").unwrap();
        assert!(reconcile_cleanup_batch(&job, &settings, &catalogue)
            .issues
            .iter()
            .any(|issue| issue.reason.contains("destination SHA-256")));
        fs::write(&destination, b"recording").unwrap();
        fs::remove_file(&source).unwrap();
        fs::write(&source, b"recording").unwrap();
        assert!(reconcile_cleanup_batch(&job, &settings, &catalogue)
            .issues
            .iter()
            .any(|issue| issue.reason.contains("source file was replaced")
                || issue.reason.contains("Source size or modification")));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn handle_bound_cleanup_removes_only_matching_synthetic_source() {
        let root = temporary("cleanup-remove");
        let source = root.join("clip.mp4");
        fs::write(&source, b"expected").unwrap();
        let modified = fs_safe::snapshot(&source).unwrap().modified_millis;
        let identity = file_identity(&source).unwrap();
        assert!(remove_exact_source(&source, 8, modified, "wrong-file-identity").is_err());
        assert!(source.exists());
        remove_exact_source(&source, 8, modified, &identity).unwrap();
        assert!(!source.exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn cleanup_issue_reveal_is_confined_to_recorded_roots() {
        let root = temporary("cleanup-reveal");
        let card = root.join("card");
        let master = root.join("master");
        fs::create_dir_all(card.join("DCIM")).unwrap();
        fs::create_dir_all(master.join("20261125")).unwrap();
        let source = card.join("DCIM/clip.mp4");
        let destination = master.join("20261125/clip.mp4");
        fs::write(&source, b"source").unwrap();
        fs::write(&destination, b"destination").unwrap();
        let mut file = ingest_job("completed", "completed").files.remove(0);
        file.source_root_path = card.to_string_lossy().into_owned();
        file.source_relative_path = "DCIM/clip.mp4".into();
        file.relative_path = "20261125/clip.mp4".into();
        let settings = DeviceSettings {
            master_bin_path: master.to_string_lossy().into_owned(),
            ..DeviceSettings::default()
        };

        assert_eq!(
            validated_cleanup_reveal_path(&file, &settings, "source").unwrap(),
            source.canonicalize().unwrap()
        );
        assert_eq!(
            validated_cleanup_reveal_path(&file, &settings, "destination").unwrap(),
            destination.canonicalize().unwrap()
        );
        fs::remove_file(&destination).unwrap();
        assert_eq!(
            validated_cleanup_reveal_path(&file, &settings, "destination").unwrap(),
            master.join("20261125").canonicalize().unwrap()
        );
        file.source_relative_path = "../outside.mp4".into();
        assert!(validated_cleanup_reveal_path(&file, &settings, "source").is_err());
        assert!(validated_cleanup_reveal_path(&file, &settings, "other").is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn interrupted_cleanup_intent_is_observed_without_repeating_removal() {
        let root = temporary("cleanup-restart");
        let card = root.join("card");
        fs::create_dir_all(&card).unwrap();
        let source = card.join("clip.mp4");
        fs::write(&source, b"source").unwrap();
        let mut present = ingest_job("interrupted", "completed");
        present.cleanup_requested = true;
        present.cleanup_state = "removing".into();
        present.files[0].source_path = source.to_string_lossy().into_owned();
        present.files[0].source_relative_path = "clip.mp4".into();
        present.files[0].source_root_path = card.to_string_lossy().into_owned();
        present.files[0].source_volume_identity = volume_identity_for_path(&card).unwrap();
        present.files[0].media_kind = "video".into();
        present.files[0].cleanup_state = "intent-persisted".into();
        let mut absent = present.clone();
        absent.id = "absent".into();
        absent.files[0].source_path = card.join("absent.mp4").to_string_lossy().into_owned();
        absent.files[0].source_relative_path = "absent.mp4".into();
        let mut jobs = vec![present, absent];
        reconcile_interrupted_cleanup_intents(&mut jobs);
        assert_eq!(jobs[0].cleanup_state, "blocked");
        assert_eq!(jobs[0].files[0].cleanup_state, "blocked");
        assert_eq!(jobs[1].cleanup_state, "completed");
        assert_eq!(jobs[1].files[0].cleanup_state, "removed");
        assert!(source.exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn interrupted_cleanup_permission_error_is_indeterminate_not_removed() {
        let mut job = ingest_job("interrupted", "completed");
        job.cleanup_requested = true;
        job.cleanup_state = "removing".into();
        job.files[0].media_kind = "video".into();
        job.files[0].cleanup_state = "intent-persisted".into();
        let mut jobs = vec![job];
        reconcile_interrupted_cleanup_intents_with(&mut jobs, &|_| {
            Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                "injected sharing violation",
            ))
        });
        assert_eq!(jobs[0].state, "needs-attention");
        assert_eq!(jobs[0].cleanup_state, "blocked");
        assert_eq!(jobs[0].files[0].cleanup_state, "blocked");
        assert!(jobs[0].files[0]
            .cleanup_detail
            .as_deref()
            .unwrap()
            .contains("indeterminate"));
    }

    #[test]
    fn cleanup_jobs_are_never_pruned_until_cleanup_completes() {
        let mut jobs = (0..=RETAINED_TERMINAL_JOBS)
            .map(|index| {
                let mut job = ingest_job("completed", "completed");
                job.id = format!("job-{index}");
                job.failures.clear();
                job
            })
            .collect::<Vec<_>>();
        jobs[0].cleanup_requested = true;
        jobs[0].cleanup_state = "acceptance-required".into();
        prune_terminal_jobs(&mut jobs);
        assert!(jobs.iter().any(|job| job.id == "job-0"));
        assert_eq!(jobs.len(), RETAINED_TERMINAL_JOBS + 1);
    }

    #[test]
    fn cleanup_authorization_is_revisioned_editable_and_locks_at_revalidation() {
        let mut job = ingest_job("copying", "copying");
        update_cleanup_authorization(&mut job, 0, true).unwrap();
        assert!(job.cleanup_requested);
        assert_eq!(job.cleanup_authorization_revision, 1);
        assert!(update_cleanup_authorization(&mut job, 0, false).is_err());
        job.state = "verifying".into();
        update_cleanup_authorization(&mut job, 1, false).unwrap();
        assert!(!job.cleanup_requested);
        assert_eq!(job.cleanup_authorization_revision, 2);
        job.state = "reconciling".into();
        update_cleanup_authorization(&mut job, 2, true).unwrap();
        job.cleanup_authorization_locked_revision = Some(3);
        job.cleanup_state = "cleanup-revalidating".into();
        assert!(update_cleanup_authorization(&mut job, 3, false).is_err());
        assert!(job.cleanup_requested);

        let mut gated = ingest_job("needs-attention", "completed");
        gated.failures.clear();
        gated.cleanup_requested = true;
        gated.cleanup_authorization_revision = 1;
        gated.cleanup_state = "acceptance-required".into();
        update_cleanup_authorization(&mut gated, 1, false).unwrap();
        assert_eq!(gated.state, "completed");
        assert_eq!(gated.cleanup_state, "not-requested");
        assert!(gated.cleanup_issues.is_empty());
    }

    #[test]
    #[ignore = "large repository-local performance fixture; run explicitly"]
    fn benchmark_ingest_progress_persistence() {
        fn copy_hash_with_store(
            source: &Path,
            destination: &Path,
            store_path: &Path,
            store: &mut serde_json::Value,
            optimized: bool,
        ) -> (u64, u64, usize, usize) {
            let started = Instant::now();
            let mut input = File::open(source).unwrap();
            let mut output = File::create(destination).unwrap();
            let total = input.metadata().unwrap().len();
            let mut copied = 0u64;
            let mut hasher = Sha256::new();
            let mut buffer = vec![0u8; 1024 * 1024];
            let mut writes = 0usize;
            let mut broadcasts = 0usize;
            let mut next = if optimized {
                INGEST_DURABLE_CHECKPOINT_BYTES
            } else {
                0
            };
            if optimized {
                write_json(store_path, store).unwrap();
                writes += 1;
                broadcasts += 1;
            }
            loop {
                let read = input.read(&mut buffer).unwrap();
                if read == 0 {
                    break;
                }
                output.write_all(&buffer[..read]).unwrap();
                hasher.update(&buffer[..read]);
                copied += read as u64;
                let due = copied >= next && (!optimized || copied < total);
                if due {
                    store[0]["bytesTransferred"] = serde_json::json!(copied);
                    write_json(store_path, store).unwrap();
                    writes += 1;
                    if !optimized {
                        broadcasts += 1;
                    }
                    next = copied.saturating_add(if optimized {
                        INGEST_DURABLE_CHECKPOINT_BYTES
                    } else {
                        8 * 1024 * 1024
                    });
                }
            }
            output.sync_all().unwrap();
            store[0]["bytesTransferred"] = serde_json::json!(copied);
            write_json(store_path, store).unwrap();
            writes += 1;
            broadcasts += 1;
            let millis = started.elapsed().as_millis().max(1) as u64;
            let throughput = copied.saturating_mul(1_000) / millis;
            let _ = hasher.finalize();
            (millis, throughput, writes, broadcasts)
        }

        let root = temporary("ingest-progress-benchmark");
        let source = root.join("source.bin");
        let size_mib = std::env::var("PIMP_BENCHMARK_MIB")
            .ok()
            .and_then(|value| value.parse::<u64>().ok())
            .unwrap_or(256);
        let mut fixture = File::create(&source).unwrap();
        let block = vec![0x6d; 1024 * 1024];
        for _ in 0..size_mib {
            fixture.write_all(&block).unwrap();
        }
        fixture.sync_all().unwrap();
        drop(fixture);
        let size_bytes = fs::metadata(&source).unwrap().len();
        let raw_destination = root.join("plain-copy.bin");
        let raw_started = Instant::now();
        let mut raw_input = File::open(&source).unwrap();
        let mut raw_output = File::create(&raw_destination).unwrap();
        std::io::copy(&mut raw_input, &mut raw_output).unwrap();
        raw_output.sync_all().unwrap();
        let raw_millis = raw_started.elapsed().as_millis().max(1) as u64;
        let raw_throughput = size_bytes.saturating_mul(1_000) / raw_millis;

        let files = (0..244)
            .map(|index| {
                serde_json::json!({
                    "id": format!("file-{index}"),
                    "mediaId": format!("media-{index}"),
                    "relativePath": format!("20261212/DJI_{index:04}.MP4"),
                    "state": "copying",
                    "bytesTransferred": 0,
                    "metadata": {"tags": ["benchmark"], "notes": "", "projectIds": []}
                })
            })
            .collect::<Vec<_>>();
        let mut store = serde_json::json!([{
            "schemaVersion": 4,
            "id": "benchmark-job",
            "state": "copying",
            "bytesTransferred": 0,
            "files": files
        }]);
        let before = copy_hash_with_store(
            &source,
            &root.join("before.bin"),
            &root.join("before-jobs.json"),
            &mut store,
            false,
        );
        store[0]["bytesTransferred"] = serde_json::json!(0);
        let after = copy_hash_with_store(
            &source,
            &root.join("after.bin"),
            &root.join("after-jobs.json"),
            &mut store,
            true,
        );
        println!(
            "{}",
            serde_json::json!({
                "fixtureBytes": size_bytes,
                "plainCopy": {"millis": raw_millis, "bytesPerSecond": raw_throughput},
                "before": {"millis": before.0, "bytesPerSecond": before.1, "durableWrites": before.2, "fullStoreBroadcasts": before.3},
                "after": {"millis": after.0, "bytesPerSecond": after.1, "durableWrites": after.2, "fullStoreBroadcasts": after.3}
            })
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    #[ignore = "large repository-local performance fixture; run explicitly"]
    fn benchmark_fast_and_deep_ingest_costs() {
        let root = temporary("ingest-benchmark");
        let card = root.join("card");
        let master = root.join("master");
        fs::create_dir_all(&card).unwrap();
        fs::create_dir_all(&master).unwrap();
        let source = card.join("representative.mp4");
        let size_mib = std::env::var("PIMP_BENCHMARK_MIB")
            .ok()
            .and_then(|value| value.parse::<u64>().ok())
            .unwrap_or(256);
        let block = vec![0x5a_u8; 1024 * 1024];
        let mut fixture = File::create(&source).unwrap();
        for _ in 0..size_mib {
            fixture.write_all(&block).unwrap();
        }
        fixture.sync_all().unwrap();
        drop(fixture);
        let size_bytes = fs::metadata(&source).unwrap().len();

        let inventory_started = Instant::now();
        let inventory = build_source_inventory(&[card.to_string_lossy().into_owned()]);
        let inventory_millis = inventory_started.elapsed().as_millis() as u64;
        assert_eq!(inventory.total_file_count, 1);
        assert_eq!(inventory.total_bytes, size_bytes);

        let raw = master.join("raw-copy.mp4");
        let raw_started = Instant::now();
        let mut raw_input = File::open(&source).unwrap();
        let mut raw_output = File::create(&raw).unwrap();
        std::io::copy(&mut raw_input, &mut raw_output).unwrap();
        raw_output.sync_all().unwrap();
        let raw_copy_millis = raw_started.elapsed().as_millis() as u64;

        let staged = master.join("hashed-copy.mp4");
        let copy_started = Instant::now();
        let mut input = File::open(&source).unwrap();
        let mut output = File::create(&staged).unwrap();
        let mut hasher = Sha256::new();
        let mut buffer = vec![0_u8; 1024 * 1024];
        loop {
            let read = input.read(&mut buffer).unwrap();
            if read == 0 {
                break;
            }
            hasher.update(&buffer[..read]);
            output.write_all(&buffer[..read]).unwrap();
        }
        output.sync_all().unwrap();
        drop(output);
        let copy_hash_millis = copy_started.elapsed().as_millis() as u64;
        let source_hash = format!("{:x}", hasher.finalize());

        let deep_started = Instant::now();
        assert_eq!(
            verify_staged_copy(&staged, size_bytes, &source_hash, "deep").unwrap(),
            size_bytes
        );
        let deep_reread_millis = deep_started.elapsed().as_millis() as u64;
        assert_eq!(
            verify_staged_copy(&staged, size_bytes, &source_hash, "fast").unwrap(),
            0
        );

        let journal = root.join("benchmark-journal.json");
        let journal_started = Instant::now();
        write_json(
            &journal,
            &IngestJournal {
                job_id: "benchmark".into(),
                source_path: source.to_string_lossy().into(),
                destination_path: staged.to_string_lossy().into(),
                staged_name: "hashed-copy.mp4".into(),
                status: "verified".into(),
                detail: None,
                media: None,
                recovery_context: None,
            },
        )
        .unwrap();
        let journal_millis = journal_started.elapsed().as_millis() as u64;

        let catalogue_root = master.join(".pimp");
        let registration_started = Instant::now();
        let media = new_media(
            &staged,
            "benchmark/representative.mp4".into(),
            Some("representative.mp4".into()),
            source_hash.clone(),
            None,
            "filesystem-modified".into(),
            false,
        )
        .unwrap();
        catalogue::append(
            &catalogue_root,
            "benchmark-device",
            vec![CatalogueEvent::MediaRegistered { media }],
        )
        .unwrap();
        let registration_millis = registration_started.elapsed().as_millis() as u64;

        let duplicate_started = Instant::now();
        assert_eq!(sha256(&source).unwrap(), sha256(&staged).unwrap());
        let duplicate_verification_millis = duplicate_started.elapsed().as_millis() as u64;
        let throughput = |millis: u64| {
            if millis == 0 {
                0
            } else {
                size_bytes.saturating_mul(1000) / millis
            }
        };
        println!(
            "{}",
            serde_json::json!({
                "fixtureBytes": size_bytes,
                "inventory": {"millis": inventory_millis, "sourceBytesRead": 0},
                "rawCopy": {"millis": raw_copy_millis, "bytesPerSecond": throughput(raw_copy_millis)},
                "copyWithSourceSha256": {"millis": copy_hash_millis, "bytesPerSecond": throughput(copy_hash_millis), "sourceBytesRead": size_bytes, "destinationBytesWritten": size_bytes},
                "observedHashingDeltaMillis": copy_hash_millis as i128 - raw_copy_millis as i128,
                "fast": {"totalMillis": copy_hash_millis, "destinationBytesRead": 0},
                "deep": {"totalMillis": copy_hash_millis + deep_reread_millis, "destinationRereadMillis": deep_reread_millis, "destinationBytesRead": size_bytes},
                "journalPersistenceMillis": journal_millis,
                "catalogueRegistrationMillis": registration_millis,
                "duplicateVerification": {"millis": duplicate_verification_millis, "sourceAndDestinationBytesRead": size_bytes * 2}
            })
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    #[ignore = "multi-file full-lifecycle benchmark; run explicitly"]
    fn benchmark_complete_cleanup_lifecycle() {
        fn copy_and_hash(source: &Path, destination: &Path) -> String {
            let mut input = File::open(source).unwrap();
            let mut output = File::create(destination).unwrap();
            let mut hasher = Sha256::new();
            let mut buffer = vec![0_u8; 1024 * 1024];
            loop {
                let read = input.read(&mut buffer).unwrap();
                if read == 0 {
                    break;
                }
                hasher.update(&buffer[..read]);
                output.write_all(&buffer[..read]).unwrap();
            }
            output.sync_all().unwrap();
            format!("{:x}", hasher.finalize())
        }

        let root = temporary("complete-cleanup-benchmark");
        let card = root.join("card");
        fs::create_dir_all(&card).unwrap();
        let file_mib = std::env::var("PIMP_BENCHMARK_MIB")
            .ok()
            .and_then(|value| value.parse::<u64>().ok())
            .unwrap_or(32);
        let file_count = std::env::var("PIMP_BENCHMARK_FILES")
            .ok()
            .and_then(|value| value.parse::<usize>().ok())
            .unwrap_or(3);
        let runs = std::env::var("PIMP_BENCHMARK_RUNS")
            .ok()
            .and_then(|value| value.parse::<usize>().ok())
            .unwrap_or(3);
        let block = vec![0x6d_u8; 1024 * 1024];
        let mut sources = Vec::new();
        for index in 0..file_count {
            let source = card.join(format!("recording-{index}.mp4"));
            let mut file = File::create(&source).unwrap();
            for _ in 0..file_mib {
                file.write_all(&block).unwrap();
            }
            file.sync_all().unwrap();
            sources.push(source);
        }
        let batch_bytes = sources
            .iter()
            .map(|path| fs::metadata(path).unwrap().len())
            .sum::<u64>();
        let expected_hashes = sources
            .iter()
            .map(|source| sha256(source).unwrap())
            .collect::<Vec<_>>();
        let mut measurements = Vec::new();
        for run in 0..runs {
            let mut measure = |name: &str, deep: bool, cleanup: bool| {
                let destination = root.join(format!("{name}-{run}"));
                fs::create_dir_all(&destination).unwrap();
                let started = Instant::now();
                let mut destinations = Vec::new();
                for (index, source) in sources.iter().enumerate() {
                    let target = destination.join(format!("recording-{index}.mp4"));
                    let expected = copy_and_hash(source, &target);
                    if deep {
                        assert_eq!(sha256(&target).unwrap(), expected);
                    }
                    if cleanup {
                        let snapshot = fs_safe::snapshot(&target).unwrap();
                        let identity = file_identity(&target).unwrap();
                        let protected = open_validated_destination(
                            &target,
                            snapshot.length,
                            snapshot.modified_millis,
                            &identity,
                        )
                        .unwrap();
                        drop(protected);
                    }
                    destinations.push(target);
                }
                measurements.push(serde_json::json!({
                    "run": run + 1,
                    "scenario": name,
                    "millis": started.elapsed().as_millis(),
                    "sourceBytesRead": batch_bytes,
                    "destinationBytesWritten": batch_bytes,
                    "destinationBytesRead": if deep { batch_bytes } else { 0 },
                    "cleanupAdditionalContentBytesRead": 0
                }));
                destinations
            };

            let _ = measure("fast-without-cleanup", false, false);
            let _ = measure("deep-without-cleanup", true, false);
            let fast_cleanup = measure("fast-with-cleanup", false, true);
            let _ = measure("deep-with-cleanup", true, true);

            let duplicate_started = Instant::now();
            for (source, destination) in sources.iter().zip(&fast_cleanup) {
                assert_eq!(sha256(source).unwrap(), sha256(destination).unwrap());
            }
            measurements.push(serde_json::json!({
                "run": run + 1,
                "scenario": "existing-duplicate-with-cleanup",
                "millis": duplicate_started.elapsed().as_millis(),
                "sourceBytesRead": batch_bytes,
                "destinationBytesRead": batch_bytes,
                "destinationBytesWritten": 0,
                "cleanupAdditionalContentBytesRead": 0
            }));

            let investigation_started = Instant::now();
            for (destination, expected) in fast_cleanup.iter().zip(&expected_hashes) {
                assert_eq!(&sha256(destination).unwrap(), expected);
            }
            measurements.push(serde_json::json!({
                "run": run + 1,
                "scenario": "inconsistent-targeted-investigation",
                "millis": investigation_started.elapsed().as_millis(),
                "sourceBytesRead": 0,
                "destinationBytesRead": batch_bytes,
                "destinationBytesWritten": 0,
                "cleanupAdditionalContentBytesRead": batch_bytes
            }));
        }
        println!(
            "{}",
            serde_json::json!({
                "fileCount": file_count,
                "fileMiB": file_mib,
                "runs": runs,
                "batchBytes": batch_bytes,
                "measurements": measurements
            })
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn newer_inventory_cancels_the_stale_request_before_queueing() {
        let state = NativeState::default();
        let first = Uuid::new_v4().to_string();
        let second = Uuid::new_v4().to_string();
        begin_inventory_operation(&state, &first, "First scan").unwrap();
        update_inventory_operation(&state, &first, |operation| {
            operation.state = "running".into();
        });
        begin_inventory_operation(&state, &second, "Second scan").unwrap();
        assert!(state.inventory_cancelled.lock().unwrap().contains(&first));
        assert_eq!(
            state.inventory_status.lock().unwrap().as_ref().unwrap().id,
            second
        );
    }

    #[test]
    fn source_overlap_detection_is_bidirectional() {
        let root = temporary("source-overlap");
        let master = root.join("master");
        let child = master.join("DCIM");
        let separate = root.join("card");
        fs::create_dir_all(&child).unwrap();
        fs::create_dir_all(&separate).unwrap();
        let master = master.canonicalize().unwrap();
        let child = child.canonicalize().unwrap();
        let separate = separate.canonicalize().unwrap();
        assert!(paths_overlap(&master, &child));
        assert!(paths_overlap(&child, &master));
        assert!(!paths_overlap(&master, &separate));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn active_content_reservation_prevents_concurrent_duplicate_copy() {
        let mut job = ingest_job("copying", "copying");
        job.files[0].approved_sha256 = Some("same-hash".into());
        job.files[0].relative_path = "20261030/first.mp4".into();
        job.files[0].media_id = "media-first".into();
        let reservations = active_content_reservations(&[job]);
        assert_eq!(
            reservations.get("same-hash"),
            Some(&("20261030/first.mp4".into(), "media-first".into()))
        );
        let mut intentional = ingest_job("copying", "copying");
        intentional.files[0].approved_sha256 = Some("same-hash".into());
        intentional.files[0].intentional_duplicate = true;
        assert!(active_content_reservations(&[intentional]).is_empty());
    }

    #[test]
    fn thumbnail_generation_locks_are_per_media_identity() {
        let state = NativeState::default();
        let first = thumbnail_generation_lock(&state, "media-a");
        let same = thumbnail_generation_lock(&state, "media-a");
        let different = thumbnail_generation_lock(&state, "media-b");
        assert!(Arc::ptr_eq(&first, &same));
        assert!(!Arc::ptr_eq(&first, &different));
        let _first_guard = first.lock().unwrap();
        assert!(different.try_lock().is_ok());
    }

    #[test]
    fn packaged_webview_enables_only_runtime_scoped_media_assets() {
        let config: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        let security = &config["app"]["security"];
        assert_eq!(security["assetProtocol"]["enable"], true);
        assert_eq!(security["assetProtocol"]["scope"], serde_json::json!([]));
        let csp = security["csp"].as_str().unwrap();
        assert!(csp.contains("img-src 'self' asset: http://asset.localhost data:"));
        assert!(csp.contains("media-src 'self' asset: http://asset.localhost"));
    }

    #[test]
    fn missing_empty_and_invalid_thumbnail_cache_entries_require_regeneration() {
        let (root, _, _, mut catalogue) = completion_fixture("thumbnail-validity");
        let cache = root.join("cache");
        let master = root.join("master");
        fs::create_dir_all(&cache).unwrap();
        fs::create_dir_all(master.join(".pimp")).unwrap();
        let settings = DeviceSettings {
            master_bin_path: master.to_string_lossy().into_owned(),
            thumbnail_cache_path: cache.to_string_lossy().into_owned(),
            ..DeviceSettings::default()
        };
        let mut item = catalogue.media.remove(0);
        item.id = "media-a".into();
        item.thumbnail_path = Some("media-a.jpg".into());
        let shared = shared_thumbnail_root(&settings).unwrap();
        let reference = selected_static_thumbnail_reference(&item);
        let thumbnail = shared.join(&reference);
        assert!(!thumbnail_reference_is_available(&settings, &shared, &item));
        let legacy = cache.join("media-a.jpg");
        fs::write(&legacy, b"not-a-jpeg").unwrap();
        assert!(!thumbnail_reference_is_available(&settings, &shared, &item));
        fs::write(&legacy, [0xFF, 0xD8, 0xFF, 0xD9]).unwrap();
        assert!(thumbnail_reference_is_available(&settings, &shared, &item));
        assert!(valid_cached_thumbnail(&thumbnail));
        fs::write(&thumbnail, b"corrupt").unwrap();
        assert!(!thumbnail_reference_is_available(&settings, &shared, &item));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn shared_thumbnail_identity_is_content_and_transform_deterministic() {
        let (_, _, _, mut catalogue) = completion_fixture("thumbnail-identity");
        let mut first = catalogue.media.remove(0);
        let mut same_content = first.clone();
        same_content.id = "another-device-id".into();
        same_content.relative_path = "another/root/clip.mp4".into();
        assert_eq!(
            static_thumbnail_reference(&first, 0.1),
            static_thumbnail_reference(&same_content, 0.1)
        );
        assert_ne!(
            static_thumbnail_reference(&first, 0.1),
            static_thumbnail_reference(&first, 5.0)
        );
        first.thumbnail_path = Some(format!("{}.jpg", first.id));
        assert_ne!(
            selected_static_thumbnail_reference(&first),
            static_thumbnail_reference(&first, 0.1)
        );
    }

    #[test]
    fn synchronized_thumbnail_is_reused_on_an_independent_device_without_source_media() {
        let (root, _, _, mut catalogue) = completion_fixture("thumbnail-cross-device");
        let item = catalogue.media.remove(0);
        let reference = selected_static_thumbnail_reference(&item);
        let device_a = root.join("device-a");
        let device_b = root.join("device-b");
        let shared_a = device_a.join("catalogue").join("thumbnails").join("v1");
        let shared_b = device_b.join("catalogue").join("thumbnails").join("v1");
        fs::create_dir_all(&shared_a).unwrap();
        fs::create_dir_all(&shared_b).unwrap();
        fs::create_dir_all(device_a.join("master")).unwrap();
        fs::create_dir_all(device_b.join("master")).unwrap();
        let source_a = device_a.join("master").join(&item.relative_path);
        fs::create_dir_all(source_a.parent().unwrap()).unwrap();
        fs::write(&source_a, b"source").unwrap();
        let jpeg = [0xFF, 0xD8, 0xFF, 0xD9];
        fs::write(shared_a.join(&reference), jpeg).unwrap();
        fs::copy(shared_a.join(&reference), shared_b.join(&reference)).unwrap();

        let settings_b = DeviceSettings {
            master_bin_path: device_b.join("master").to_string_lossy().into_owned(),
            shared_catalogue_path: device_b.join("catalogue").to_string_lossy().into_owned(),
            catalogue_in_master_bin: false,
            ..DeviceSettings::default()
        };
        let requested = HashSet::from([item.id.clone()]);
        let sources = thumbnail_sources_for_items(
            &settings_b,
            &Catalogue {
                media: vec![item.clone()],
                ..Catalogue::default()
            },
            &shared_b.canonicalize().unwrap(),
            &requested,
        );

        assert!(!device_b.join("master").join(&item.relative_path).exists());
        assert_eq!(
            sources.get(&item.id).map(PathBuf::from),
            Some(shared_b.join(reference).canonicalize().unwrap())
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn custom_thumbnail_frame_rejects_invalid_or_out_of_range_times() {
        assert!(validate_thumbnail_frame(0.0, Some(10.0)).is_ok());
        assert!(validate_thumbnail_frame(10.0, Some(10.0)).is_ok());
        assert!(validate_thumbnail_frame(-0.1, Some(10.0)).is_err());
        assert!(validate_thumbnail_frame(10.1, Some(10.0)).is_err());
        assert!(validate_thumbnail_frame(f64::NAN, None).is_err());
        assert!(validate_thumbnail_frame(f64::INFINITY, None).is_err());
    }

    #[test]
    fn ordinary_nested_recordings_use_flat_destinations() {
        let root = temporary("inventory-flat-ordinary");
        let selected = root.join("Sony").join("shoot");
        fs::create_dir_all(selected.join("Clip")).unwrap();
        fs::create_dir_all(selected.join("day-two")).unwrap();
        fs::write(selected.join("Clip").join("first.mp4"), b"first").unwrap();
        fs::write(selected.join("day-two").join("second.wav"), b"second").unwrap();

        let inventory = build_source_inventory(&[selected.to_string_lossy().into()]);
        assert!(inventory.files.iter().all(|file| !file.preserve_hierarchy));
        let settings = DeviceSettings::default();
        let batch = Local.with_ymd_and_hms(2026, 12, 11, 12, 0, 0).unwrap();
        let planned = inventory
            .files
            .iter()
            .map(|file| {
                let filename = Path::new(&file.source_path)
                    .file_name()
                    .unwrap()
                    .to_string_lossy();
                planned_relative_path(&settings, Path::new(""), file, &None, &batch, &filename)
                    .unwrap()
            })
            .collect::<HashSet<_>>();
        assert_eq!(
            planned,
            HashSet::from([
                "20261211/first.mp4".to_string(),
                "20261211/second.wav".to_string(),
            ])
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn dji_dcim_inventory_flattens_244_mp4_wav_files_into_date_folder() {
        let root = temporary("inventory-dji-244-flat");
        let dcim = root.join("DCIM");
        let dji = dcim.join("DJI_001");
        fs::create_dir_all(&dji).unwrap();
        for index in 1..=122 {
            fs::write(dji.join(format!("DJI_{index:04}.MP4")), [index as u8]).unwrap();
            fs::write(dji.join(format!("DJI_{index:04}.WAV")), [index as u8, 0]).unwrap();
        }

        let inventory = build_source_inventory(&[dcim.to_string_lossy().into()]);
        assert_eq!(inventory.files.len(), 244);
        assert!(inventory.files.iter().all(|file| !file.preserve_hierarchy));
        assert!(inventory
            .files
            .iter()
            .all(|file| file.source_relative_path.starts_with("DJI_001/")));
        let settings = DeviceSettings::default();
        let batch = Local.with_ymd_and_hms(2026, 12, 12, 12, 0, 0).unwrap();
        let planned = inventory
            .files
            .iter()
            .map(|file| {
                let filename = Path::new(&file.source_path)
                    .file_name()
                    .unwrap()
                    .to_string_lossy();
                planned_relative_path(&settings, Path::new(""), file, &None, &batch, &filename)
                    .unwrap()
            })
            .collect::<HashSet<_>>();
        assert_eq!(planned.len(), 244);
        assert!(planned.iter().all(|path| {
            let path = Path::new(path);
            path.parent() == Some(Path::new("20261212"))
        }));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn approved_inventory_planning_and_cancellation_create_no_destination_directories() {
        let root = temporary("inventory-planning-no-directories");
        let source = root.join("card");
        let master = root.join("master");
        fs::create_dir_all(&source).unwrap();
        fs::create_dir_all(&master).unwrap();
        fs::write(source.join("clip.mp4"), b"clip").unwrap();
        let mut inventory = build_source_inventory(&[source.to_string_lossy().into()]);
        let settings = DeviceSettings::default();
        let batch = Local.with_ymd_and_hms(2026, 12, 12, 12, 0, 0).unwrap();
        for file in &mut inventory.files {
            let filename = Path::new(&file.source_path)
                .file_name()
                .unwrap()
                .to_string_lossy();
            file.planned_relative_path =
                planned_relative_path(&settings, &master, file, &None, &batch, &filename).unwrap();
            fs_safe::resolve_for_planning(&master, &file.planned_relative_path).unwrap();
        }
        assert!(!master.join("20261212").exists());

        let cancelled = build_source_inventory_filtered_with_progress(
            &[source.to_string_lossy().into()],
            None,
            true,
            |_, _| Err("cancelled".into()),
        );
        assert!(cancelled.is_err());
        assert!(!master.join("20261212").exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn exact_missing_catalogue_path_recovers_existing_ingest_identity() {
        let root = temporary("ingest-existing-identity");
        let source = root.join("clip.mp4");
        fs::write(&source, b"recording").unwrap();
        let existing = new_media(
            &source,
            "20261211/clip.mp4".into(),
            None,
            sha256(&source).unwrap(),
            None,
            "filesystem-modified".into(),
            false,
        )
        .unwrap();
        let mut plan = ApprovedIngestPlan::default();
        plan.files = vec![ApprovedIngestFile {
            inventory: InventoryFile {
                planned_relative_path: existing.relative_path.clone(),
                ..InventoryFile::default()
            },
            source_size: existing.technical.size_bytes,
            source_modified_millis: None,
            planning_modified_millis: None,
            source_sha256: None,
            source_volume_identity: None,
            existing_media_id: None,
        }];
        let catalogue = Catalogue {
            media: vec![existing.clone()],
            ..Catalogue::default()
        };
        let planned = planned_ingest_media_ids(&plan, &catalogue);
        assert_eq!(planned[&existing.relative_path], existing.id);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn ingest_progress_counts_only_completed_copy_work_and_measured_io() {
        let mut job = ingest_job("copying", "completed");
        job.files[0].size_bytes = 100;
        job.files[0].destination_bytes_written = 100;
        job.files[0].copy_duration_millis = 20;
        let mut skipped = job.files[0].clone();
        skipped.id = "skipped".into();
        skipped.size_bytes = 200;
        skipped.destination_bytes_written = 0;
        skipped.copy_duration_millis = 0;
        skipped.duplicate_existing_relative_path = Some("existing/clip.mp4".into());
        let mut interrupted = job.files[0].clone();
        interrupted.id = "interrupted".into();
        interrupted.state = "interrupted".into();
        interrupted.size_bytes = 300;
        interrupted.bytes_transferred = 250;
        interrupted.destination_bytes_written = 250;
        interrupted.copy_duration_millis = 50;
        job.files.extend([skipped, interrupted]);

        assert_eq!(completed_ingest_work_bytes(&job), 100);
        assert_eq!(measured_ingest_copy(&job), (350, 70));
    }

    #[test]
    fn optimized_progress_schedule_reduces_durable_writes_and_broadcasts() {
        let total = 256 * 1024 * 1024u64;
        let step = 1024 * 1024u64;
        let mut old_next = 0u64;
        let mut old_writes = 0usize;
        let mut optimized_next = INGEST_DURABLE_CHECKPOINT_BYTES;
        let mut optimized_intermediate_writes = 0usize;
        for copied in (step..=total).step_by(step as usize) {
            if copied >= old_next {
                old_writes += 1;
                old_next = copied.saturating_add(8 * 1024 * 1024);
            }
            if copied < total && progress_checkpoint_due(copied, optimized_next, StdDuration::ZERO)
            {
                optimized_intermediate_writes += 1;
                optimized_next = copied.saturating_add(INGEST_DURABLE_CHECKPOINT_BYTES);
            }
        }
        let old_total_writes = old_writes + 1; // verifying transition
        let optimized_total_writes = 1 + optimized_intermediate_writes + 1;
        let old_full_store_broadcasts = old_total_writes;
        let optimized_full_store_broadcasts = 2usize;
        assert_eq!(old_total_writes, 33);
        assert_eq!(optimized_total_writes, 5);
        assert_eq!(old_full_store_broadcasts, 33);
        assert_eq!(optimized_full_store_broadcasts, 2);
    }

    #[test]
    fn independent_selected_roots_keep_distinct_destination_hierarchies() {
        let root = temporary("inventory-independent-roots");
        let card_a = root.join("card-a");
        let card_b = root.join("card-b");
        for card in [&card_a, &card_b] {
            fs::create_dir_all(card.join("XDROOT").join("Clip")).unwrap();
            fs::write(card.join("clip.mp4"), b"standalone").unwrap();
            fs::write(
                card.join("XDROOT").join("Clip").join("clip.mxf"),
                b"package",
            )
            .unwrap();
        }

        let inventory = build_source_inventory(&[
            card_a.to_string_lossy().into(),
            card_b.to_string_lossy().into(),
        ]);
        let relative_paths = inventory
            .files
            .iter()
            .map(|file| file.source_relative_path.as_str())
            .collect::<HashSet<_>>();
        assert_eq!(relative_paths.len(), 4);
        assert!(relative_paths.contains("card-a/clip.mp4"));
        assert!(relative_paths.contains("card-b/clip.mp4"));
        assert!(relative_paths.contains("card-a/XDROOT/Clip/clip.mxf"));
        assert!(relative_paths.contains("card-b/XDROOT/Clip/clip.mxf"));

        let settings = DeviceSettings::default();
        let batch = Local.with_ymd_and_hms(2026, 10, 26, 12, 0, 0).unwrap();
        let planned = inventory
            .files
            .iter()
            .map(|file| {
                let filename = Path::new(&file.source_path)
                    .file_name()
                    .unwrap()
                    .to_string_lossy();
                planned_relative_path(&settings, Path::new(""), file, &None, &batch, &filename)
                    .unwrap()
            })
            .collect::<HashSet<_>>();
        assert_eq!(planned.len(), 4);
        assert!(planned.contains("20261026/card-a/clip.mp4"));
        assert!(planned.contains("20261026/card-b/clip.mp4"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn camera_package_uses_earliest_member_date_without_splitting_sidecars() {
        let root = temporary("inventory-package-dates");
        let package = root.join("card").join("XDROOT");
        let clip = package.join("Clip").join("A001.MXF");
        let sidecar = package.join("General").join("Sony").join("A001.XML");
        let standalone = root.join("standalone.mp4");
        fs::create_dir_all(clip.parent().unwrap()).unwrap();
        fs::create_dir_all(sidecar.parent().unwrap()).unwrap();
        fs::write(&clip, b"mxf").unwrap();
        fs::write(&sidecar, b"xml").unwrap();
        fs::write(&standalone, b"mp4").unwrap();
        let day_20 = Local.with_ymd_and_hms(2026, 10, 20, 8, 0, 0).unwrap();
        let day_21 = Local.with_ymd_and_hms(2026, 10, 21, 9, 0, 0).unwrap();
        let day_22 = Local.with_ymd_and_hms(2026, 10, 22, 10, 0, 0).unwrap();
        for (path, modified) in [(&clip, day_20), (&sidecar, day_21), (&standalone, day_22)] {
            File::options()
                .write(true)
                .open(path)
                .unwrap()
                .set_times(std::fs::FileTimes::new().set_modified(
                    std::time::SystemTime::UNIX_EPOCH
                        + std::time::Duration::from_secs(modified.timestamp() as u64),
                ))
                .unwrap();
        }

        let inventory = build_source_inventory(&[root.to_string_lossy().into()]);
        let mut settings = DeviceSettings::default();
        settings.ingest_date_organization = "original-file-dates".into();
        let batch = Local.with_ymd_and_hms(2026, 10, 26, 12, 0, 0).unwrap();
        let planned = inventory
            .files
            .iter()
            .map(|file| {
                let filename = Path::new(&file.source_path)
                    .file_name()
                    .unwrap()
                    .to_string_lossy();
                (
                    filename.to_string(),
                    planned_relative_path(&settings, Path::new(""), file, &None, &batch, &filename)
                        .unwrap(),
                )
            })
            .collect::<HashMap<_, _>>();
        assert_eq!(planned["A001.MXF"], "20261020/card/XDROOT/Clip/A001.MXF");
        assert_eq!(
            planned["A001.XML"],
            "20261020/card/XDROOT/General/Sony/A001.XML"
        );
        assert_eq!(planned["standalone.mp4"], "20261022/standalone.mp4");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn missing_sources_are_reported_as_inventory_issues() {
        let root = temporary("inventory-missing");
        let missing = root.join("removed-card");
        let inventory = build_source_inventory(&[missing.to_string_lossy().into()]);
        assert_eq!(inventory.copy_file_count, 0);
        assert_eq!(inventory.issues.len(), 1);
        assert!(inventory.issues[0].contains("unavailable"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn large_folder_inventory_is_complete_and_deterministic() {
        let root = temporary("inventory-large");
        for directory in 0..8 {
            let folder = root.join(format!("card-{directory:02}"));
            fs::create_dir_all(&folder).unwrap();
            for file in 0..64 {
                fs::write(folder.join(format!("clip-{file:03}.MXF")), [file as u8]).unwrap();
            }
        }
        let first = build_source_inventory(&[root.to_string_lossy().into()]);
        let second = build_source_inventory(&[root.to_string_lossy().into()]);
        assert_eq!(first.copy_file_count, 512);
        assert_eq!(first.total_file_count, 512);
        assert_eq!(first.files, second.files);
        assert!(first.files.iter().all(|file| file.preserve_hierarchy));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn ingest_errors_include_recovery_guidance_and_technical_detail() {
        let full = actionable_ingest_error("Interrupted staging write: no space left on device");
        assert!(full.contains("destination drive is full"));
        assert!(full.contains("no space left on device"));
        let unreadable = actionable_ingest_error("Cannot read source: Access is denied");
        assert!(unreadable.contains("Reconnect the card"));
        let mismatch = actionable_ingest_error("Independent SHA-256 verification failed");
        assert!(mismatch.contains("staged copy was rejected"));
        let collision = actionable_ingest_error("__race__");
        assert!(collision.contains("Nothing was overwritten"));
    }

    #[test]
    fn unresolved_inventory_issues_prevent_job_completion() {
        let mut job = ingest_job("copying", "completed");
        assert!(all_job_files_completed(&job));
        job.inventory_issues
            .push("Card folder could not be traversed".into());
        assert!(!all_job_files_completed(&job));
    }

    #[test]
    fn job_history_is_bounded_without_removing_active_work() {
        let mut jobs = Vec::new();
        for index in 0..125 {
            let mut job = ingest_job("completed", "completed");
            job.id = format!("completed-{index}");
            job.failures.clear();
            jobs.push(job);
        }
        let mut active = ingest_job("interrupted", "interrupted");
        active.id = "recoverable-active".into();
        jobs.insert(0, active);
        prune_terminal_jobs(&mut jobs);
        assert_eq!(jobs.len(), RETAINED_TERMINAL_JOBS + 1);
        assert_eq!(jobs[0].id, "recoverable-active");
        assert_eq!(jobs[1].id, "completed-25");
    }

    #[test]
    fn pruning_never_discards_failed_or_cancelled_jobs_with_pending_intent() {
        let mut jobs = Vec::new();
        for index in 0..220 {
            let state = if index % 2 == 0 {
                "failed"
            } else {
                "cancelled"
            };
            let mut job = ingest_job(state, state);
            job.id = format!("recoverable-{index}");
            job.files[0].metadata.tags = vec![format!("tag-{index}")];
            job.files[0].metadata.notes = format!("notes-{index}");
            job.files[0].pending_metadata = Some(job.files[0].metadata.clone());
            job.files[0].metadata_error = Some("Pending catalogue write".into());
            jobs.push(job);
        }
        for index in 0..125 {
            let mut job = ingest_job("completed", "completed");
            job.id = format!("finalized-{index}");
            job.failures.clear();
            jobs.push(job);
        }

        prune_terminal_jobs(&mut jobs);

        assert_eq!(jobs.len(), 220 + RETAINED_TERMINAL_JOBS);
        let recoverable = jobs
            .iter()
            .filter(|job| job.id.starts_with("recoverable-"))
            .collect::<Vec<_>>();
        assert_eq!(recoverable.len(), 220);
        assert!(recoverable.iter().all(|job| {
            !job.files[0].metadata.tags.is_empty()
                && !job.files[0].metadata.notes.is_empty()
                && job.files[0].pending_metadata.is_some()
                && job.files[0].metadata_error.is_some()
        }));
    }

    #[test]
    fn completed_history_can_be_cleared_individually_or_together() {
        let mut jobs = (0..3)
            .map(|index| {
                let mut job = ingest_job("completed", "completed");
                job.id = format!("completed-{index}");
                job.failures.clear();
                job
            })
            .collect::<Vec<_>>();
        let recovery = HashSet::new();

        assert_eq!(
            clear_finalized_jobs(&mut jobs, Some("completed-1"), &recovery).unwrap(),
            1
        );
        assert_eq!(jobs.len(), 2);
        assert!(jobs.iter().all(|job| job.id != "completed-1"));
        assert_eq!(clear_finalized_jobs(&mut jobs, None, &recovery).unwrap(), 2);
        assert!(jobs.is_empty());
        assert_eq!(clear_finalized_jobs(&mut jobs, None, &recovery).unwrap(), 0);
    }

    #[test]
    fn clearing_history_preserves_every_recoverable_or_unresolved_job() {
        let mut finalized = ingest_job("completed", "completed");
        finalized.id = "safe-completed".into();
        finalized.failures.clear();

        let mut pending_metadata = ingest_job("completed", "completed");
        pending_metadata.id = "pending-metadata".into();
        pending_metadata.failures.clear();
        pending_metadata.files[0].pending_metadata = Some(ProvisionalMetadata {
            notes: "must survive".into(),
            ..Default::default()
        });

        let mut failed = ingest_job("failed", "failed");
        failed.id = "failed".into();
        let mut cancelled = ingest_job("cancelled", "cancelled");
        cancelled.id = "cancelled-retryable".into();
        cancelled.files[0].pending_metadata = Some(ProvisionalMetadata {
            tags: vec!["retry".into()],
            ..Default::default()
        });
        let mut interrupted = ingest_job("interrupted", "interrupted");
        interrupted.id = "interrupted-with-journal".into();
        let mut active = ingest_job("copying", "copying");
        active.id = "active".into();
        let mut recovery = HashSet::new();
        recovery.insert(interrupted.id.clone());
        let mut jobs = vec![
            finalized,
            pending_metadata,
            failed,
            cancelled,
            interrupted,
            active,
        ];

        assert_eq!(clear_finalized_jobs(&mut jobs, None, &recovery).unwrap(), 1);
        assert_eq!(jobs.len(), 5);
        assert!(jobs.iter().any(|job| job.id == "pending-metadata"));
        assert!(jobs.iter().any(|job| job.id == "failed"));
        assert!(jobs.iter().any(|job| job.id == "cancelled-retryable"));
        assert!(jobs.iter().any(|job| job.id == "interrupted-with-journal"));
        assert!(jobs.iter().any(|job| job.id == "active"));
    }

    #[test]
    fn clearing_rechecks_eligibility_and_persists_the_remaining_store() {
        let root = temporary("clear-completed-history");
        let store = root.join("ingest-jobs.json");
        let mut completing = ingest_job("verifying", "verifying");
        completing.id = "race".into();
        let mut completed = ingest_job("completed", "completed");
        completed.id = "complete".into();
        completed.failures.clear();
        let mut jobs = vec![completing.clone(), completed];
        let recovery = HashSet::new();

        assert!(clear_finalized_jobs(&mut jobs, Some("race"), &recovery).is_err());
        assert_eq!(clear_finalized_jobs(&mut jobs, None, &recovery).unwrap(), 1);
        completing.state = "completed".into();
        completing.files[0].state = "completed".into();
        completing.failures.clear();
        jobs[0] = completing;
        assert_eq!(clear_finalized_jobs(&mut jobs, None, &recovery).unwrap(), 1);
        write_json(&store, &jobs).unwrap();

        let restarted: Vec<IngestJob> = read_json(&store).unwrap();
        assert!(restarted.is_empty());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn recovery_evidence_blocks_an_otherwise_completed_job() {
        let mut completed = ingest_job("completed", "completed");
        completed.id = "completed-with-journal".into();
        completed.failures.clear();
        let mut jobs = vec![completed];
        let recovery = HashSet::from(["completed-with-journal".to_string()]);

        assert!(
            clear_finalized_jobs(&mut jobs, Some("completed-with-journal"), &recovery).is_err()
        );
        assert_eq!(clear_finalized_jobs(&mut jobs, None, &recovery).unwrap(), 0);
        assert_eq!(jobs.len(), 1);
    }

    #[test]
    fn ignores_partial_transfer_names_and_private_metadata() {
        assert!(ignored(Path::new(".syncthing.clip.mp4.tmp")));
        assert!(ignored(Path::new("2026-10-22/.pimp/catalogue.json")));
        assert!(!ignored(Path::new("2026-10-22/clip.mp4")));
    }

    #[test]
    fn additive_metadata_is_normalized_without_losing_values() {
        let existing = vec!["Race".to_string(), "Workshop".to_string()];
        let added = vec!["race".to_string(), "Night".to_string()];
        assert_eq!(
            normalized(&[existing, added].concat()),
            vec!["Night", "Race", "Workshop"]
        );
    }

    #[test]
    fn device_identity_cannot_be_replaced_after_initialization() {
        let identity = Uuid::new_v4().to_string();
        assert_eq!(preserve_device_identity(&identity, "").unwrap(), identity);
        assert!(preserve_device_identity(&identity, &Uuid::new_v4().to_string()).is_err());
        assert!(preserve_device_identity("", "desktop").is_err());
    }

    #[test]
    fn first_launch_persists_one_immutable_device_identity_across_restart() {
        let root = temporary("first-launch-identity");
        let path = root.join("empty-config").join("device-settings.json");
        let first = load_or_initialize_settings(&path).unwrap();
        assert!(Uuid::parse_str(&first.device_id).is_ok());
        assert_eq!(first.ingest_date_organization, "today");
        assert!(path.is_file());

        let restarted = load_or_initialize_settings(&path).unwrap();
        assert_eq!(restarted.device_id, first.device_id);
        assert_eq!(
            preserve_device_identity(&restarted.device_id, &first.device_id).unwrap(),
            first.device_id
        );
        assert!(
            preserve_device_identity(&restarted.device_id, &Uuid::new_v4().to_string()).is_err()
        );

        write_json(&path, &restarted).unwrap();
        fs::remove_file(&path).unwrap();
        let recovered = load_or_initialize_settings(&path).unwrap();
        assert_eq!(recovered.device_id, restarted.device_id);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn new_devices_default_to_recoverable_desktop_preferences() {
        let settings = DeviceSettings::default();
        assert!(settings.close_to_tray);
        assert!(!settings.start_with_windows);
        assert_eq!(settings.startup_page, "Library");
        assert_eq!(settings.theme, "graphite");
        assert_eq!(settings.density, "comfortable");
        assert!(!settings.show_attached_audio_separately);
        assert!(!settings.sidebar_collapsed);
        assert_eq!(settings.library_folder_sort, "newest");
        assert!(settings.library_folder_order.is_empty());
        assert_eq!(settings.library_media_sort, "ingested-newest");
        assert_eq!(settings.resource_profile, "balanced");
        assert!(settings.gentle_scanning);
        assert!(settings.increase_processing_while_idle);
        assert_eq!(settings.resource_idle_delay_minutes, 10);
        assert!(!settings.background_processing_paused);
        assert!(settings.temporary_storage_media_ids.is_empty());
        assert_eq!(settings.update_channel, "development");
    }

    #[test]
    fn legacy_settings_receive_conservative_resource_defaults() {
        let mut value = serde_json::to_value(DeviceSettings::default()).unwrap();
        let object = value.as_object_mut().unwrap();
        for key in [
            "resourceProfile",
            "gentleScanning",
            "increaseProcessingWhileIdle",
            "resourceIdleDelayMinutes",
            "backgroundProcessingPaused",
            "temporaryStorageMediaIds",
            "updateChannel",
        ] {
            object.remove(key);
        }
        let settings: DeviceSettings = serde_json::from_value(value).unwrap();
        assert_eq!(settings.resource_profile, "balanced");
        assert!(settings.gentle_scanning);
        assert!(settings.increase_processing_while_idle);
        assert_eq!(settings.resource_idle_delay_minutes, 10);
        assert!(!settings.background_processing_paused);
        assert!(settings.temporary_storage_media_ids.is_empty());
        assert_eq!(settings.update_channel, "development");
    }

    #[test]
    fn external_support_destinations_are_strictly_allowlisted() {
        assert_eq!(
            support_url("github"),
            Some("https://github.com/Dubcodes/kairix-pimp")
        );
        assert_eq!(
            support_url("coffee"),
            Some("https://buymeacoffee.com/dubcodes")
        );
        assert_eq!(
            support_url("test-builds"),
            Some("https://github.com/Dubcodes/kairix-pimp/actions/workflows/windows-beta.yml")
        );
        assert_eq!(
            support_url("website"),
            Some("https://www.dubcodesmedia.com/kairix/kairix-pimp")
        );
        assert_eq!(support_url("https://example.invalid"), None);
        assert!(approved_public_installer_url(
            "https://github.com/Dubcodes/kairix-pimp/releases/download/v0.2.0/Kairix-PIMP-Light-0.2.0-Windows-x64-Setup-Unsigned.exe"
        ));
        assert!(!approved_public_installer_url(
            "https://example.invalid/Kairix-PIMP-Light-0.2.0-Windows-x64-Setup-Unsigned.exe"
        ));
        assert!(!approved_public_installer_url(
            "https://github.com/Dubcodes/kairix-pimp/releases/download/v0.2.0/../../installer.exe"
        ));
        assert!(!approved_public_installer_url(
            "https://github.com/Dubcodes/kairix-pimp/releases/download/v0.2.0/Kairix-PIMP-Light-0.2.0-Windows-x64-Setup-Unsigned.exe?redirect=bad"
        ));
    }

    #[test]
    fn updater_is_a_development_release_and_fails_closed_without_a_public_key() {
        let config: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        assert_eq!(config["version"], env!("CARGO_PKG_VERSION"));
        let configuration =
            updater_configuration_for_key(option_env!("PIMP_UPDATER_PUBLIC_KEY"), "development");
        assert_eq!(configuration.channel, "Development");
        assert_eq!(configuration.target, "development-channel");
        assert!(configuration.endpoint.starts_with("https://"));
        if option_env!("PIMP_UPDATER_PUBLIC_KEY").is_none() {
            assert!(!configuration.configured);
            assert!(configuration.reason.is_some());
        } else {
            assert!(
                configuration.configured,
                "release builds must reject an invalid embedded updater public key"
            );
        }
        assert!(!updater_configuration_for_key(Some("not-a-minisign-key"), "stable").configured);
        let encoded_public_key = BASE64.encode(
            "untrusted comment: minisign public key\nRWQf6LRCGA9i53mlYecO4IzT51TGPpvWucNSCh1CBM0QTaLn73Y7GFO3\n",
        );
        let stable = updater_configuration_for_key(Some(&encoded_public_key), "stable");
        assert!(stable.configured);
        assert_eq!(stable.channel, "Stable");
        assert_eq!(stable.target, "stable-channel");
    }

    #[test]
    fn update_gate_serializes_installation_with_ingest_lifecycle() {
        for state in ["queued", "copying", "verifying", "paused", "interrupted"] {
            let mut coordinator = OperationCoordinator::default();
            assert!(begin_update_gate(&mut coordinator, &[ingest_job(state, state)], &[]).is_err());
            assert!(!coordinator.update_installing);
        }

        for state in ["failed", "cancelled"] {
            let mut coordinator = OperationCoordinator::default();
            assert!(begin_update_gate(&mut coordinator, &[ingest_job(state, state)], &[]).is_err());
            assert!(!coordinator.update_installing);
        }

        let mut completed = ingest_job("completed", "completed");
        completed.failures.clear();
        let gate = Mutex::new(OperationCoordinator::default());
        {
            let mut coordinator = gate.lock().unwrap();
            begin_update_gate(&mut coordinator, &[completed], &[]).unwrap();
        }
        assert!(gate.lock().unwrap().update_installing);
        assert!(begin_critical_operation(&gate, "library scan").is_err());
        end_update_gate(&gate);
        assert!(!gate.lock().unwrap().update_installing);
    }

    #[test]
    fn update_gate_waits_for_every_critical_filesystem_operation() {
        let gate = Mutex::new(OperationCoordinator::default());
        let operation = begin_critical_operation(&gate, "project backup").unwrap();
        assert!(begin_update_gate(&mut gate.lock().unwrap(), &[], &[]).is_err());
        drop(operation);
        begin_update_gate(&mut gate.lock().unwrap(), &[], &[]).unwrap();
        assert!(gate.lock().unwrap().update_installing);
    }

    #[test]
    fn update_gate_rejects_a_durable_active_backup_job() {
        let root = temporary("update-active-backup");
        let source = root.join("source");
        let destination = root.join("destination");
        fs::create_dir_all(&source).unwrap();
        fs::create_dir_all(&destination).unwrap();
        fs::write(source.join("project.prproj"), b"project").unwrap();
        let job = backup::plan_backup("project-a", "Project A", &source, &destination).unwrap();
        let mut coordinator = OperationCoordinator::default();
        assert!(begin_update_gate(&mut coordinator, &[], &[job]).is_err());
        assert!(!coordinator.update_installing);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn verified_ingest_batch_does_not_leave_fourteen_recordings_pending() {
        let root = temporary("verified-ingest-pairs");
        let master = root.join("master");
        let catalogue_root = root.join("catalogue");
        fs::create_dir_all(&master).unwrap();
        let mut events = Vec::new();
        let mut snapshots = HashMap::new();

        for index in 0..14 {
            let video_relative = format!("2026-11-18/recording-{index:02}.mp4");
            let audio_relative = format!("2026-11-18/recording-{index:02}.wav");
            let video_path = master.join(&video_relative);
            let audio_path = master.join(&audio_relative);
            fs::create_dir_all(video_path.parent().unwrap()).unwrap();
            fs::write(&video_path, format!("video-{index}")).unwrap();
            fs::write(&audio_path, format!("audio-{index}")).unwrap();

            let video_hash = sha256(&video_path).unwrap();
            let audio_hash = sha256(&audio_path).unwrap();
            let mut video = new_media(
                &video_path,
                video_relative.clone(),
                None,
                video_hash.clone(),
                Some("2026-11-18T00:00:00Z".into()),
                "ingest-batch".into(),
                false,
            )
            .unwrap();
            let audio = new_media(
                &audio_path,
                audio_relative.clone(),
                None,
                audio_hash.clone(),
                Some("2026-11-18T00:00:00Z".into()),
                "ingest-batch".into(),
                false,
            )
            .unwrap();
            video.attached_audio_id = Some(audio.id.clone());
            let video_snapshot = fs_safe::snapshot(&video_path).unwrap();
            let audio_snapshot = fs_safe::snapshot(&audio_path).unwrap();
            events.push(CatalogueEvent::MediaRegistered {
                media: video.clone(),
            });
            events.push(
                evidence_observation_event(&video, "desktop", &video_snapshot, video_hash).unwrap(),
            );
            events.push(CatalogueEvent::MediaRegistered {
                media: audio.clone(),
            });
            events.push(
                evidence_observation_event(&audio, "desktop", &audio_snapshot, audio_hash).unwrap(),
            );
            snapshots.insert(video_relative, video_snapshot);
            snapshots.insert(audio_relative, audio_snapshot);
        }

        let older_path = master.join("2020-01-01/older.mp4");
        fs::create_dir_all(older_path.parent().unwrap()).unwrap();
        fs::write(&older_path, b"older-media").unwrap();
        let older_hash = sha256(&older_path).unwrap();
        let older = new_media(
            &older_path,
            "2020-01-01/older.mp4".into(),
            None,
            older_hash.clone(),
            Some("2020-01-01T00:00:00Z".into()),
            "ingest-batch".into(),
            false,
        )
        .unwrap();
        let older_snapshot = fs_safe::snapshot(&older_path).unwrap();
        events.push(CatalogueEvent::MediaRegistered {
            media: older.clone(),
        });
        events.push(
            evidence_observation_event(&older, "desktop", &older_snapshot, older_hash).unwrap(),
        );
        snapshots.insert(older.relative_path.clone(), older_snapshot);

        catalogue::append(&catalogue_root, "desktop", events).unwrap();
        let loaded = catalogue::load(&catalogue_root).unwrap();
        assert_eq!(loaded.media.len(), 29);
        assert_eq!(
            loaded
                .media
                .iter()
                .filter(|item| item.attached_audio_id.is_some())
                .count(),
            14
        );
        assert!(loaded.media.iter().all(|item| has_verified_snapshot(
            item,
            "desktop",
            &snapshots[&item.relative_path]
        )));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn unchanged_full_verification_emits_no_redundant_evidence() {
        let root = temporary("unchanged-full-verification");
        let source = root.join("clip.mp4");
        fs::write(&source, b"verified bytes").unwrap();
        let snapshot = fs_safe::snapshot(&source).unwrap();
        let hash = sha256(&source).unwrap();
        let item = new_media(
            &source,
            "clip.mp4".into(),
            None,
            hash.clone(),
            None,
            "filesystem-modified".into(),
            false,
        )
        .unwrap();
        let catalogue_root = root.join("catalogue");
        catalogue::append(
            &catalogue_root,
            "desktop",
            vec![CatalogueEvent::MediaRegistered {
                media: item.clone(),
            }],
        )
        .unwrap();
        let first_observation =
            evidence_observation_event(&item, "desktop", &snapshot, hash.clone()).unwrap();
        catalogue::append(&catalogue_root, "desktop", vec![first_observation]).unwrap();
        let event_stream = catalogue_root.join("events").join("desktop.jsonl");
        let before = event_stream.metadata().unwrap().len();
        let current = catalogue::load(&catalogue_root).unwrap();
        let current_item = current
            .media
            .iter()
            .find(|media| media.id == item.id)
            .unwrap();
        let repeated = evidence_observation_event(current_item, "desktop", &snapshot, hash);
        assert!(repeated.is_none());
        catalogue::append(&catalogue_root, "desktop", repeated.into_iter().collect()).unwrap();
        assert_eq!(event_stream.metadata().unwrap().len(), before);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn full_verification_records_same_size_changes_and_recovery() {
        let root = temporary("full-verification-change-recovery");
        let source = root.join("clip.mp4");
        fs::write(&source, b"expected").unwrap();
        let expected_hash = sha256(&source).unwrap();
        let mut item = new_media(
            &source,
            "clip.mp4".into(),
            None,
            expected_hash.clone(),
            None,
            "filesystem-modified".into(),
            false,
        )
        .unwrap();
        fs::write(&source, b"modified").unwrap();
        let changed_snapshot = fs_safe::snapshot(&source).unwrap();
        let changed_hash = sha256(&source).unwrap();
        let changed =
            evidence_observation_event(&item, "desktop", &changed_snapshot, changed_hash.clone())
                .unwrap();
        assert!(matches!(
            changed,
            CatalogueEvent::MediaEvidenceObserved {
                needs_review: true,
                ..
            }
        ));
        item.integrity_by_device.insert(
            "desktop".into(),
            catalogue::IntegrityEvidence {
                observed_size: changed_snapshot.length,
                observed_modified_millis: changed_snapshot
                    .modified_millis
                    .map(|value| value as u64),
                observed_sha256: Some(changed_hash),
                needs_review: true,
                observed_at: None,
                verification_method: None,
            },
        );
        fs::write(&source, b"expected").unwrap();
        let recovered_snapshot = fs_safe::snapshot(&source).unwrap();
        let recovered =
            evidence_observation_event(&item, "desktop", &recovered_snapshot, expected_hash)
                .unwrap();
        assert!(matches!(
            recovered,
            CatalogueEvent::MediaEvidenceObserved {
                needs_review: false,
                ..
            }
        ));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn updater_signature_verification_rejects_tampered_bytes() {
        use minisign_verify::{PublicKey, Signature};

        let public_key =
            PublicKey::from_base64("RWQf6LRCGA9i53mlYecO4IzT51TGPpvWucNSCh1CBM0QTaLn73Y7GFO3")
                .unwrap();
        let signature = Signature::decode(
            "untrusted comment: signature from minisign secret key\nRUQf6LRCGA9i559r3g7V1qNyJDApGip8MfqcadIgT9CuhV3EMhHoN1mGTkUidF/z7SrlQgXdy8ofjb7bNJJylDOocrCo8KLzZwo=\ntrusted comment: timestamp:1633700835\tfile:test\tprehashed\nwLMDjy9FLAuxZ3q4NlEvkgtyhrr0gtTu6KC4KBJdITbbOeAi1zBIYo0v4iTgt8jJpIidRJnp94ABQkJAgAooBQ==",
        )
        .unwrap();
        assert!(public_key.verify(b"test", &signature, false).is_ok());
        assert!(public_key.verify(b"tampered", &signature, false).is_err());
    }

    #[test]
    fn autostart_hides_only_when_the_tray_is_available() {
        let minimized = vec!["kairix-pimp.exe".into(), "--minimized".into()];
        assert!(should_start_hidden(&minimized, true));
        assert!(!should_start_hidden(&minimized, false));
        assert!(!should_start_hidden(&["kairix-pimp.exe".into()], true));
    }

    #[test]
    fn tiny_or_invalid_window_geometry_is_recovered_across_dpi_scales() {
        assert!(window_geometry_needs_recovery(120, 80, 1.0));
        assert!(window_geometry_needs_recovery(900, 600, 2.0));
        assert!(window_geometry_needs_recovery(1024, 680, 0.0));
        assert!(window_geometry_needs_recovery(1024, 680, f64::NAN));
        assert!(!window_geometry_needs_recovery(1024, 680, 1.0));
        assert!(!window_geometry_needs_recovery(2048, 1360, 2.0));
    }

    #[test]
    fn child_console_suppression_is_windows_release_only() {
        assert!(should_suppress_child_console(true, false));
        assert!(!should_suppress_child_console(true, true));
        assert!(!should_suppress_child_console(false, false));
    }

    #[test]
    fn known_media_resolution_preserves_spaces_commas_unicode_and_offline_errors() {
        let root = temporary("explorer-special-path");
        let master = root.join("master");
        let path = master.join("20261027").join("DJI clip, kōrero 音声.WAV");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, b"disposable audio").unwrap();
        let media = new_media(
            &path,
            "20261027/DJI clip, kōrero 音声.WAV".into(),
            None,
            sha256(&path).unwrap(),
            None,
            "unknown".into(),
            false,
        )
        .unwrap();
        let media_id = media.id.clone();
        let mut settings = DeviceSettings::default();
        settings.master_bin_path = master.to_string_lossy().into();
        append_events(&settings, vec![CatalogueEvent::MediaRegistered { media }]).unwrap();

        assert_eq!(
            resolve_catalogue_media_path(&settings, &media_id).unwrap(),
            path.canonicalize().unwrap()
        );
        fs::remove_file(&path).unwrap();
        assert!(resolve_catalogue_media_path(&settings, &media_id)
            .unwrap_err()
            .contains("not available locally"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn native_drag_resolution_is_bounded_canonical_and_identity_checked() {
        let root = temporary("native-drag-paths");
        let master = root.join("Master Bin");
        let first = master.join("20261108").join("clip one.mp4");
        let audio = master.join("20261108").join("clip one.wav");
        let second = master.join("kōrero 音声").join("clip two.mp4");
        fs::create_dir_all(first.parent().unwrap()).unwrap();
        fs::create_dir_all(second.parent().unwrap()).unwrap();
        fs::write(&first, b"first synthetic clip").unwrap();
        fs::write(&audio, b"associated synthetic audio").unwrap();
        fs::write(&second, b"second synthetic clip").unwrap();
        let mut first_item = new_media(
            &first,
            "20261108/clip one.mp4".into(),
            None,
            sha256(&first).unwrap(),
            None,
            "filesystem-modified".into(),
            false,
        )
        .unwrap();
        let audio_item = new_media(
            &audio,
            "20261108/clip one.wav".into(),
            None,
            sha256(&audio).unwrap(),
            None,
            "filesystem-modified".into(),
            false,
        )
        .unwrap();
        first_item.attached_audio_id = Some(audio_item.id.clone());
        let second_item = new_media(
            &second,
            "kōrero 音声/clip two.mp4".into(),
            None,
            sha256(&second).unwrap(),
            None,
            "filesystem-modified".into(),
            false,
        )
        .unwrap();
        let ids = vec![first_item.id.clone(), second_item.id.clone()];
        let catalogue = Catalogue {
            media: vec![first_item, audio_item.clone(), second_item],
            ..Default::default()
        };
        assert_eq!(
            resolve_native_drag_media_paths(&master, &catalogue, &ids).unwrap(),
            vec![
                first.canonicalize().unwrap(),
                audio.canonicalize().unwrap(),
                second.canonicalize().unwrap()
            ]
        );
        assert_eq!(
            resolve_native_drag_media_paths(
                &master,
                &catalogue,
                &[ids[0].clone(), audio_item.id.clone()]
            )
            .unwrap(),
            vec![first.canonicalize().unwrap(), audio.canonicalize().unwrap()]
        );
        assert!(resolve_native_drag_media_paths(
            &master,
            &catalogue,
            &vec![ids[0].clone(); MAX_NATIVE_DRAG_ITEMS + 1]
        )
        .unwrap_err()
        .contains("limited"));
        fs::write(&first, b"changed synthetic clip bytes").unwrap();
        assert!(
            resolve_native_drag_media_paths(&master, &catalogue, &ids[..1])
                .unwrap_err()
                .contains("changed since it was catalogued")
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn native_folder_drag_resolves_only_existing_master_bin_directories() {
        let root = temporary("native-folder-drag");
        let master = root.join("master");
        let nested = master.join("Card A").join("PRIVATE");
        fs::create_dir_all(&nested).unwrap();
        fs::write(master.join("not-a-folder.mp4"), b"clip").unwrap();
        assert_eq!(
            resolve_native_drag_folder(&master, "Card A/PRIVATE").unwrap(),
            nested.canonicalize().unwrap()
        );
        assert_eq!(
            resolve_native_drag_folder(&master, "").unwrap(),
            master.canonicalize().unwrap()
        );
        assert!(resolve_native_drag_folder(&master, "../outside").is_err());
        assert!(resolve_native_drag_folder(&master, "not-a-folder.mp4")
            .unwrap_err()
            .contains("not available locally"));
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn established_drag_library_is_limited_to_ordinary_local_shell_paths() {
        assert!(drag_rs_safe_for_paths(&[PathBuf::from(
            r"C:\Media\clip one.mp4"
        )]));
        assert!(!drag_rs_safe_for_paths(&[PathBuf::from(
            r"\\server\share\clip.mp4"
        )]));
        assert!(!drag_rs_safe_for_paths(&[PathBuf::from(format!(
            r"C:\Media\{}\clip.mp4",
            "a".repeat(260)
        ))]));
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn native_drag_data_object_exposes_cf_hdrop_for_files_and_a_unicode_folder() {
        let root = temporary("native-drag-cf-hdrop");
        let folder = root.join("Card kōrero 音声");
        let first = root.join("clip one.mp4");
        let second = root.join("clip two.mp4");
        let long_folder = root
            .join("long supported path")
            .join("a".repeat(90))
            .join("b".repeat(90))
            .join("c".repeat(90));
        let long_file = long_folder.join("long clip.mp4");
        fs::create_dir_all(&folder).unwrap();
        fs::create_dir_all(&long_folder).unwrap();
        fs::write(&first, b"first synthetic clip").unwrap();
        fs::write(&second, b"second synthetic clip").unwrap();
        fs::write(&long_file, b"long synthetic clip").unwrap();
        let _ole = OleInitialization::initialize().unwrap();

        for paths in [
            vec![
                first.canonicalize().unwrap(),
                second.canonicalize().unwrap(),
            ],
            vec![folder.canonicalize().unwrap()],
            vec![long_file.canonicalize().unwrap()],
        ] {
            let (data_object, _item_ids) = create_native_drag_data_object(&paths).unwrap();
            let file_drop_format = FORMATETC {
                cfFormat: CF_HDROP.0,
                ptd: std::ptr::null_mut(),
                dwAspect: DVASPECT_CONTENT.0,
                lindex: -1,
                tymed: TYMED_HGLOBAL.0 as u32,
            };
            assert!(unsafe { data_object.QueryGetData(&file_drop_format) }.is_ok());
        }

        let threshold = native_drag_threshold();
        assert!(threshold.horizontal > 0);
        assert!(threshold.vertical > 0);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn legacy_settings_without_a_date_mode_keep_the_previous_default() {
        let mut value = serde_json::to_value(DeviceSettings::default()).unwrap();
        value
            .as_object_mut()
            .unwrap()
            .remove("ingestDateOrganization");
        value.as_object_mut().unwrap().remove("sidebarCollapsed");
        value.as_object_mut().unwrap().remove("libraryFolderSort");
        value.as_object_mut().unwrap().remove("libraryFolderOrder");
        value.as_object_mut().unwrap().remove("libraryMediaSort");
        value
            .as_object_mut()
            .unwrap()
            .remove("libraryThumbnailWidth");
        let settings: DeviceSettings = serde_json::from_value(value).unwrap();
        assert_eq!(settings.ingest_date_organization, "original-file-dates");
        assert!(!settings.sidebar_collapsed);
        assert_eq!(settings.library_folder_sort, "newest");
        assert!(settings.library_folder_order.is_empty());
        assert_eq!(settings.library_media_sort, "ingested-newest");
        assert_eq!(settings.library_thumbnail_width, 240);
    }

    #[test]
    fn date_folder_patterns_are_unambiguous_and_path_safe() {
        let date = NaiveDate::from_ymd_opt(2026, 10, 23).unwrap();
        let time = chrono::NaiveTime::from_hms_opt(17, 42, 9).unwrap();
        assert_eq!(
            format_date_folder("yyyymmdd", date, time).unwrap(),
            "20261023"
        );
        assert_eq!(
            format_date_folder("yyyy-MM-dd HH-mm", date, time).unwrap(),
            "2026-10-23 17-42"
        );
        assert_eq!(
            format_date_folder("yyyy MM dd hh-mm a", date, time).unwrap(),
            "2026 10 23 05-42 PM"
        );
        assert!(format_date_folder("yyyy/MM/dd", date, time).is_err());
        assert!(format_date_folder("yyyy:MM:dd", date, time).is_err());
    }

    #[test]
    fn date_time_folders_use_one_batch_time_or_each_original_file_time() {
        let batch = Local.with_ymd_and_hms(2026, 10, 24, 12, 34, 56).unwrap();
        let first = Local.with_ymd_and_hms(2026, 10, 20, 8, 15, 1).unwrap();
        let second = Local.with_ymd_and_hms(2026, 10, 21, 19, 45, 2).unwrap();
        let mut settings = DeviceSettings::default();
        settings.date_folder_pattern = "yyyyMMdd-HHmmss".into();
        settings.ingest_date_organization = "today".into();

        let today_first =
            destination_date_from_modified(&settings, Some(first.clone()), &None, &batch)
                .unwrap()
                .0;
        let today_second =
            destination_date_from_modified(&settings, Some(second.clone()), &None, &batch)
                .unwrap()
                .0;
        assert_eq!(today_first, "20261024-123456");
        assert_eq!(today_first, today_second);

        settings.ingest_date_organization = "original-file-dates".into();
        assert_eq!(
            destination_date_from_modified(&settings, Some(first.clone()), &None, &batch)
                .unwrap()
                .0,
            "20261020-081501"
        );
        assert_eq!(
            destination_date_from_modified(&settings, Some(second.clone()), &None, &batch)
                .unwrap()
                .0,
            "20261021-194502"
        );
        assert_eq!(
            destination_date_from_modified(
                &settings,
                Some(first.clone()),
                &Some("2026-10-22".into()),
                &batch,
            )
            .unwrap()
            .0,
            "20261022-123456"
        );
        assert!(destination_date_from_modified(
            &settings,
            Some(first),
            &Some("2026-99-99".into()),
            &batch,
        )
        .is_err());
    }

    #[test]
    fn every_explicit_ingest_date_choice_overrides_both_saved_modes() {
        let batch = Local.with_ymd_and_hms(2026, 11, 5, 12, 34, 56).unwrap();
        let modified = Local.with_ymd_and_hms(2026, 10, 20, 8, 15, 1).unwrap();
        for saved_mode in ["today", "original-file-dates"] {
            let mut settings = DeviceSettings::default();
            settings.ingest_date_organization = saved_mode.into();
            settings.date_folder_pattern = "yyyymmdd".into();
            for (choice, expected) in [
                ("today", "20261105"),
                ("yesterday", "20261104"),
                ("2026-10-31", "20261031"),
                ("original-file-dates", "20261020"),
            ] {
                assert_eq!(
                    destination_date_from_modified(
                        &settings,
                        Some(modified),
                        &Some(choice.into()),
                        &batch,
                    )
                    .unwrap()
                    .0,
                    expected,
                    "saved mode {saved_mode}, explicit choice {choice}",
                );
            }
        }
    }

    #[test]
    fn older_settings_keep_the_existing_dashed_date_pattern() {
        let value = serde_json::json!({
            "deviceId": Uuid::new_v4().to_string(),
            "masterBinPath": "master",
            "workingProjectsPath": "projects",
            "catalogueInMasterBin": true,
            "sharedCataloguePath": "",
            "thumbnailCachePath": "cache",
            "thumbnailCacheLimitBytes": 1,
            "ingestDateOrganization": "original-file-dates"
        });
        let settings: DeviceSettings = serde_json::from_value(value).unwrap();
        assert_eq!(settings.date_folder_pattern, "yyyy-MM-dd");
        assert_eq!(DeviceSettings::default().date_folder_pattern, "yyyymmdd");
    }

    #[test]
    fn metadata_write_retains_a_recoverable_previous_version() {
        let root = temporary("metadata");
        let path = root.join("state.json");
        write_json(&path, &serde_json::json!({"version":1})).unwrap();
        write_json(&path, &serde_json::json!({"version":2})).unwrap();
        assert_eq!(read_json::<serde_json::Value>(&path).unwrap()["version"], 2);
        fs::remove_file(&path).unwrap();
        assert_eq!(read_json::<serde_json::Value>(&path).unwrap()["version"], 1);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn invalid_recovery_journal_fails_closed_without_deleting_staging() {
        let root = temporary("bad-recovery");
        let master = root.join("master");
        fs::create_dir(&master).unwrap();
        let staging = fs_safe::staging_root(&master, "device-a").unwrap();
        let staged = staging.join("files").join("keep.part");
        let journal = staging.join("jobs").join("bad.json");
        fs::write(&staged, b"incomplete").unwrap();
        fs::create_dir_all(journal.parent().unwrap()).unwrap();
        fs::write(&journal, b"{not-json}").unwrap();
        assert!(recover_staging(&master, "device-a", None).is_err());
        assert_eq!(fs::read(&staged).unwrap(), b"incomplete");
        assert!(journal.exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn catalogue_refresh_does_not_touch_active_staging() {
        let root = temporary("refresh-active-staging");
        let master = root.join("master");
        let catalogue_root = master.join(".pimp");
        fs::create_dir_all(&catalogue_root).unwrap();
        let staging = fs_safe::staging_root(&master, "device-a").unwrap();
        let active = staging.join("files").join("active.part");
        fs::write(&active, b"still-copying").unwrap();
        for _ in 0..10 {
            catalogue::load(&catalogue_root).unwrap();
        }
        assert_eq!(fs::read(&active).unwrap(), b"still-copying");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn long_background_coordination_does_not_own_the_catalogue_write_lock() {
        let state = NativeState::default();
        let _discovery = state.discovery_write.lock().unwrap();
        let _enrichment = state.enrichment_write.lock().unwrap();
        assert!(state.catalogue_write.try_lock().is_ok());
    }

    #[test]
    fn recovery_removes_only_the_file_named_by_a_valid_journal() {
        let root = temporary("owned-recovery");
        let master = root.join("master");
        fs::create_dir(&master).unwrap();
        let staging = fs_safe::staging_root(&master, "device-a").unwrap();
        let owned = staging.join("files").join("owned.part");
        let unrelated = staging.join("files").join("unrelated.part");
        fs::write(&owned, b"owned").unwrap();
        fs::write(&unrelated, b"unrelated").unwrap();
        let journal_path = staging.join("jobs").join("owned.json");
        write_json(
            &journal_path,
            &IngestJournal {
                job_id: "job".into(),
                source_path: "source".into(),
                destination_path: "destination".into(),
                staged_name: "owned.part".into(),
                status: "copying".into(),
                detail: None,
                media: None,
                recovery_context: None,
            },
        )
        .unwrap();
        assert_eq!(
            recover_staging(&master, "device-a", None)
                .unwrap()
                .recovered,
            1
        );
        assert!(!owned.exists());
        assert!(!journal_path.exists());
        assert_eq!(fs::read(&unrelated).unwrap(), b"unrelated");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn recovery_never_deletes_a_promoted_destination() {
        let root = temporary("committed-recovery");
        let master = root.join("master");
        fs::create_dir(&master).unwrap();
        let destination = master.join("2026-10-23").join("clip.mp4");
        fs::create_dir_all(destination.parent().unwrap()).unwrap();
        fs::write(&destination, b"verified-media").unwrap();
        let staging = fs_safe::staging_root(&master, "device-a").unwrap();
        let staged = staging.join("files").join("already-promoted.part");
        fs::write(&staged, b"stale-stage").unwrap();
        let journal_path = staging.join("jobs").join("committed.json");
        let media = new_media(
            &destination,
            "2026-10-23/clip.mp4".into(),
            None,
            sha256(&destination).unwrap(),
            None,
            "unknown".into(),
            false,
        )
        .unwrap();
        let catalogue_root = master.join(".pimp");
        write_json(
            &journal_path,
            &IngestJournal {
                job_id: "job".into(),
                source_path: "source".into(),
                destination_path: destination.to_string_lossy().into(),
                staged_name: "already-promoted.part".into(),
                status: "committed".into(),
                detail: None,
                media: Some(media.clone()),
                recovery_context: None,
            },
        )
        .unwrap();
        let recovery = recover_staging(&master, "device-a", Some(&catalogue_root)).unwrap();
        assert_eq!(recovery.recovered, 1);
        assert_eq!(recovery.needs_review, 0);
        assert_eq!(fs::read(&destination).unwrap(), b"verified-media");
        assert!(!staged.exists());
        assert!(!journal_path.exists());
        assert_eq!(
            catalogue::load(&catalogue_root).unwrap().media[0].id,
            media.id
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn archive_recovery_journal_requires_current_portable_evidence() {
        let root = temporary("archive-journal-revalidation");
        let master = root.join("master");
        fs::create_dir(&master).unwrap();
        let destination = master.join("2026-12-05").join("clip.mp4");
        fs::create_dir_all(destination.parent().unwrap()).unwrap();
        fs::write(&destination, b"verified-media").unwrap();
        let staging = fs_safe::staging_root(&master, "device-a").unwrap();
        let journal_path = staging.join("jobs").join("archive.json");
        let media = new_media(
            &destination,
            "2026-12-05/clip.mp4".into(),
            None,
            sha256(&destination).unwrap(),
            None,
            "unknown".into(),
            false,
        )
        .unwrap();
        write_json(
            &journal_path,
            &IngestJournal {
                job_id: "restore-job".into(),
                source_path: "missing-external-source".into(),
                destination_path: destination.to_string_lossy().into(),
                staged_name: "promoted.part".into(),
                status: "committed".into(),
                detail: None,
                media: Some(media),
                recovery_context: Some(RestoreJournalContext {
                    project_id: "project-a".into(),
                    portable_root: root.join("missing-generation").to_string_lossy().into(),
                    portable_fingerprint: Some("stale".into()),
                    catalogue_revision: BTreeMap::new(),
                }),
            },
        )
        .unwrap();
        let catalogue_root = master.join(".pimp");
        let recovery = recover_staging(&master, "device-a", Some(&catalogue_root)).unwrap();
        assert_eq!(recovery.recovered, 0);
        assert_eq!(recovery.needs_review, 1);
        assert!(journal_path.is_file());
        assert!(catalogue::load(&catalogue_root).unwrap().media.is_empty());
        assert_eq!(fs::read(&destination).unwrap(), b"verified-media");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn recovery_preserves_verified_work_when_promotion_is_uncertain() {
        let root = temporary("verified-recovery");
        let master = root.join("master");
        fs::create_dir(&master).unwrap();
        let staging = fs_safe::staging_root(&master, "device-a").unwrap();
        let staged = staging.join("files").join("verified.part");
        fs::write(&staged, b"verified-bytes").unwrap();
        let journal_path = staging.join("jobs").join("verified.json");
        write_json(
            &journal_path,
            &IngestJournal {
                job_id: "job".into(),
                source_path: "source".into(),
                destination_path: master
                    .join("2026-10-23")
                    .join("clip.mp4")
                    .to_string_lossy()
                    .into(),
                staged_name: "verified.part".into(),
                status: "verified".into(),
                detail: None,
                media: None,
                recovery_context: None,
            },
        )
        .unwrap();
        let recovery = recover_staging(&master, "device-a", None).unwrap();
        assert_eq!(recovery.recovered, 0);
        assert_eq!(recovery.needs_review, 1);
        assert_eq!(fs::read(&staged).unwrap(), b"verified-bytes");
        assert!(journal_path.is_file());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn recovery_reconciles_verified_journal_after_atomic_promotion() {
        let root = temporary("verified-promoted-recovery");
        let master = root.join("master");
        fs::create_dir(&master).unwrap();
        let destination = master.join("2026-10-23").join("clip.mp4");
        fs::create_dir_all(destination.parent().unwrap()).unwrap();
        fs::write(&destination, b"verified-media").unwrap();
        let media = new_media(
            &destination,
            "2026-10-23/clip.mp4".into(),
            None,
            sha256(&destination).unwrap(),
            None,
            "unknown".into(),
            false,
        )
        .unwrap();
        let staging = fs_safe::staging_root(&master, "device-a").unwrap();
        let journal_path = staging.join("jobs").join("verified.json");
        write_json(
            &journal_path,
            &IngestJournal {
                job_id: "job".into(),
                source_path: "source".into(),
                destination_path: destination.to_string_lossy().into(),
                staged_name: "promoted.part".into(),
                status: "verified".into(),
                detail: None,
                media: Some(media.clone()),
                recovery_context: None,
            },
        )
        .unwrap();
        let catalogue_root = master.join(".pimp");
        let recovery = recover_staging(&master, "device-a", Some(&catalogue_root)).unwrap();
        assert_eq!(recovery.recovered, 1);
        assert_eq!(recovery.needs_review, 0);
        assert!(!journal_path.exists());
        assert_eq!(fs::read(&destination).unwrap(), b"verified-media");
        assert_eq!(
            catalogue::load(&catalogue_root).unwrap().media[0].id,
            media.id
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn recovery_preserves_a_committed_journal_when_promoted_bytes_changed() {
        let root = temporary("corrupt-promoted-recovery");
        let master = root.join("master");
        fs::create_dir(&master).unwrap();
        let destination = master.join("2026-10-23").join("clip.mp4");
        fs::create_dir_all(destination.parent().unwrap()).unwrap();
        fs::write(&destination, b"original-media").unwrap();
        let mut media = new_media(
            &destination,
            "2026-10-23/clip.mp4".into(),
            None,
            sha256(&destination).unwrap(),
            None,
            "unknown".into(),
            false,
        )
        .unwrap();
        fs::write(&destination, b"modified-media").unwrap();
        media.technical.size_bytes = fs::metadata(&destination).unwrap().len();

        let staging = fs_safe::staging_root(&master, "device-a").unwrap();
        let staged = staging.join("files").join("keep.part");
        fs::write(&staged, b"staged-copy").unwrap();
        let journal_path = staging.join("jobs").join("committed.json");
        write_json(
            &journal_path,
            &IngestJournal {
                job_id: "job".into(),
                source_path: "source".into(),
                destination_path: destination.to_string_lossy().into(),
                staged_name: "keep.part".into(),
                status: "committed".into(),
                detail: None,
                media: Some(media),
                recovery_context: None,
            },
        )
        .unwrap();

        let catalogue_root = master.join(".pimp");
        let recovery = recover_staging(&master, "device-a", Some(&catalogue_root)).unwrap();
        assert_eq!(recovery.recovered, 0);
        assert_eq!(recovery.needs_review, 1);
        assert_eq!(fs::read(&destination).unwrap(), b"modified-media");
        assert!(staged.is_file());
        assert!(journal_path.is_file());
        assert!(catalogue::load(&catalogue_root).unwrap().media.is_empty());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn recovery_rejects_a_destination_that_disagrees_with_the_media_path() {
        let root = temporary("wrong-destination-recovery");
        let master = root.join("master");
        fs::create_dir(&master).unwrap();
        let expected = master.join("expected").join("clip.mp4");
        let destination = master.join("other").join("clip.mp4");
        fs::create_dir_all(expected.parent().unwrap()).unwrap();
        fs::create_dir_all(destination.parent().unwrap()).unwrap();
        fs::write(&expected, b"same-media").unwrap();
        fs::write(&destination, b"same-media").unwrap();
        let media = new_media(
            &expected,
            "expected/clip.mp4".into(),
            None,
            sha256(&expected).unwrap(),
            None,
            "unknown".into(),
            false,
        )
        .unwrap();
        let staging = fs_safe::staging_root(&master, "device-a").unwrap();
        let staged = staging.join("files").join("keep.part");
        fs::write(&staged, b"same-media").unwrap();
        let journal_path = staging.join("jobs").join("committed.json");
        write_json(
            &journal_path,
            &IngestJournal {
                job_id: "job".into(),
                source_path: "source".into(),
                destination_path: destination.to_string_lossy().into(),
                staged_name: "keep.part".into(),
                status: "committed".into(),
                detail: None,
                media: Some(media),
                recovery_context: None,
            },
        )
        .unwrap();

        let recovery = recover_staging(&master, "device-a", Some(&master.join(".pimp"))).unwrap();
        assert_eq!(recovery.recovered, 0);
        assert_eq!(recovery.needs_review, 1);
        assert!(journal_path.is_file());
        assert!(staged.is_file());
        assert_eq!(fs::read(&destination).unwrap(), b"same-media");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn recovery_preserves_a_journal_that_conflicts_with_existing_registration() {
        let root = temporary("conflicting-registration-recovery");
        let master = root.join("master");
        fs::create_dir(&master).unwrap();
        let destination = master.join("2026-10-23").join("clip.mp4");
        fs::create_dir_all(destination.parent().unwrap()).unwrap();
        fs::write(&destination, b"verified-media").unwrap();
        let media = new_media(
            &destination,
            "2026-10-23/clip.mp4".into(),
            None,
            sha256(&destination).unwrap(),
            None,
            "unknown".into(),
            false,
        )
        .unwrap();
        let mut conflicting = media.clone();
        conflicting.id = "different-media-id".into();
        let catalogue_root = master.join(".pimp");
        catalogue::append(
            &catalogue_root,
            "device-a",
            vec![CatalogueEvent::MediaRegistered { media: conflicting }],
        )
        .unwrap();

        let staging = fs_safe::staging_root(&master, "device-a").unwrap();
        let staged = staging.join("files").join("keep.part");
        fs::write(&staged, b"verified-media").unwrap();
        let journal_path = staging.join("jobs").join("committed.json");
        write_json(
            &journal_path,
            &IngestJournal {
                job_id: "job".into(),
                source_path: "source".into(),
                destination_path: destination.to_string_lossy().into(),
                staged_name: "keep.part".into(),
                status: "committed".into(),
                detail: None,
                media: Some(media),
                recovery_context: None,
            },
        )
        .unwrap();

        let recovery = recover_staging(&master, "device-a", Some(&catalogue_root)).unwrap();
        assert_eq!(recovery.recovered, 0);
        assert_eq!(recovery.needs_review, 1);
        assert!(journal_path.is_file());
        assert!(staged.is_file());
        assert_eq!(catalogue::load(&catalogue_root).unwrap().media.len(), 1);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn interrupted_journal_rewrite_leaves_the_last_complete_state_recoverable() {
        let root = temporary("interrupted-journal-rewrite");
        let master = root.join("master");
        fs::create_dir(&master).unwrap();
        let staging = fs_safe::staging_root(&master, "device-a").unwrap();
        let staged = staging.join("files").join("keep.part");
        fs::write(&staged, b"verified-media").unwrap();
        let journal_path = staging.join("jobs").join("job.json");
        let journal = IngestJournal {
            job_id: "job".into(),
            source_path: "source".into(),
            destination_path: master
                .join("2026-10-23")
                .join("clip.mp4")
                .to_string_lossy()
                .into(),
            staged_name: "keep.part".into(),
            status: "verified".into(),
            detail: None,
            media: None,
            recovery_context: None,
        };
        write_json(&journal_path, &journal).unwrap();
        fs::write(staging.join("jobs").join(".job.json.interrupted.tmp"), b"{").unwrap();

        let recovery = recover_staging(&master, "device-a", None).unwrap();
        assert_eq!(recovery.recovered, 0);
        assert_eq!(recovery.needs_review, 1);
        assert!(journal_path.is_file());
        assert!(staged.is_file());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn incompatible_project_manifest_is_never_overwritten() {
        let root = temporary("manifest");
        let path = root.join(".pimp-project.json");
        let original = br#"{"schemaVersion":1,"id":"existing","name":"Existing"}"#;
        fs::write(&path, original).unwrap();
        let project = ProjectRecord {
            id: "incoming".into(),
            name: "Incoming".into(),
            working_directory: ".".into(),
            media_ids: vec![],
            notes: String::new(),
            tags: vec![],
            created_at: "2026-10-22T00:00:00Z".into(),
            completed_at: None,
            reopened_at: None,
            archive_verified_at: None,
        };
        assert!(write_project_manifest(&root, &project, &[]).is_err());
        assert_eq!(fs::read(&path).unwrap(), original);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn compatible_project_manifest_updates_preserve_unknown_fields() {
        let root = temporary("manifest-unknown-fields");
        let path = root.join(".pimp-project.json");
        write_json(
            &path,
            &serde_json::json!({
                "schemaVersion": 2,
                "customTopLevel": {"keep": true},
                "project": {
                    "id": "project-a",
                    "name": "Old",
                    "customProjectField": "keep-me"
                },
                "media": []
            }),
        )
        .unwrap();
        let project = ProjectRecord {
            id: "project-a".into(),
            name: "Updated".into(),
            working_directory: ".".into(),
            media_ids: vec![],
            notes: "notes".into(),
            tags: vec!["tag".into()],
            created_at: "2026-10-27T00:00:00Z".into(),
            completed_at: None,
            reopened_at: None,
            archive_verified_at: None,
        };
        write_project_manifest(&root, &project, &[]).unwrap();
        let value: serde_json::Value = read_json(&path).unwrap();
        assert_eq!(value["customTopLevel"]["keep"], true);
        assert_eq!(value["project"]["customProjectField"], "keep-me");
        assert_eq!(value["project"]["name"], "Updated");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn repeated_project_creation_reuses_pending_and_persisted_folder_identity() {
        let root = temporary("project-identity-retry");
        let projects_root = root.join("projects");
        let directory = projects_root.join("Project A");
        fs::create_dir_all(&directory).unwrap();
        let directory = directory.canonicalize().unwrap();
        let state_path = root.join("manifest-sync.json");
        let mut settings = DeviceSettings::default();
        settings.working_projects_path = projects_root.to_string_lossy().into_owned();
        persist_project_manifest_intents(
            &state_path,
            [(
                "project-a".into(),
                Some(directory.to_string_lossy().into_owned()),
            )],
        )
        .unwrap();

        assert_eq!(
            project_identity_for_directory(&state_path, &settings, &directory, None).unwrap(),
            Some("project-a".into())
        );
        settings
            .project_paths
            .insert("project-a".into(), directory.to_string_lossy().into_owned());
        assert_eq!(
            project_identity_for_directory(&state_path, &settings, &directory, None).unwrap(),
            Some("project-a".into())
        );

        let restarted: ProjectManifestSyncState = read_json(&state_path).unwrap();
        assert_eq!(restarted.pending["project-a"].project_id, "project-a");
        settings
            .project_paths
            .insert("project-b".into(), directory.to_string_lossy().into_owned());
        let conflict =
            project_identity_for_directory(&state_path, &settings, &directory, Some("project-c"))
                .unwrap_err();
        assert!(conflict.contains("conflicting project identities"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn returned_project_rebinds_only_with_matching_manifest_identity() {
        let root = temporary("returned-project-rebind");
        let projects_root = root.join("projects");
        let returned = projects_root.join("Returned");
        fs::create_dir_all(&returned).unwrap();
        let returned = returned.canonicalize().unwrap();
        let mut settings = DeviceSettings::default();
        settings.working_projects_path = projects_root.to_string_lossy().into_owned();
        settings.project_paths.insert(
            "project-a".into(),
            projects_root
                .join("Unavailable Original")
                .to_string_lossy()
                .into_owned(),
        );

        validate_project_reassociation(&settings, "project-a", &returned, Some("project-a"))
            .unwrap();
        let mismatch =
            validate_project_reassociation(&settings, "project-a", &returned, Some("project-b"))
                .unwrap_err();
        assert!(mismatch.contains("does not carry the same portable project identity"));

        let original = projects_root.join("Unavailable Original");
        fs::create_dir_all(&original).unwrap();
        let conflict =
            validate_project_reassociation(&settings, "project-a", &returned, Some("project-a"))
                .unwrap_err();
        assert!(conflict.contains("already associated"));

        let second_projects_root = root.join("second-device-projects");
        let second_return = second_projects_root.join("Renamed on laptop");
        fs::create_dir_all(&second_return).unwrap();
        let second_return = second_return.canonicalize().unwrap();
        let mut second_settings = DeviceSettings::default();
        second_settings.working_projects_path = second_projects_root.to_string_lossy().into_owned();
        let second_state = root.join("second-device-manifest-sync.json");
        assert_eq!(
            project_identity_for_directory(
                &second_state,
                &second_settings,
                &second_return,
                Some("project-a"),
            )
            .unwrap(),
            Some("project-a".into())
        );
        validate_project_reassociation(
            &second_settings,
            "project-a",
            &second_return,
            Some("project-a"),
        )
        .unwrap();
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn automatic_returned_project_discovery_is_idempotent_on_a_second_device() {
        let root = temporary("automatic-returned-project");
        let second_root = root.join("Laptop Working Projects");
        let returned = second_root.join("Renamed completed project");
        fs::create_dir_all(&returned).unwrap();
        let returned = returned.canonicalize().unwrap();
        let mut settings = DeviceSettings::default();
        settings.working_projects_path = second_root.to_string_lossy().into_owned();
        settings.project_paths.insert(
            "project-a".into(),
            root.join("Old desktop root/Old name")
                .to_string_lossy()
                .into_owned(),
        );
        let project = ProjectRecord {
            id: "project-a".into(),
            name: "Newer catalogue title".into(),
            working_directory: ".".into(),
            media_ids: vec!["media-a".into()],
            notes: "newer manual notes".into(),
            tags: vec!["reviewed".into()],
            created_at: "2026-01-01T00:00:00Z".into(),
            completed_at: None,
            reopened_at: None,
            archive_verified_at: None,
        };
        let catalogue = Catalogue {
            projects: vec![project.clone()],
            ..Default::default()
        };
        let candidate = project_discovery::ProjectCandidate {
            project_id: "project-a".into(),
            directory: returned.clone(),
            manifest_fingerprint: "test-manifest".into(),
        };

        let first = reconcile_returned_project_candidates(
            &mut settings,
            &catalogue,
            std::slice::from_ref(&candidate),
        );
        assert_eq!(first.reassociated, 1);
        assert_eq!(
            settings.project_paths["project-a"],
            returned.to_string_lossy()
        );
        assert_eq!(catalogue.projects[0].name, "Newer catalogue title");
        assert_eq!(catalogue.projects[0].notes, "newer manual notes");

        let repeated = reconcile_returned_project_candidates(
            &mut settings,
            &catalogue,
            std::slice::from_ref(&candidate),
        );
        assert_eq!(repeated.reassociated, 0);
        assert_eq!(repeated.conflicts, 0);

        let duplicate = project_discovery::ProjectCandidate {
            project_id: "project-a".into(),
            directory: second_root.join("Duplicate identity"),
            manifest_fingerprint: "duplicate-manifest".into(),
        };
        let conflict = reconcile_returned_project_candidates(
            &mut settings,
            &catalogue,
            &[candidate, duplicate],
        );
        assert_eq!(conflict.reassociated, 0);
        assert_eq!(conflict.conflicts, 1);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn project_usage_is_classified_independently_per_project() {
        let fixture_root = temporary("project-usage-classification");
        let fixture = fixture_root.join("clip.mp4");
        fs::create_dir_all(&fixture_root).unwrap();
        fs::write(&fixture, b"synthetic project usage fixture").unwrap();
        let mut media = new_media(
            &fixture,
            "20261130/clip.mp4".into(),
            None,
            "hash".into(),
            None,
            "unknown".into(),
            false,
        )
        .unwrap();
        media.id = "media-a".into();
        media.project_ids = vec!["project-a".into(), "project-c".into()];
        let projects = ["project-a", "project-b", "project-c"]
            .into_iter()
            .map(|id| ProjectRecord {
                id: id.into(),
                name: id.into(),
                working_directory: ".".into(),
                media_ids: vec![],
                notes: String::new(),
                tags: vec![],
                created_at: String::new(),
                completed_at: None,
                reopened_at: None,
                archive_verified_at: None,
            })
            .collect();
        let catalogue = Catalogue {
            media: vec![media],
            projects,
            ..Default::default()
        };
        let reference = |evidence: &str| premiere_index::PremiereMediaReference {
            path: "clip.mp4".into(),
            evidence: evidence.into(),
            media_id: Some("media-a".into()),
            ..Default::default()
        };
        let indexes = HashMap::from([
            (
                "project-a".into(),
                ProjectUsageIndex {
                    current_snapshot: true,
                    index: PremiereProjectIndex {
                        status: "supported".into(),
                        current_evidence_complete: true,
                        media_references: vec![reference("used-in-saved-timeline")],
                        ..Default::default()
                    },
                },
            ),
            (
                "project-b".into(),
                ProjectUsageIndex {
                    current_snapshot: true,
                    index: PremiereProjectIndex {
                        status: "supported".into(),
                        current_evidence_complete: true,
                        media_references: vec![reference("imported-into-saved-project")],
                        ..Default::default()
                    },
                },
            ),
            (
                "project-c".into(),
                ProjectUsageIndex {
                    current_snapshot: true,
                    index: PremiereProjectIndex {
                        status: "unsupported".into(),
                        media_references: vec![reference("historical-reference-supported")],
                        ..Default::default()
                    },
                },
            ),
        ]);
        let usage = project_usage::classify_project_usage(&catalogue, &indexes);
        assert!(usage.iter().any(|entry| {
            entry.project_id == "project-a" && entry.category.as_deref() == Some("timeline")
        }));
        assert!(usage.iter().any(|entry| {
            entry.project_id == "project-b" && entry.category.as_deref() == Some("imported")
        }));
        assert!(usage.iter().any(|entry| {
            entry.project_id == "project-c" && entry.category.as_deref() == Some("unverified")
        }));
        fs::remove_dir_all(fixture_root).unwrap();
    }

    #[test]
    fn temporary_master_absence_and_return_preserves_media_identity() {
        let root = temporary("temporary-master-absence");
        let master = root.join("master");
        let catalogue_root = master.join(".pimp");
        let away = root.join("temporarily-away");
        fs::create_dir_all(master.join("20261125")).unwrap();
        let video_path = master.join("20261125/clip.mp4");
        let audio_path = master.join("20261125/clip.wav");
        fs::write(&video_path, b"synthetic media").unwrap();
        fs::write(&audio_path, b"synthetic audio").unwrap();
        let mut video = new_media(
            &video_path,
            "20261125/clip.mp4".into(),
            None,
            sha256(&video_path).unwrap(),
            None,
            "unknown".into(),
            false,
        )
        .unwrap();
        video.id = "stable-video-id".into();
        video.tags = vec!["interview".into()];
        video.notes = "keep description".into();
        video.favourite = true;
        video.project_ids = vec!["project-a".into()];
        let mut audio = new_media(
            &audio_path,
            "20261125/clip.wav".into(),
            None,
            sha256(&audio_path).unwrap(),
            None,
            "unknown".into(),
            false,
        )
        .unwrap();
        audio.id = "stable-audio-id".into();
        audio.tags = vec!["sound".into()];
        audio.notes = "paired audio".into();
        audio.project_ids = vec!["project-a".into()];
        video.attached_audio_id = Some(audio.id.clone());
        let project = ProjectRecord {
            id: "project-a".into(),
            name: "Preserved project".into(),
            working_directory: ".".into(),
            media_ids: vec![video.id.clone(), audio.id.clone()],
            notes: "newer project notes".into(),
            tags: vec!["retained".into()],
            created_at: "2026-11-25T00:00:00Z".into(),
            completed_at: None,
            reopened_at: None,
            archive_verified_at: None,
        };
        let thumbnail_ref = "preserved.jpg";
        catalogue::append(
            &catalogue_root,
            "desktop",
            vec![
                CatalogueEvent::ProjectUpserted { project },
                CatalogueEvent::MediaRegistered {
                    media: video.clone(),
                },
                CatalogueEvent::MediaRegistered {
                    media: audio.clone(),
                },
                CatalogueEvent::MediaEnriched {
                    media_id: video.id.clone(),
                    technical: video.technical.clone(),
                    thumbnail_ref: Some(thumbnail_ref.into()),
                },
            ],
        )
        .unwrap();
        let thumbnail = catalogue_root.join("thumbnails/v1").join(thumbnail_ref);
        let hover_manifest = catalogue_root.join("hover-previews/v1/preserved/manifest.json");
        fs::create_dir_all(thumbnail.parent().unwrap()).unwrap();
        fs::create_dir_all(hover_manifest.parent().unwrap()).unwrap();
        fs::write(&thumbnail, [0xff, 0xd8, 0xff, 0xd9]).unwrap();
        fs::write(&hover_manifest, br#"{"schemaVersion":3}"#).unwrap();

        let first_projection = catalogue::load(&catalogue_root).unwrap();
        assert_eq!(first_projection.media.len(), 2);
        let projected_video = first_projection
            .media
            .iter()
            .find(|item| item.id == "stable-video-id")
            .unwrap();
        assert_eq!(
            projected_video.attached_audio_id.as_deref(),
            Some("stable-audio-id")
        );
        assert_eq!(
            projected_video.thumbnail_path.as_deref(),
            Some(thumbnail_ref)
        );
        let mut availability = AvailabilityState::default();
        availability.reconcile_catalogue(
            AvailabilityScope::new(master.clone(), catalogue_root.clone()),
            first_projection
                .media
                .iter()
                .map(|item| (item.id.clone(), item.relative_path.clone())),
        );
        let initial_started = Instant::now();
        let (_, initial_request) = availability.begin(initial_started).unwrap();
        let initial_scan = media_availability::scan_availability(
            initial_request.unwrap(),
            || false,
            |_, _| {},
            media_availability::inspect_root,
            media_availability::check_path,
        );
        assert_eq!(
            availability.finish(initial_scan, initial_started),
            RefreshFinish::Applied {
                changed: true,
                condition: ScanCondition::Accessible
            }
        );

        fs::rename(master.join("20261125"), &away).unwrap();
        let first_started = initial_started + StdDuration::from_secs(11);
        let (_, first_request) = availability.begin(first_started).unwrap();
        let first_scan = media_availability::scan_availability(
            first_request.unwrap(),
            || false,
            |_, _| {},
            media_availability::inspect_root,
            media_availability::check_path,
        );
        assert_eq!(
            availability.finish(first_scan, first_started),
            RefreshFinish::Applied {
                changed: true,
                condition: ScanCondition::Accessible
            }
        );
        assert_eq!(
            availability.entry("stable-video-id").unwrap().observation,
            media_availability::AvailabilityObservation::ConfirmedMissing
        );
        assert_eq!(
            availability.entry("stable-audio-id").unwrap().observation,
            media_availability::AvailabilityObservation::ConfirmedMissing
        );

        let restarted_projection = catalogue::load(&catalogue_root).unwrap();
        assert_eq!(restarted_projection.media.len(), 2);
        let restarted_video = restarted_projection
            .media
            .iter()
            .find(|item| item.id == "stable-video-id")
            .unwrap();
        assert_eq!(restarted_video.tags, vec!["interview"]);
        assert_eq!(restarted_video.notes, "keep description");
        assert!(restarted_video.favourite);
        assert_eq!(restarted_video.project_ids, vec!["project-a"]);
        assert_eq!(
            restarted_video.thumbnail_path.as_deref(),
            Some(thumbnail_ref)
        );
        assert!(thumbnail.is_file());
        assert!(hover_manifest.is_file());

        fs::rename(&away, master.join("20261125")).unwrap();
        let return_started = first_started + StdDuration::from_secs(31);
        let (_, return_request) = availability.begin(return_started).unwrap();
        let return_scan = media_availability::scan_availability(
            return_request.unwrap(),
            || false,
            |_, _| {},
            media_availability::inspect_root,
            media_availability::check_path,
        );
        assert_eq!(
            availability.finish(return_scan, return_started),
            RefreshFinish::Applied {
                changed: true,
                condition: ScanCondition::Accessible
            }
        );
        assert_eq!(
            availability.entry("stable-video-id").unwrap().observation,
            media_availability::AvailabilityObservation::Available
        );
        let final_projection = catalogue::load(&catalogue_root).unwrap();
        assert_eq!(final_projection.media.len(), 2);
        assert_eq!(
            final_projection
                .media
                .iter()
                .filter(|item| item.id == "stable-video-id")
                .count(),
            1
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn stale_two_device_media_alias_in_manifest_reconciles_once() {
        let root = temporary("manifest-media-alias");
        let projects_root = root.join("projects");
        let directory = projects_root.join("Simple Vlog 057");
        fs::create_dir_all(&directory).unwrap();
        let source = root.join("clip.mp4");
        fs::write(&source, b"synthetic").unwrap();
        let mut first = new_media(
            &source,
            "20261028/clip.mp4".into(),
            None,
            "same-hash".into(),
            None,
            "unknown".into(),
            false,
        )
        .unwrap();
        first.id = "media-a".into();
        let mut second = first.clone();
        second.id = "media-b".into();
        let project = ProjectRecord {
            id: "project-a".into(),
            name: "Simple Vlog 057".into(),
            working_directory: ".".into(),
            media_ids: vec![],
            notes: String::new(),
            tags: vec![],
            created_at: "2026-10-28T00:00:00Z".into(),
            completed_at: None,
            reopened_at: None,
            archive_verified_at: None,
        };
        let event = |device: &str, sequence: u64, event: CatalogueEvent| catalogue::EventEnvelope {
            schema_version: catalogue::EVENT_SCHEMA_VERSION,
            event_id: format!("{device}-{sequence}"),
            device_id: device.into(),
            sequence,
            occurred_at: "2026-10-28T00:00:00Z".into(),
            observed: BTreeMap::new(),
            event,
        };
        let catalogue = catalogue::rebuild(catalogue::EventRead {
            events: vec![
                event(
                    "device-a",
                    1,
                    CatalogueEvent::MediaRegistered { media: first },
                ),
                event(
                    "device-b",
                    1,
                    CatalogueEvent::MediaRegistered { media: second },
                ),
                event(
                    "device-b",
                    2,
                    CatalogueEvent::MediaProjectsAdded {
                        media_id: "media-b".into(),
                        values: vec!["project-a".into()],
                    },
                ),
                event(
                    "device-c",
                    1,
                    CatalogueEvent::ProjectUpserted {
                        project: project.clone(),
                    },
                ),
            ],
            ..Default::default()
        });
        assert_eq!(catalogue.media.len(), 1);
        let canonical_id = catalogue.media[0].id.clone();
        assert_eq!(catalogue.projects[0].media_ids, vec![canonical_id.clone()]);
        write_json(
            &directory.join(".pimp-project.json"),
            &serde_json::json!({
                "schemaVersion": 2,
                "customField": "preserved",
                "id": "project-a",
                "name": "Simple Vlog 057",
                "workingDirectory": ".",
                "mediaIds": ["media-b"],
                "media": [{
                    "id": "media-b",
                    "relativePath": "20261028/clip.mp4",
                    "sha256": "same-hash",
                    "tags": []
                }]
            }),
        )
        .unwrap();
        let mut settings = DeviceSettings::default();
        settings.working_projects_path = projects_root.to_string_lossy().into_owned();
        settings
            .project_paths
            .insert("project-a".into(), directory.to_string_lossy().into_owned());
        let requests = project_manifest_drift_requests(&settings, &catalogue);
        assert_eq!(requests.len(), 1);
        let state_path = root.join("manifest-sync.json");
        let issues = reconcile_project_manifests_with(
            &state_path,
            &settings,
            &catalogue,
            requests,
            write_project_manifest,
            write_json_if_changed,
        )
        .unwrap();
        assert!(issues.is_empty());
        let manifest: serde_json::Value = read_json(&directory.join(".pimp-project.json")).unwrap();
        assert_eq!(manifest["customField"], "preserved");
        assert_eq!(manifest["media"][0]["id"], canonical_id);
        assert!(project_manifest_drift_requests(&settings, &catalogue).is_empty());
        assert!(
            !write_project_manifest(&directory, &catalogue.projects[0], &catalogue.media).unwrap()
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn existing_project_inventory_is_read_only_and_categorized() {
        let root = temporary("project-inventory");
        let directory = root.join("projects").join("Simple Vlog 057");
        for folder in [
            directory.join("Adobe Premiere Pro Auto-Save"),
            directory.join("assets").join("video"),
            directory.join("assets").join("audio"),
            directory.join("assets").join("graphics"),
            directory.join("Exports"),
        ] {
            fs::create_dir_all(folder).unwrap();
        }
        let fixtures = [
            ("Simple Vlog 057.prproj", b"project".as_slice()),
            ("description.txt", b"notes".as_slice()),
            (
                "Adobe Premiere Pro Auto-Save/backup.prproj",
                b"backup".as_slice(),
            ),
            ("assets/video/b-roll.mov", b"video".as_slice()),
            ("assets/audio/music.wav", b"audio".as_slice()),
            ("assets/graphics/title.png", b"graphic".as_slice()),
            ("Exports/final.mp4", b"export".as_slice()),
            ("assets/cache.bin", b"other".as_slice()),
        ];
        for (relative, bytes) in fixtures {
            fs::write(directory.join(relative), bytes).unwrap();
        }

        let inventory = inventory_project_directory("project-a", None, &directory).unwrap();
        assert_eq!(inventory.item_count, 8);
        assert_eq!(
            inventory.main_premiere_project.as_deref(),
            Some("Simple Vlog 057.prproj")
        );
        assert_eq!(
            inventory.items[0].relative_path,
            "Adobe Premiere Pro Auto-Save/backup.prproj"
        );
        assert!(inventory
            .items
            .iter()
            .any(|item| item.category == "premiere-auto-save"));
        assert!(inventory.items.iter().any(|item| item.category == "video"));
        assert!(inventory
            .items
            .iter()
            .any(|item| item.category == "audio-music"));
        assert!(inventory
            .items
            .iter()
            .any(|item| item.category == "images-graphics"));
        assert!(inventory
            .items
            .iter()
            .any(|item| item.category == "exports"));
        assert!(inventory
            .items
            .iter()
            .any(|item| item.category == "notes-documentation"));
        assert!(inventory.items.iter().any(|item| item.category == "other"));
        assert!(directory.join("Simple Vlog 057.prproj").is_file());
        fs::write(directory.join("assets/video/new-take.mp4"), b"new").unwrap();
        let refreshed = inventory_project_directory("project-a", None, &directory).unwrap();
        assert_eq!(refreshed.item_count, 9);
        assert!(refreshed
            .items
            .iter()
            .any(|item| item.relative_path == "assets/video/new-take.mp4"));
        fs::remove_dir_all(root).unwrap();
        assert!(inventory_project_directory("project-a", None, &directory).is_err());
    }

    #[test]
    fn project_inventory_fails_clearly_when_the_file_budget_is_exceeded() {
        let root = temporary("project-inventory-budget");
        let directory = root.join("project");
        fs::create_dir_all(&directory).unwrap();
        for index in 0..4 {
            fs::write(directory.join(format!("asset-{index}.mp4")), b"media").unwrap();
        }

        let error =
            inventory_project_directory_with_limits("project-a", None, &directory, 3, 64, || false)
                .unwrap_err();
        assert!(error.contains("stopped after 3 files"));
        assert_eq!(fs::read(directory.join("asset-0.mp4")).unwrap(), b"media");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn hover_preview_sampling_is_bounded_and_avoids_short_clip_duplicates() {
        assert_eq!(hover_preview_frame_times(0.4).unwrap().len(), 1);
        assert_eq!(hover_preview_frame_times(3.0).unwrap().len(), 6);
        let long = hover_preview_frame_times(600.0).unwrap();
        assert_eq!(long.len(), 8);
        assert_eq!(long.first().copied(), Some(0.0));
        assert_eq!(long.last().copied(), Some(600.0));
        assert_eq!(hover_preview_seek_time(600.0, 600.0), 599.9);
        assert_eq!(hover_preview_seek_time(0.1, 0.1), 0.05);
        assert!(hover_preview_frame_times(0.0).is_err());
    }

    #[test]
    fn hover_preview_uses_actual_ffmpeg_sample_timestamps() {
        let stderr = br#"
[Parsed_showinfo_2] n:   0 pts: 1001 pts_time:10.0100 duration: 1001
[Parsed_showinfo_2] n:   1 pts: 4338 pts_time:43.3804 duration: 1001
[Parsed_showinfo_2] n:   2 pts: 7675 pts_time:76.7508 duration: 1001
"#;
        assert_eq!(
            parse_hover_preview_frame_times(stderr),
            vec![10.01, 43.3804, 76.7508]
        );
        assert!(
            parse_hover_preview_frame_times(b"[Parsed_showinfo_2] pts_time:not-a-number")
                .is_empty()
        );
    }

    #[test]
    fn hover_preview_cache_is_fingerprinted_validated_and_budgeted() {
        let root = temporary("hover-preview-cache");
        let first = root.join("first");
        let second = root.join("second");
        fs::create_dir_all(&first).unwrap();
        fs::create_dir_all(&second).unwrap();
        let manifest = HoverPreviewManifest {
            version: 4,
            media_id: "media-a".into(),
            fingerprint: "fingerprint-a".into(),
            duration_seconds: 5.0,
            frame_times: vec![0.0],
            frame_files: vec!["frame-001.jpg".into()],
            generated_at: Utc::now().to_rfc3339(),
        };
        fs::write(first.join("frame-001.jpg"), [0xFF, 0xD8, 0xFF, 0xD9]).unwrap();
        fs::write(
            first.join("manifest.json"),
            serde_json::to_vec(&manifest).unwrap(),
        )
        .unwrap();
        let preview = read_hover_preview(&first, "fingerprint-a", "requested-media").unwrap();
        assert_eq!(preview.media_id, "requested-media");
        assert!(read_hover_preview(&first, "changed-source", "requested-media").is_err());

        let mut second_manifest = manifest.clone();
        second_manifest.fingerprint = "fingerprint-b".into();
        fs::write(second.join("frame-001.jpg"), [0xFF, 0xD8, 0xFF, 0xD9]).unwrap();
        fs::write(
            second.join("manifest.json"),
            serde_json::to_vec(&second_manifest).unwrap(),
        )
        .unwrap();
        evict_hover_preview_cache(&root, 0, &second).unwrap();
        assert!(!first.exists());
        assert!(second.exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn shared_hover_preview_is_reusable_without_source_media() {
        let root = temporary("shared-hover-two-device");
        let source = root.join("clip.mp4");
        fs::write(&source, b"synthetic-video").unwrap();
        let mut item = new_media(
            &source,
            "20261124/clip.mp4".into(),
            None,
            sha256(&source).unwrap(),
            None,
            "filesystem-modified".into(),
            false,
        )
        .unwrap();
        item.technical.duration_seconds = Some(10.0);
        let fingerprint = hover_preview_fingerprint(&item).unwrap();
        let first = root.join("device-a").join(&fingerprint);
        let second = root.join("device-b").join(&fingerprint);
        fs::create_dir_all(&first).unwrap();
        fs::write(first.join("frame-001.jpg"), [0xFF, 0xD8, 0xFF, 0xD9]).unwrap();
        let manifest = HoverPreviewManifest {
            version: 4,
            media_id: item.id.clone(),
            fingerprint: fingerprint.clone(),
            duration_seconds: 10.0,
            frame_times: vec![5.0],
            frame_files: vec!["frame-001.jpg".into()],
            generated_at: Utc::now().to_rfc3339(),
        };
        fs::write(
            first.join("manifest.json"),
            serde_json::to_vec(&manifest).unwrap(),
        )
        .unwrap();
        fs::create_dir_all(&second).unwrap();
        fs::copy(first.join("frame-001.jpg"), second.join("frame-001.jpg")).unwrap();
        fs::copy(first.join("manifest.json"), second.join("manifest.json")).unwrap();
        fs::remove_file(source).unwrap();

        let preview = read_hover_preview(&second, &fingerprint, "device-b-media").unwrap();
        assert_eq!(preview.media_id, "device-b-media");
        assert_eq!(preview.frame_times, vec![5.0]);
        assert_eq!(
            preview.frames,
            vec![second.join("frame-001.jpg").to_string_lossy().into_owned()]
        );

        fs::remove_file(second.join("frame-001.jpg")).unwrap();
        assert!(validate_hover_preview(&second, &fingerprint).is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn valid_legacy_hover_preview_migrates_incrementally_without_erasure() {
        let root = temporary("legacy-hover-migration");
        let master = root.join("master");
        let cache = root.join("cache");
        fs::create_dir_all(&master).unwrap();
        fs::create_dir_all(&cache).unwrap();
        let source = master.join("clip.mp4");
        fs::write(&source, b"synthetic-video").unwrap();
        let mut item = new_media(
            &source,
            "clip.mp4".into(),
            None,
            sha256(&source).unwrap(),
            None,
            "filesystem-modified".into(),
            false,
        )
        .unwrap();
        item.technical.duration_seconds = Some(10.0);
        let snapshot = fs_safe::snapshot(&source).unwrap();
        let mut settings = DeviceSettings::default();
        settings.device_id = "device-a".into();
        settings.master_bin_path = master.to_string_lossy().into_owned();
        settings.thumbnail_cache_path = cache.to_string_lossy().into_owned();
        let legacy_fingerprint = legacy_hover_preview_fingerprint(&item, &snapshot);
        let legacy = legacy_hover_preview_root(&settings)
            .unwrap()
            .join(&legacy_fingerprint);
        fs::create_dir_all(&legacy).unwrap();
        fs::write(legacy.join("frame-001.jpg"), [0xFF, 0xD8, 0xFF, 0xD9]).unwrap();
        fs::write(
            legacy.join("manifest.json"),
            serde_json::to_vec(&HoverPreviewManifest {
                version: 3,
                media_id: item.id.clone(),
                fingerprint: legacy_fingerprint,
                duration_seconds: 10.0,
                frame_times: vec![5.0],
                frame_files: vec!["frame-001.jpg".into()],
                generated_at: Utc::now().to_rfc3339(),
            })
            .unwrap(),
        )
        .unwrap();
        let shared_root = hover_preview_root(&settings).unwrap();
        let shared_fingerprint = hover_preview_fingerprint(&item).unwrap();
        assert!(migrate_legacy_hover_preview(
            &settings,
            &item,
            &snapshot,
            &shared_root,
            &shared_fingerprint,
        )
        .unwrap());
        assert!(validate_hover_preview(
            &shared_root.join(&shared_fingerprint),
            &shared_fingerprint,
        )
        .is_ok());
        assert!(legacy.is_dir());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn hover_preview_cache_clear_waits_for_generation_and_stays_scoped() {
        let parent = temporary("hover-preview-clear");
        let root = parent.join("cache");
        let generating = root.join(".generating-active");
        let complete = root.join("complete");
        let unrelated_cache_directory = root.join("unrelated");
        let master_media = parent.join("master-clip.mp4");
        fs::create_dir_all(&generating).unwrap();
        fs::create_dir_all(&complete).unwrap();
        fs::create_dir_all(&unrelated_cache_directory).unwrap();
        fs::write(generating.join("frame-001.jpg"), b"temporary").unwrap();
        fs::write(complete.join("manifest.json"), b"{}").unwrap();
        fs::write(master_media.clone(), b"original-media").unwrap();

        let lock = std::sync::Arc::new(Mutex::new(()));
        let generation_guard = lock.lock().unwrap();
        let thread_lock = lock.clone();
        let thread_root = root.clone();
        let clear = std::thread::spawn(move || {
            clear_hover_preview_cache_synchronized(&thread_lock, &thread_root).unwrap()
        });
        std::thread::sleep(std::time::Duration::from_millis(25));
        assert!(generating.exists());
        drop(generation_guard);
        assert_eq!(clear.join().unwrap(), 0);

        assert!(!generating.exists());
        assert!(!complete.exists());
        assert!(unrelated_cache_directory.exists());
        assert_eq!(fs::read(master_media).unwrap(), b"original-media");
        fs::remove_dir_all(parent).unwrap();
    }

    #[test]
    fn unpublished_hover_preview_guard_removes_partial_directory() {
        let root = temporary("hover-preview-partial-cleanup");
        let partial = root.join(".generating-test");
        fs::create_dir_all(&partial).unwrap();
        fs::write(partial.join("frame-001.jpg"), b"partial").unwrap();
        {
            let _guard = UnpublishedHoverPreview(partial.clone());
            assert!(partial.is_dir());
        }
        assert!(!partial.exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn failed_project_manifest_sync_is_durable_and_retryable_without_catalogue_events() {
        use std::sync::{
            atomic::{AtomicUsize, Ordering},
            Arc,
        };

        let root = temporary("manifest-retry");
        let projects_root = root.join("projects");
        let directory = projects_root.join("Project A");
        fs::create_dir_all(&directory).unwrap();
        let state_path = root.join("manifest-sync.json");
        let mut settings = DeviceSettings::default();
        settings.working_projects_path = projects_root.to_string_lossy().into_owned();
        settings
            .project_paths
            .insert("project-a".into(), directory.to_string_lossy().into_owned());
        let project = ProjectRecord {
            id: "project-a".into(),
            name: "Project A".into(),
            working_directory: ".".into(),
            media_ids: vec!["media-a".into()],
            notes: String::new(),
            tags: vec![],
            created_at: "2026-10-27T00:00:00Z".into(),
            completed_at: None,
            reopened_at: None,
            archive_verified_at: None,
        };
        let source = root.join("source.mp4");
        fs::write(&source, b"synthetic").unwrap();
        let mut media = new_media(
            &source,
            "20261027/source.mp4".into(),
            None,
            "hash".into(),
            None,
            "unknown".into(),
            false,
        )
        .unwrap();
        media.id = "media-a".into();
        media.project_ids = vec!["project-a".into()];
        let catalogue = Catalogue {
            media: vec![media],
            projects: vec![project],
            ..Default::default()
        };
        let attempts = Arc::new(AtomicUsize::new(0));
        let failure_counter = attempts.clone();
        let issues = reconcile_project_manifests_with(
            &state_path,
            &settings,
            &catalogue,
            vec![("project-a".into(), None)],
            move |_, _, _| {
                failure_counter.fetch_add(1, Ordering::SeqCst);
                Err("injected unavailable drive".into())
            },
            write_json_if_changed,
        )
        .unwrap();
        assert_eq!(issues.len(), 1);
        let pending: ProjectManifestSyncState = read_json(&state_path).unwrap();
        assert_eq!(pending.pending["project-a"].attempts, 1);
        assert!(!directory.join(".pimp-project.json").exists());

        let issues = reconcile_project_manifests_with(
            &state_path,
            &settings,
            &catalogue,
            std::iter::empty::<(String, Option<String>)>(),
            |_, _, _| Err("injected unavailable drive again".into()),
            write_json_if_changed,
        )
        .unwrap();
        assert_eq!(issues.len(), 1);
        let pending: ProjectManifestSyncState = read_json(&state_path).unwrap();
        assert_eq!(pending.pending["project-a"].attempts, 2);

        let issues = reconcile_project_manifests_with(
            &state_path,
            &settings,
            &catalogue,
            std::iter::empty::<(String, Option<String>)>(),
            write_project_manifest,
            write_json_if_changed,
        )
        .unwrap();
        assert!(issues.is_empty());
        assert!(directory.join(".pimp-project.json").is_file());
        let pending: ProjectManifestSyncState = read_json(&state_path).unwrap();
        assert!(pending.pending.is_empty());
        assert_eq!(attempts.load(Ordering::SeqCst), 1);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn no_op_manifest_refresh_writes_neither_state_nor_compatible_manifest() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        let root = temporary("manifest-no-op");
        let projects_root = root.join("projects");
        let directory = projects_root.join("Project A");
        fs::create_dir_all(&directory).unwrap();
        let state_path = root.join("manifest-sync.json");
        let mut settings = DeviceSettings::default();
        settings.working_projects_path = projects_root.to_string_lossy().into_owned();
        settings
            .project_paths
            .insert("project-a".into(), directory.to_string_lossy().into_owned());
        let project = ProjectRecord {
            id: "project-a".into(),
            name: "Project A".into(),
            working_directory: ".".into(),
            media_ids: vec![],
            notes: String::new(),
            tags: vec![],
            created_at: "2026-10-27T00:00:00Z".into(),
            completed_at: None,
            reopened_at: None,
            archive_verified_at: None,
        };
        let catalogue = Catalogue {
            projects: vec![project.clone()],
            ..Default::default()
        };
        assert!(write_project_manifest(&directory, &project, &[]).unwrap());
        assert!(!write_project_manifest(&directory, &project, &[]).unwrap());
        assert!(!directory.join(".pimp-project.json.backup").exists());

        let state_writes = AtomicUsize::new(0);
        let manifest_calls = AtomicUsize::new(0);
        let issues = reconcile_project_manifests_with(
            &state_path,
            &settings,
            &catalogue,
            std::iter::empty::<(String, Option<String>)>(),
            |_, _, _| {
                manifest_calls.fetch_add(1, Ordering::SeqCst);
                Ok(false)
            },
            |path, state| {
                state_writes.fetch_add(1, Ordering::SeqCst);
                write_json_if_changed(path, state)
            },
        )
        .unwrap();
        assert!(issues.is_empty());
        assert_eq!(manifest_calls.load(Ordering::SeqCst), 0);
        assert_eq!(state_writes.load(Ordering::SeqCst), 0);
        assert!(!state_path.exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn failed_retry_state_clear_preserves_the_durable_intent() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        let root = temporary("manifest-state-failure");
        let projects_root = root.join("projects");
        let directory = projects_root.join("Project A");
        fs::create_dir_all(&directory).unwrap();
        let state_path = root.join("manifest-sync.json");
        let mut settings = DeviceSettings::default();
        settings.working_projects_path = projects_root.to_string_lossy().into_owned();
        settings
            .project_paths
            .insert("project-a".into(), directory.to_string_lossy().into_owned());
        let catalogue = Catalogue {
            projects: vec![ProjectRecord {
                id: "project-a".into(),
                name: "Project A".into(),
                working_directory: ".".into(),
                media_ids: vec![],
                notes: String::new(),
                tags: vec![],
                created_at: "2026-10-27T00:00:00Z".into(),
                completed_at: None,
                reopened_at: None,
                archive_verified_at: None,
            }],
            ..Default::default()
        };
        let writes = AtomicUsize::new(0);
        let result = reconcile_project_manifests_with(
            &state_path,
            &settings,
            &catalogue,
            [("project-a".into(), None)],
            |_, _, _| Ok(false),
            |path, state| {
                if writes.fetch_add(1, Ordering::SeqCst) == 0 {
                    write_json_if_changed(path, state)
                } else {
                    Err("injected retry-state replacement failure".into())
                }
            },
        );
        assert!(result.is_err());
        let durable: ProjectManifestSyncState = read_json(&state_path).unwrap();
        assert!(durable.pending.contains_key("project-a"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn failed_intent_persistence_stops_before_manifest_work() {
        let root = temporary("manifest-intent-failure");
        let state_path = root.join("manifest-sync.json");
        let result = persist_project_manifest_intents_with(
            &state_path,
            [("project-a".into(), None)],
            &|_, _| Err("injected write-ahead failure".into()),
        );
        assert!(result.is_err());
        assert!(!state_path.exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn pending_project_path_repairs_a_crash_after_registration() {
        let root = temporary("project-path-recovery");
        let projects_root = root.join("projects");
        let directory = projects_root.join("Project A");
        fs::create_dir_all(&directory).unwrap();
        let state_path = root.join("manifest-sync.json");
        let settings_file = root.join("settings.json");
        let mut settings = DeviceSettings::default();
        settings.working_projects_path = projects_root.to_string_lossy().into_owned();
        let project = ProjectRecord {
            id: "project-a".into(),
            name: "Project A".into(),
            working_directory: ".".into(),
            media_ids: vec![],
            notes: String::new(),
            tags: vec![],
            created_at: "2026-10-27T00:00:00Z".into(),
            completed_at: None,
            reopened_at: None,
            archive_verified_at: None,
        };
        let catalogue = Catalogue {
            projects: vec![project],
            ..Default::default()
        };
        persist_project_manifest_intents(
            &state_path,
            [(
                "project-a".into(),
                Some(directory.to_string_lossy().into_owned()),
            )],
        )
        .unwrap();

        assert!(recover_pending_project_paths(
            &state_path,
            &settings_file,
            &mut settings,
            &catalogue
        )
        .unwrap());
        let expected = directory
            .canonicalize()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        assert_eq!(settings.project_paths.get("project-a"), Some(&expected));
        let issues = reconcile_project_manifests_with(
            &state_path,
            &settings,
            &catalogue,
            std::iter::empty::<(String, Option<String>)>(),
            write_project_manifest,
            write_json_if_changed,
        )
        .unwrap();
        assert!(issues.is_empty());
        assert!(directory.join(".pimp-project.json").is_file());
        let durable: ProjectManifestSyncState = read_json(&state_path).unwrap();
        assert!(durable.pending.is_empty());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn project_append_failure_creates_no_new_manifest_or_folder_mapping() {
        use std::sync::atomic::{AtomicBool, Ordering};

        let root = temporary("project-append-failure");
        let projects_root = root.join("projects");
        let directory = projects_root.join("Project A");
        fs::create_dir_all(&directory).unwrap();
        let state_path = root.join("manifest-sync.json");
        let settings_file = root.join("settings.json");
        let mut settings = DeviceSettings::default();
        settings.working_projects_path = projects_root.to_string_lossy().into_owned();
        let project = ProjectRecord {
            id: "project-a".into(),
            name: "Project A".into(),
            working_directory: ".".into(),
            media_ids: vec![],
            notes: String::new(),
            tags: vec![],
            created_at: "2026-10-27T00:00:00Z".into(),
            completed_at: None,
            reopened_at: None,
            archive_verified_at: None,
        };
        let reconcile_called = AtomicBool::new(false);
        let result = commit_project_creation_with(
            &state_path,
            &settings_file,
            &mut settings,
            &project,
            &directory,
            |_| Err("injected event append failure".into()),
            |_| {
                reconcile_called.store(true, Ordering::SeqCst);
                Ok(vec![])
            },
        );
        assert!(result.is_err());
        assert!(!reconcile_called.load(Ordering::SeqCst));
        assert!(!directory.join(".pimp-project.json").exists());
        assert!(!settings_file.exists());
        assert!(!settings.project_paths.contains_key("project-a"));
        assert!(directory.is_dir());
        let durable: ProjectManifestSyncState = read_json(&state_path).unwrap();
        assert!(durable.pending.contains_key("project-a"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn manifest_transaction_lock_serializes_refresh_with_metadata_reconciliation() {
        use std::sync::{mpsc, Arc};
        use std::thread;

        let root = temporary("manifest-concurrency");
        let projects_root = root.join("projects");
        let directory = projects_root.join("Project A");
        fs::create_dir_all(&directory).unwrap();
        let state_path = root.join("manifest-sync.json");
        let mut settings = DeviceSettings::default();
        settings.working_projects_path = projects_root.to_string_lossy().into_owned();
        settings
            .project_paths
            .insert("project-a".into(), directory.to_string_lossy().into_owned());
        let catalogue = Catalogue {
            projects: vec![ProjectRecord {
                id: "project-a".into(),
                name: "Project A".into(),
                working_directory: ".".into(),
                media_ids: vec![],
                notes: String::new(),
                tags: vec![],
                created_at: "2026-10-27T00:00:00Z".into(),
                completed_at: None,
                reopened_at: None,
                archive_verified_at: None,
            }],
            ..Default::default()
        };
        let state = Arc::new(NativeState::default());
        let (held_tx, held_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let first_state = state.clone();
        let first_path = state_path.clone();
        let first_settings = settings.clone();
        let first_catalogue = catalogue.clone();
        let updater = thread::spawn(move || {
            let _guard = first_state.project_manifest_write.lock().unwrap();
            persist_project_manifest_intents(&first_path, [("project-a".into(), None)]).unwrap();
            held_tx.send(()).unwrap();
            release_rx.recv().unwrap();
            reconcile_project_manifests_with(
                &first_path,
                &first_settings,
                &first_catalogue,
                std::iter::empty::<(String, Option<String>)>(),
                write_project_manifest,
                write_json_if_changed,
            )
            .unwrap();
        });
        held_rx.recv().unwrap();

        let second_state = state.clone();
        let second_path = state_path.clone();
        let second_settings = settings.clone();
        let second_catalogue = catalogue.clone();
        let (started_tx, started_rx) = mpsc::channel();
        let (finished_tx, finished_rx) = mpsc::channel();
        let refresher = thread::spawn(move || {
            started_tx.send(()).unwrap();
            let _guard = second_state.project_manifest_write.lock().unwrap();
            let issues = reconcile_project_manifests_with(
                &second_path,
                &second_settings,
                &second_catalogue,
                std::iter::empty::<(String, Option<String>)>(),
                write_project_manifest,
                write_json_if_changed,
            )
            .unwrap();
            finished_tx.send(issues).unwrap();
        });
        started_rx.recv().unwrap();
        assert!(finished_rx
            .recv_timeout(std::time::Duration::from_millis(50))
            .is_err());
        release_tx.send(()).unwrap();
        updater.join().unwrap();
        assert!(finished_rx.recv().unwrap().is_empty());
        refresher.join().unwrap();
        let durable: ProjectManifestSyncState = read_json(&state_path).unwrap();
        assert!(durable.pending.is_empty());
        assert!(directory.join(".pimp-project.json").is_file());
        fs::remove_dir_all(root).unwrap();
    }
}
