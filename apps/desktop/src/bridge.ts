import { convertFileSrc, invoke, isTauri } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import { getCurrentWebview } from '@tauri-apps/api/webview';
import { open, save } from '@tauri-apps/plugin-dialog';

export type DateMode = 'today' | 'original-file-dates';
export type FolderDateDisplay =
  'original' | 'readable' | 'long' | 'numeric' | 'iso';
export type ThumbnailHoldFrame =
  | 'first'
  | '10-percent'
  | '20-percent'
  | 'middle'
  | '80-percent'
  | 'last'
  | 'last-hovered';
export type PreviewPreloading =
  'off' | 'hovered' | 'visible' | 'visible-nearby' | 'idle';
export interface DeviceSettings {
  deviceId: string;
  masterBinPath: string;
  workingProjectsPath: string;
  catalogueInMasterBin: boolean;
  sharedCataloguePath: string;
  thumbnailCachePath: string;
  thumbnailCacheLimitBytes: number;
  hoverPreviewsEnabled: boolean;
  previewCacheLimitBytes: number;
  playbackProxyCacheLimitBytes: number;
  thumbnailHoldFrame: ThumbnailHoldFrame;
  previewPreloading: PreviewPreloading;
  previewRamCacheLimitBytes: number;
  ingestDateOrganization: DateMode;
  dateFolderPattern: string;
  initializedCataloguePath: string;
  projectPaths: Record<string, string>;
  startWithWindows: boolean;
  closeToTray: boolean;
  startupPage: 'Ingest' | 'Library' | 'Projects' | 'Archive';
  checkForUpdates: boolean;
  updateChannel: 'development' | 'stable';
  theme:
    | 'graphite'
    | 'adobe-dark'
    | 'light'
    | 'midnight'
    | 'system'
    | 'high-contrast';
  density: 'comfortable' | 'compact';
  folderDateDisplay?: FolderDateDisplay;
  libraryThumbnailWidth: number;
  showAttachedAudioSeparately: boolean;
  sidebarCollapsed?: boolean;
  libraryFolderSort?:
    | 'newest'
    | 'oldest'
    | 'name-asc'
    | 'name-desc'
    | 'most-recordings'
    | 'fewest-recordings'
    | 'custom';
  libraryFolderOrder?: string[];
  libraryMediaSort?:
    | 'ingested-newest'
    | 'ingested-oldest'
    | 'recorded-newest'
    | 'recorded-oldest'
    | 'filename-asc'
    | 'filename-desc';
  sdGrabberEnabled: boolean;
  sdGrabberAutoDetect: boolean;
  sdGrabberExtensions: string[];
  sdGrabberSearchSubfolders: boolean;
  sdGrabberRememberDevices: boolean;
  sdGrabberRecognizedDeviceIds: string[];
  resourceProfile: 'quiet' | 'balanced' | 'performance';
  gentleScanning: boolean;
  increaseProcessingWhileIdle: boolean;
  resourceIdleDelayMinutes: number;
  backgroundProcessingPaused: boolean;
  temporaryStorageMediaIds?: string[];
  externalStorageRegistrations?: ExternalStorageRegistration[];
}
export interface AppInfo {
  version: string;
  displayVersion: string;
  buildCommit: string;
  edition: string;
  releaseClassification: 'Development' | 'Stable';
  releaseDate: string;
}
export interface UpdaterConfiguration {
  configured: boolean;
  channel: 'Development' | 'Stable';
  endpoint: string;
  target: 'development-channel' | 'stable-channel';
  reason?: string;
}

export interface NativeDragThreshold {
  horizontal: number;
  vertical: number;
}

export interface PremiereChoice {
  fileName: string;
  token: string;
}
export interface PremiereChoiceGroup {
  folder: string;
  options: PremiereChoice[];
}
export interface ReturnedProjectDiscoveryResult {
  primaryChoices?: PremiereChoiceGroup[];
  foldersInspected: number;
  manifestsFound: number;
  primaryProjectsFound?: number;
  projectsRegistered?: number;
  reassociated: number;
  metadataRestored: number;
  conflicts: number;
  issues: string[];
  cancelled: boolean;
}
export interface ArchiveCheck {
  relativeMatches: string[];
  outsideProject: string[];
  absoluteLocal: string[];
}
export interface ProjectFinalizationReport {
  coverage?: {
    archiveCheck?: ArchiveCheck;
    mainPremiereProject: string | null;
    uncollected: { mediaId: string; masterRelativePath: string }[];
    bytesHashed: number;
    reusedMatches: number;
  };
  projectId: string;
  generatedAt: string;
  collectedRecordings: Array<{
    mediaId: string;
    projectRelativePath: string;
    masterRelativePath: string;
    sha256: string;
    sizeBytes: number;
    projectFileModifiedMillis?: number;
    projectFileIdentity: string;
  }>;
  unresolvedDependencies: string[];
  missingFiles: string[];
  sharedWithUnfinishedProjects: Array<{
    mediaId: string;
    unfinishedProjectIds: string[];
  }>;
  issues: string[];
  premiereEvidenceState:
    'current' | 'incomplete' | 'stale' | 'missing' | 'unsupported';
  archiveComplete: false;
}
export interface ProjectCompletionOutcome {
  project: ProjectRecord;
  report: ProjectFinalizationReport;
  portableMetadataPath: string;
}
export interface ProjectUsageEvidence {
  projectId: string;
  mediaId: string;
  category?: 'unverified' | 'imported' | 'timeline';
  historical: boolean;
  uncertain: boolean;
}

export type NativeDragOutcome = 'dropped' | 'cancelled' | 'rejected';
export interface MediaItem {
  id: string;
  relativePath: string;
  sourceRelativePath?: string;
  originalFilename: string;
  sha256: string;
  captureDate?: string;
  captureDateProvenance: 'embedded' | 'filesystem' | 'unknown';
  ingestDate: string;
  fileType: string;
  tags: string[];
  projectIds: string[];
  notes: string;
  favourite?: boolean;
  technical: {
    sizeBytes: number;
    durationSeconds?: number;
    width?: number;
    height?: number;
    codec?: string;
    frameRate?: number;
    hasAudio?: boolean;
  };
  thumbnailPath?: string;
  attachedAudioId?: string;
  available: boolean;
  needsReview: boolean;
  observedSize?: number;
  observedModifiedMillis?: number;
  integrityByDevice?: Record<
    string,
    {
      observedSize: number;
      observedModifiedMillis?: number;
      observedSha256?: string;
      needsReview: boolean;
      observedAt?: string;
      verificationMethod?: 'fast' | 'deep' | 'selective-deep' | string;
    }
  >;
}
export interface RelocationMatch {
  mediaId: string;
  previousRelativePath: string;
  candidateRelativePath?: string;
  originalFilename: string;
  status: 'exact' | 'unresolved' | 'ambiguous' | 'mismatched';
  detail: string;
}
export interface RelocationReview {
  searchedDestination?: string;
  matches: RelocationMatch[];
  exact: number;
  unresolved: number;
  ambiguous: number;
  mismatched: number;
}
export interface ProjectRecord {
  id: string;
  name: string;
  workingDirectory: string;
  mediaIds: string[];
  notes: string;
  tags: string[];
  createdAt: string;
  completedAt?: string;
  reopenedAt?: string;
  archiveVerifiedAt?: string;
}
export interface ProjectAsset {
  relativePath: string;
  name: string;
  category:
    | 'premiere-project'
    | 'premiere-auto-save'
    | 'video'
    | 'audio-music'
    | 'images-graphics'
    | 'exports'
    | 'notes-documentation'
    | 'other';
  sizeBytes: number;
  modifiedAt?: string;
}
export interface ProjectInventory {
  savedFinalization?: ProjectFinalizationReport | null;
  savedFinalizationError?: string | null;
  projectId: string;
  rootPath: string;
  itemCount: number;
  sizeBytes: number;
  mainPremiereProject?: string | null;
  premiereChoices?: PremiereChoice[];
  scannedAt: string;
  items: ProjectAsset[];
  premiereIndex?: {
    parserVersion: string;
    sourceRelativePath: string;
    sourceFingerprint: string;
    sourceModifiedMillis: number;
    indexedAt: string;
    status: 'supported' | 'partial' | 'unsupported';
    formatVersion?: string;
    mediaReferences: Array<{
      path: string;
      evidence:
        | 'imported-into-saved-project'
        | 'used-in-saved-timeline'
        | 'historical-reference-supported'
        | 'unclassified-project-reference'
        | 'previously-referenced-in-saved-project';
      mediaId?: string;
      location?:
        | 'master-bin'
        | 'project-local'
        | 'external-shared'
        | 'missing'
        | 'unclassified';
      sequenceIds: string[];
      timelinePlacements: number;
    }>;
    sequences: Array<{
      id: string;
      name: string;
      nested: boolean;
      mediaPaths: string[];
      timelinePlacements: number;
    }>;
    bins: string[];
    issues: string[];
  };
}
export interface BackupAsset {
  relativePath: string;
  sizeBytes: number;
  sha256: string;
  modifiedMillis?: number;
  objectRelativePath?: string;
}
export interface BackupManifest {
  schemaVersion: number;
  backupId: string;
  projectId: string;
  createdAt: string;
  sourceFileCount: number;
  sourceBytes: number;
  collectionComplete: boolean;
  backupKind?: string;
  parentBackupId?: string;
  assets: BackupAsset[];
}
export type BackupJobState =
  | 'prepared'
  | 'copying'
  | 'verifying'
  | 'verified'
  | 'interrupted'
  | 'cancelled'
  | 'failed'
  | 'needs-attention';
export interface BackupJob {
  schemaVersion: number;
  id: string;
  projectId: string;
  projectName: string;
  sourceRoot: string;
  destinationRoot: string;
  generationPath: string;
  generationRelativePath: string;
  destinationVolumeId: string;
  state: BackupJobState;
  createdAt: string;
  updatedAt: string;
  filesCompleted: number;
  bytesCompleted: number;
  currentFile?: string;
  error?: string;
  filesReused?: number;
  bytesReused?: number;
  manifest: BackupManifest;
}
export interface RestoreTestResult {
  backupId: string;
  projectCount: number;
  projects: {
    projectFile: string;
    findings: {
      check: ArchiveCheck;
      missing: string[];
      unresolved: string[];
      issues: string[];
    };
  }[];
  restorePath: string;
  filesVerified: number;
  bytesVerified: number;
  verifiedAt: string;
}
export interface BackupDiscoveryResult {
  root: string;
  manifestsInspected: number;
  registered: number;
  alreadyRegistered: number;
  issues: string[];
}
export interface ProjectAnalysisReview {
  projectId: string;
  token: string;
  recoverable: number;
  alreadyLocal: number;
  missing: number;
  changed: number;
  uncollected: number;
  conflicts: number;
  matchingJobs: number;
}

export interface AnalysisResult {
  schemaVersion: 1;
  id: string;
  mediaId: string;
  contentSha256: string;
  configurationHash: string;
  startedAt: string;
  completedAt: string;
  provenance: {
    pipeline: string;
    pipelineVersion: string;
    modelId: string;
    modelVersion: string;
    runtime: string;
    configuration: Record<string, unknown>;
  };
  summary: string;
  transcript: Array<{
    startSeconds: number;
    endSeconds: number;
    text: string;
    speaker?: string;
    confidence?: number;
  }>;
  visualObservations: Array<{
    timestampSeconds: number;
    kind: string;
    label: string;
    confidence?: number;
    detail: string;
  }>;
  extensions: Record<string, unknown>;
}
export interface AudioSampleRequest {
  token: string;
  cursorMs: number;
}

export interface AudioTimingReport {
  token: string;
  sample?: {
    recordingStartMs: number;
    audioStartMs: number;
    sampleRate: number;
    pcm: string;
  };
  timeline: {
    streamIndex: number;
    recordingMs: number;
    audioMs: number;
    offsetMs: number;
    recordingStartMs: number;
    audioStartMs: number;
    overlapMs: number;
  };
  codec: string;
  channels: number;
  sampleRate: number;
  basis: 'assumed' | 'manual' | 'embedded' | 'audio';
}

export interface ProcessingRequest {
  mediaId: string;
  contentSha256: string;
  configuration: ProcessingConfiguration;
}
export interface ProcessingConfiguration {
  audioInput?: { mediaId: string; contentSha256: string; offsetMs?: number };
  schemaVersion: 1;
  execution: 'local-only';
  transcript: boolean;
  visualObservations: boolean;
}
export interface ProcessingJob {
  configuration?: ProcessingConfiguration;
  schemaVersion: 1;
  id: string;
  mediaId: string;
  contentSha256: string;
  configurationHash: string;
  state:
    | 'queued'
    | 'running'
    | 'paused'
    | 'interrupted'
    | 'failed'
    | 'cancelled'
    | 'completed';
  stage: string;
  progress: number;
  attempt: number;
  queuedAt: string;
  updatedAt: string;
  startedAt?: string;
  completedAt?: string;
  resultId?: string;
  error?: string;
}
export interface ExternalStorageRegistration {
  backupId: string;
  projectId: string;
  generationPath: string;
  destinationVolumeId: string;
  manifestSha256: string;
  verifiedAt: string;
  mediaIds: string[];
}
export interface ProjectArchiveRecoveryOutcome {
  recoveredMedia: number;
  derivativesRestored: number;
  issues: string[];
}
export interface ArchiveRestoreFile {
  mediaId: string;
  sourceRelativePath: string;
  destinationRelativePath: string;
  sizeBytes: number;
  sha256: string;
  state:
    | 'queued'
    | 'copying'
    | 'verifying'
    | 'restored'
    | 'already-restored'
    | 'cancelled'
    | 'needs-attention';
  detail?: string;
}
export interface ArchiveRestoreJob {
  schemaVersion: number;
  id: string;
  backupId: string;
  projectId: string;
  state:
    | 'queued'
    | 'copying'
    | 'verifying'
    | 'completed'
    | 'cancelled'
    | 'interrupted'
    | 'needs-attention';
  createdAt: string;
  updatedAt: string;
  filesCompleted: number;
  bytesCompleted: number;
  bytesTotal: number;
  files: ArchiveRestoreFile[];
  issues: string[];
}
export interface HoverPreview {
  mediaId: string;
  durationSeconds: number;
  frameTimes: number[];
  frames: string[];
}
export interface Catalogue {
  media: MediaItem[];
  projects: ProjectRecord[];
  updatedAt: string;
  conflicts?: Array<{
    entityId: string;
    field: string;
    eventIds: string[];
    values: unknown[];
  }>;
  issues?: Array<{ code: string; source: string; detail: string }>;
}
export interface RescanResult {
  scanned: number;
  registered: number;
  relocated?: number;
  changed: number;
  pending: number;
  pendingDetails: PendingDiscoveryCounts;
  errors: number;
  bytesHashed?: number;
  full: boolean;
  completedAt: string;
}
export interface DuplicateSelection {
  sha256: string;
  sizeBytes: number;
  files: { mediaId: string; relativePath: string }[];
}

export interface DuplicateReport {
  mediaIds: string[];
  sha256: string;
  bytesChecked: number;
  checkedAt: string;
}

export interface PendingDiscoveryCounts {
  reasons?: {
    estimatedBytes: number;
    noLocalEvidence: number;
    registered: number;
    stale: number;
    mismatched: number;
    discovered: number;
    unresolved: number;
    deferred: number;
  };
  stabilizing: number;
  needsFullVerification: number;
  changedDuringScan: number;
}
export interface DiscoveryStatus {
  pendingOnly?: boolean;
  running: boolean;
  full: boolean;
  filesProcessed: number;
  totalFiles: number;
  registered: number;
  relocated?: number;
  changed: number;
  pending: number;
  pendingDetails: PendingDiscoveryCounts;
  errors: number;
  bytesHashed?: number;
  startedAt?: string;
  lastCompletedAt?: string;
}
export interface PendingVerificationItem {
  id: string;
  mediaId?: string;
  originalFilename: string;
  relativePath: string;
  available: boolean;
  classification:
    | 'verified'
    | 'snapshot-changed'
    | 'awaiting-verification'
    | 'stabilizing'
    | 'discovered-awaiting-verification'
    | 'missing-or-relocated'
    | 'awaiting-syncthing'
    | 'unavailable'
    | 'failed-verification';
  reason: string;
  evidenceObservedAt?: string;
  evidenceStatus: string;
  expectedSize?: number;
  observedSize?: number;
  selectable: boolean;
}
export interface MediaToolsStatus {
  ffmpegAvailable: boolean;
  ffprobeAvailable: boolean;
  ffmpegVersion?: string;
  ffprobeVersion?: string;
}
export interface IngestProgress {
  jobId: string;
  phase: string;
  currentFile: string;
  filesComplete: number;
  filesTotal: number;
  bytesComplete: number;
  bytesTotal: number;
  bytesPerSecond?: number;
  etaSeconds?: number;
}
export interface IngestResult {
  imported: MediaItem[];
  duplicates: string[];
  conflicts: { sourcePath: string; destinationPath: string; reason: string }[];
  unsupported: string[];
  failures: string[];
  cancelled: boolean;
}
export interface InventoryFile {
  sourcePath: string;
  sourceRelativePath: string;
  plannedRelativePath: string;
  sizeBytes: number;
  kind: 'video' | 'audio' | 'image' | 'camera-support' | 'unknown';
  analysisSupported: boolean;
  preserveHierarchy: boolean;
  disposition: 'new' | 'already-imported' | 'attention';
  existingRelativePath?: string;
  detail?: string;
}
export interface InventoryExclusion {
  path: string;
  reason: string;
  sizeBytes?: number;
}
export interface SourceInventory {
  planId: string;
  files: InventoryFile[];
  excluded: InventoryExclusion[];
  issues: string[];
  conflicts?: Array<{
    sourcePath: string;
    destinationPath: string;
    reason: string;
  }>;
  totalFileCount: number;
  totalBytes: number;
  copyFileCount: number;
  copyBytes: number;
  alreadyImportedFileCount: number;
  alreadyImportedBytes: number;
  attentionFileCount: number;
  attentionBytes: number;
}
export interface RemovableVolume {
  rootPath: string;
  label: string;
  identity: string;
  capacityBytes: number;
  availableBytes: number;
}
export interface BackgroundOperation {
  id: string;
  kind: string;
  title: string;
  state:
    'queued' | 'running' | 'cancelling' | 'completed' | 'cancelled' | 'failed';
  stage: string;
  currentItem?: string;
  completedItems: number;
  totalItems?: number;
  bytesCompleted: number;
  bytesTotal?: number;
  counts: {
    newFiles: number;
    duplicateFiles: number;
    attentionFiles: number;
    failedFiles: number;
    attemptedFiles: number;
    existingFiles: number;
    pendingFiles: number;
  };
  cancellable: boolean;
  pausable: boolean;
  retryable: boolean;
  error?: string;
  startedAt: string;
  updatedAt: string;
}
export interface ResourceGovernorStatus {
  profile: 'quiet' | 'balanced' | 'performance';
  idleBoostActive: boolean;
  backgroundPaused: boolean;
  shutdown: boolean;
  activeBackgroundWorkers: number;
  queuedWorkers: number;
  averageWaitMillis: number;
  volumes: Array<{
    volumeId: string;
    activeReaders: number;
    activeWriters: number;
    bytesRead: number;
    bytesWritten: number;
    observedBytesPerSecond?: number;
    completedOperations: number;
    ioErrors: number;
    backingOff: boolean;
  }>;
  waiting: Array<{
    operation: string;
    priority: number;
    waitMillis: number;
    reason: string;
    volumeIds: string[];
  }>;
  recentErrors: string[];
  systemActivity: {
    inputIdleSeconds?: number;
    cpuLoadPercent?: number;
    availableMemoryBytes?: number;
    idleBoostEligible: boolean;
    reason: string;
  };
}
export type IngestJobState =
  | 'queued'
  | 'copying'
  | 'verifying'
  | 'completed'
  | 'failed'
  | 'cancelled'
  | 'interrupted'
  | 'paused'
  | 'reconciling'
  | 'cleanup-revalidating'
  | 'removing'
  | 'needs-attention';
export interface ProvisionalMetadata {
  tags: string[];
  projectIds: string[];
  notes: string;
  favourite: boolean;
  editedFields?: string[];
}
export type ProvisionalMetadataPatch = Partial<
  Pick<ProvisionalMetadata, 'tags' | 'projectIds' | 'notes' | 'favourite'>
>;
export interface IngestJobFile {
  id: string;
  mediaId: string;
  sourcePath: string;
  sourceRelativePath?: string;
  destinationPath: string;
  relativePath: string;
  originalFilename: string;
  sizeBytes: number;
  bytesTransferred: number;
  state: IngestJobState;
  error?: string;
  metadata: ProvisionalMetadata;
  pendingMetadata?: ProvisionalMetadata;
  metadataError?: string;
  verificationMethod?: 'fast' | 'deep';
  sourceBytesRead?: number;
  destinationBytesWritten?: number;
  destinationBytesRead?: number;
  copyDurationMillis?: number;
  verificationDurationMillis?: number;
  sourceRootPath?: string;
  mediaKind?: string;
  verifiedSha256?: string;
  sourceFileIdentity?: string;
  destinationFileIdentity?: string;
  destinationModifiedMillis?: number;
  destinationVolumeIdentity?: string;
  destinationContentVerified?: boolean;
  cleanupSourceBytesRead?: number;
  cleanupDestinationBytesRead?: number;
  cleanupState?: string;
  cleanupIntentId?: string;
  cleanupDetail?: string;
}
export interface CleanupIssue {
  fileId?: string;
  sourcePath: string;
  destinationPath?: string;
  expected: string;
  observed: string;
  reason: string;
  action: string;
}
export interface IngestJob {
  schemaVersion: number;
  id: string;
  approvedPlanId?: string;
  state: IngestJobState;
  createdAt: string;
  updatedAt: string;
  batchTimestamp: string;
  dateOverride?: string;
  verificationMode?: 'fast' | 'deep';
  files: IngestJobFile[];
  unsupported: string[];
  failures: string[];
  inventoryExcluded?: InventoryExclusion[];
  inventoryIssues?: string[];
  inventoryTotalFileCount?: number;
  inventoryTotalBytes?: number;
  currentFile?: string;
  bytesTotal: number;
  bytesTransferred: number;
  filesCompleted: number;
  cleanupRequested?: boolean;
  cleanupAuthorizationRevision?: number;
  cleanupAuthorizationLockedRevision?: number | null;
  cleanupState?: string;
  cleanupIssues?: CleanupIssue[];
  cleanupScopeComplete?: boolean;
  cleanupReportPath?: string;
}
export interface CleanupAcceptancePreparation {
  sourcePath: string;
  fixtureId: string;
  manifestPath: string;
  settings: DeviceSettings;
}

export const nativeAvailable = () => isTauri();
export const emptySettings = (): DeviceSettings => ({
  deviceId: '',
  masterBinPath: '',
  workingProjectsPath: '',
  catalogueInMasterBin: true,
  sharedCataloguePath: '',
  thumbnailCachePath: '',
  thumbnailCacheLimitBytes: 2 * 1024 * 1024 * 1024,
  hoverPreviewsEnabled: true,
  previewCacheLimitBytes: 512 * 1024 * 1024,
  playbackProxyCacheLimitBytes: 2 * 1024 * 1024 * 1024,
  thumbnailHoldFrame: 'first',
  previewPreloading: 'visible-nearby',
  previewRamCacheLimitBytes: 0,
  ingestDateOrganization: 'today',
  dateFolderPattern: 'yyyymmdd',
  initializedCataloguePath: '',
  projectPaths: {},
  startWithWindows: false,
  closeToTray: true,
  startupPage: 'Library',
  checkForUpdates: true,
  updateChannel: 'development',
  theme: 'graphite',
  density: 'comfortable',
  folderDateDisplay: 'original',
  libraryThumbnailWidth: 240,
  showAttachedAudioSeparately: false,
  sidebarCollapsed: false,
  libraryFolderSort: 'newest',
  libraryFolderOrder: [],
  sdGrabberEnabled: true,
  sdGrabberAutoDetect: true,
  sdGrabberExtensions: ['mp4', 'wav'],
  sdGrabberSearchSubfolders: true,
  sdGrabberRememberDevices: true,
  sdGrabberRecognizedDeviceIds: [],
  resourceProfile: 'balanced',
  gentleScanning: true,
  increaseProcessingWhileIdle: true,
  resourceIdleDelayMinutes: 10,
  backgroundProcessingPaused: false,
  temporaryStorageMediaIds: [],
  externalStorageRegistrations: [],
});
export const emptyCatalogue = (): Catalogue => ({
  media: [],
  projects: [],
  updatedAt: '',
});

export const desktopBridge = {
  loadSettings: () => invoke<DeviceSettings>('load_settings'),
  saveSettings: (settings: DeviceSettings) =>
    invoke<DeviceSettings>('save_settings', { settings }),
  loadCatalogue: () => invoke<Catalogue>('load_catalogue'),
  catalogueSignature: () => invoke<string>('catalogue_signature'),
  chooseFiles: async () => {
    const value = await open({
      multiple: true,
      directory: false,
      filters: [
        {
          name: 'Camera media',
          extensions: [
            'mp4',
            'mov',
            'm4v',
            'mxf',
            'h264',
            'h265',
            'hevc',
            'mts',
            'm2ts',
            'avi',
            'r3d',
            'braw',
            'wav',
            'bwf',
            'aif',
            'aiff',
            'mp3',
            'm4a',
            'jpg',
            'jpeg',
            'png',
            'tif',
            'tiff',
            'dng',
            'arw',
            'cr2',
            'cr3',
          ],
        },
      ],
    });
    return value ? (Array.isArray(value) ? value : [value]) : [];
  },
  chooseFolder: async () => {
    const value = await open({ multiple: false, directory: true });
    return typeof value === 'string' ? value : undefined;
  },
  cleanupAcceptanceMode: () => invoke<boolean>('cleanup_acceptance_mode'),
  prepareCleanupAcceptanceFixture: (selectedPath: string) =>
    invoke<CleanupAcceptancePreparation>('prepare_cleanup_acceptance_fixture', {
      selectedPath,
    }),
  chooseCleanupAcceptanceReportDestination: () =>
    save({
      defaultPath: 'kairix-pimp-cleanup-acceptance-report.json',
      filters: [
        { name: 'Kairix PIMP cleanup acceptance report', extensions: ['json'] },
      ],
    }),
  exportCleanupAcceptanceReport: (jobId: string, destinationPath: string) =>
    invoke<void>('export_cleanup_acceptance_report', {
      jobId,
      destinationPath,
    }),
  inventorySources: (
    operationId: string,
    sources: string[],
    dateOverride?: string,
  ) =>
    invoke<SourceInventory>('inventory_sources', {
      operationId,
      sources,
      dateOverride,
    }),
  inventorySdCard: (
    operationId: string,
    sources: string[],
    dateOverride?: string,
  ) =>
    invoke<SourceInventory>('inventory_sd_card', {
      operationId,
      sources,
      dateOverride,
    }),
  cancelInventory: (operationId: string) =>
    invoke<void>('cancel_inventory', { operationId }),
  cancelBackgroundOperation: (operationId: string) =>
    invoke<void>('cancel_background_operation', { operationId }),
  listBackgroundOperations: () =>
    invoke<BackgroundOperation[]>('list_background_operations'),
  reapproveIngestDestinations: (
    planId: string,
    renamedDestinations: Record<string, string>,
  ) =>
    invoke<SourceInventory>('reapprove_ingest_destinations', {
      planId,
      renamedDestinations,
    }),
  replanIngestDestinations: (planId: string, dateOverride: string) =>
    invoke<SourceInventory>('replan_ingest_destinations', {
      planId,
      dateOverride,
    }),
  listRemovableVolumes: () =>
    invoke<RemovableVolume[]>('list_removable_volumes'),
  startIngest: (request: {
    jobId: string;
    sources: string[];
    dateOverride?: string;
    renamedDestinations?: Record<string, string>;
    batchTags?: string[];
    approvedPlanId: string;
    allowDuplicateCopies?: boolean;
    allowUnverifiedReimport?: boolean;
    verificationMode?: 'fast' | 'deep';
    cleanupRequested?: boolean;
  }) => invoke<IngestJob>('start_ingest', { request }),
  initializeIngestJobs: () => invoke<IngestJob[]>('initialize_ingest_jobs'),
  listIngestJobs: () => invoke<IngestJob[]>('list_ingest_jobs'),
  setIngestCleanupAuthorization: (
    jobId: string,
    expectedRevision: number,
    requested: boolean,
  ) =>
    invoke<IngestJob>('set_ingest_cleanup_authorization', {
      jobId,
      expectedRevision,
      requested,
    }),
  clearCompletedIngestJobs: (jobId?: string) =>
    invoke<IngestJob[]>('clear_completed_ingest_jobs', { jobId }),
  updateIngestFileMetadata: (
    jobId: string,
    fileId: string,
    patch: ProvisionalMetadataPatch,
  ) =>
    invoke<IngestJob>('update_ingest_file_metadata', {
      jobId,
      fileId,
      patch,
    }),
  pauseIngest: (jobId: string) => invoke<void>('pause_ingest', { jobId }),
  resumeIngest: (jobId: string) => invoke<void>('resume_ingest', { jobId }),
  retryIngest: (jobId: string) => invoke<void>('retry_ingest', { jobId }),
  cancelIngest: (jobId: string) => invoke<void>('cancel_ingest', { jobId }),
  refreshMediaAvailability: () => invoke<boolean>('refresh_media_availability'),
  discoverReturnedProjects: () =>
    invoke<ReturnedProjectDiscoveryResult>('discover_returned_projects'),
  listProjectUsageEvidence: () =>
    invoke<ProjectUsageEvidence[]>('list_project_usage_evidence'),
  getSavedProjectIndex: (projectId: string) =>
    invoke<NonNullable<ProjectInventory['premiereIndex']> | null>(
      'get_saved_project_index',
      { projectId },
    ),
  onProgress: (
    handler: (progress: IngestProgress) => void,
  ): Promise<UnlistenFn> =>
    listen<IngestProgress>('ingest-progress', (event) =>
      handler(event.payload),
    ),
  onIngestJobsChanged: (
    handler: (jobs: IngestJob[]) => void,
  ): Promise<UnlistenFn> =>
    listen<IngestJob[]>('ingest-jobs-changed', (event) =>
      handler(event.payload),
    ),
  onBackupJobsChanged: (
    handler: (jobs: BackupJob[]) => void,
  ): Promise<UnlistenFn> =>
    listen<BackupJob[]>('backup-jobs-changed', (event) =>
      handler(event.payload),
    ),
  onProcessingStateChanged: (
    handler: (jobs: ProcessingJob[]) => void,
  ): Promise<UnlistenFn> =>
    listen<ProcessingJob[]>('processing-state-changed', (event) =>
      handler(event.payload),
    ),
  onArchiveRestoreJobsChanged: (
    handler: (jobs: ArchiveRestoreJob[]) => void,
  ): Promise<UnlistenFn> =>
    listen<ArchiveRestoreJob[]>('archive-restore-jobs-changed', (event) =>
      handler(event.payload),
    ),
  onDiscoveryProgress: (
    handler: (status: DiscoveryStatus) => void,
  ): Promise<UnlistenFn> =>
    listen<DiscoveryStatus>('discovery-progress', (event) =>
      handler(event.payload),
    ),
  onCatalogueChanged: (handler: () => void): Promise<UnlistenFn> =>
    listen('catalogue-changed', handler),
  onFileDrop: (handler: (paths: string[]) => void): Promise<UnlistenFn> =>
    getCurrentWebview().onDragDropEvent((event) => {
      if (event.payload.type === 'drop') handler(event.payload.paths);
    }),
  updateMedia: (update: {
    mediaIds: string[];
    tags?: string[];
    projectIds?: string[];
    addTags?: string[];
    addProjectIds?: string[];
    removeTags?: string[];
    removeProjectIds?: string[];
    notes?: string;
    favourite?: boolean;
  }) => invoke<Catalogue>('update_media', { update }),
  updateProject: (update: {
    projectId: string;
    notes: string;
    tags: string[];
  }) => invoke<Catalogue>('update_project', { update }),
  createProject: (name: string, workingDirectory: string) =>
    invoke<ProjectRecord>('create_project', { name, workingDirectory }),
  retryProjectSynchronization: (projectId: string) =>
    invoke<NonNullable<Catalogue['issues']>>('retry_project_synchronization', {
      projectId,
    }),
  inventoryProject: (projectId: string) =>
    invoke<ProjectInventory>('inventory_project', { projectId }),
  reviewProjectFinalization: (projectId: string, checkArchive = false) =>
    invoke<ProjectFinalizationReport>('review_project_finalization', {
      projectId,
      checkArchive,
    }),
  setProjectCompletion: (projectId: string, completed: boolean) =>
    invoke<ProjectCompletionOutcome>('set_project_completion', {
      projectId,
      completed,
    }),
  cancelProjectFinalization: () => invoke<void>('cancel_project_finalization'),
  recoverProjectArchive: (projectId: string) =>
    invoke<ProjectArchiveRecoveryOutcome>('recover_project_archive', {
      projectId,
    }),
  initializeBackupJobs: () => invoke<BackupJob[]>('initialize_backup_jobs'),
  initializeArchiveRestoreJobs: () =>
    invoke<ArchiveRestoreJob[]>('initialize_archive_restore_jobs'),
  listArchiveRestoreJobs: () =>
    invoke<ArchiveRestoreJob[]>('list_archive_restore_jobs'),
  listBackupJobs: () => invoke<BackupJob[]>('list_backup_jobs'),
  reviewProjectAnalysis: (projectId: string) =>
    invoke<ProjectAnalysisReview>('review_project_analysis', { projectId }),
  recoverProjectAnalysis: (projectId: string, token: string) =>
    invoke<ProjectAnalysisReview>('recover_project_analysis', {
      projectId,
      token,
    }),
  initializeProcessingJobs: () =>
    invoke<ProcessingJob[]>('initialize_processing_jobs'),
  listProcessingJobs: () => invoke<ProcessingJob[]>('list_processing_jobs'),
  listAnalysisResults: () => invoke<AnalysisResult[]>('list_analysis_results'),
  checkAudioTiming: (
    request: ProcessingRequest,
    operationId: string,
    sample?: AudioSampleRequest,
  ) =>
    invoke<AudioTimingReport>('check_audio_timing', {
      request,
      operationId,
      sample: sample ?? null,
    }),
  cancelAudioTiming: (operationId: string) =>
    invoke<void>('cancel_audio_timing', { operationId }),
  enqueueProcessingJobs: (requests: ProcessingRequest[]) =>
    invoke<void>('enqueue_processing_jobs', { requests }),
  registerAnalysisResult: (result: AnalysisResult) =>
    invoke<AnalysisResult>('register_analysis_result', { result }),
  cancelProcessingJob: (jobId: string) =>
    invoke<ProcessingJob>('cancel_processing_job', { jobId }),
  pauseProcessingJob: (jobId: string) =>
    invoke<ProcessingJob>('pause_processing_job', { jobId }),
  retryProcessingJob: (jobId: string) =>
    invoke<ProcessingJob>('retry_processing_job', { jobId }),
  discoverBackupGenerations: (selectedRoot: string) =>
    invoke<BackupDiscoveryResult>('discover_backup_generations', {
      selectedRoot,
    }),
  startProjectBackup: (projectId: string, destinationRoot: string) =>
    invoke<BackupJob>('start_project_backup', {
      projectId,
      destinationRoot,
    }),
  retryProjectBackup: (jobId: string, destinationRoot?: string) =>
    invoke<BackupJob>('retry_project_backup', { jobId, destinationRoot }),
  cancelProjectBackup: (jobId: string) =>
    invoke<void>('cancel_project_backup', { jobId }),
  verifyProjectBackup: (jobId: string) =>
    invoke<BackupJob>('verify_project_backup', { jobId }),
  registerVerifiedExternalStorage: (jobId: string) =>
    invoke<ExternalStorageRegistration>('register_verified_external_storage', {
      jobId,
    }),
  restoreVerifiedArchive: (backupId: string) =>
    invoke<ArchiveRestoreJob>('restore_verified_archive', { backupId }),
  restoreReturnedProject: (projectId: string) =>
    invoke<ArchiveRestoreJob>('restore_returned_project', { projectId }),
  cancelArchiveRestore: (testJobId?: string) =>
    invoke<void>('cancel_archive_restore', { testJobId }),
  testProjectBackupRestore: (jobId: string, restoreRoot: string) =>
    invoke<RestoreTestResult>('test_project_backup_restore', {
      jobId,
      restoreRoot,
    }),
  openProjectFolder: (projectId: string) =>
    invoke<void>('open_project_folder', { projectId }),
  revealProjectAsset: (projectId: string, relativePath: string) =>
    invoke<void>('reveal_project_asset', { projectId, relativePath }),
  rescan: (full = false, pendingOnly = false) =>
    invoke<RescanResult>('rescan', { full, pendingOnly }),
  chooseMainPremiereProject: (
    projectId: string | null,
    folder: string | null,
    choiceId: string,
  ) =>
    invoke<string>('choose_main_premiere_project', {
      projectId,
      folder,
      choiceId,
    }),
  getDiscoveryStatus: () => invoke<DiscoveryStatus>('get_discovery_status'),
  getResourceGovernorStatus: () =>
    invoke<ResourceGovernorStatus>('get_resource_governor_status'),
  logUiError: (message: string) => invoke<void>('log_ui_error', { message }),
  logPlaybackEvent: (event: string, detail: string) =>
    invoke<void>('log_playback_event', { event, detail }),
  appInfo: () => invoke<AppInfo>('app_info'),
  updaterConfiguration: () =>
    invoke<UpdaterConfiguration>('updater_configuration'),
  beginUpdateInstallation: () => invoke<void>('begin_update_installation'),
  endUpdateInstallation: () => invoke<void>('end_update_installation'),
  openSupportLink: (
    destination:
      'github' | 'releases' | 'test-builds' | 'website' | 'coffee' | 'degoo',
  ) => invoke<void>('open_support_link', { destination }),
  openPublicReleaseInstaller: (url: string) =>
    invoke<void>('open_public_release_installer', { url }),
  openLogsFolder: () => invoke<void>('open_logs_folder'),
  verifyDuplicateGroup: (operationId: string, group: DuplicateSelection) =>
    invoke<DuplicateReport>('verify_duplicate_group', { operationId, group }),
  listPendingVerification: () =>
    invoke<PendingVerificationItem[]>('list_pending_verification'),
  verifyMediaIntegrity: (mediaId: string, operationId?: string) =>
    invoke<boolean>('verify_media_integrity', { mediaId, operationId }),
  finishIntegrityVerification: (operationId: string) =>
    invoke<void>('finish_integrity_verification', { operationId }),
  reviewMediaRelocation: (mediaIds: string[], selectedPath: string) =>
    invoke<RelocationReview>('review_media_relocation', {
      mediaIds,
      selectedPath,
    }),
  approveMediaRelocation: (
    approvals: Array<{ mediaId: string; relativePath: string }>,
  ) => invoke<number>('approve_media_relocation', { approvals }),
  enrichMedia: (explicitRequest = true) =>
    invoke<number>('enrich_media', { explicitRequest }),
  mediaToolsStatus: () => invoke<MediaToolsStatus>('media_tools_status'),
  resolveMediaPath: (mediaId: string) =>
    invoke<string>('resolve_media_path', { mediaId }),
  nativeDragThreshold: () =>
    invoke<NativeDragThreshold>('native_drag_threshold'),
  startNativeMediaDrag: (mediaIds: string[]) =>
    invoke<NativeDragOutcome>('start_native_media_drag', { mediaIds }),
  startNativeFolderDrag: (relativePath: string) =>
    invoke<NativeDragOutcome>('start_native_folder_drag', { relativePath }),
  resolveMediaPlaybackSource: async (mediaId: string) =>
    convertFileSrc(
      await invoke<string>('resolve_media_playback_source', { mediaId }),
    ),
  preparePlaybackProxy: async (mediaId: string) =>
    convertFileSrc(await invoke<string>('prepare_playback_proxy', { mediaId })),
  releasePlaybackProxy: (mediaId: string) =>
    invoke<void>('release_playback_proxy', { mediaId }),
  setMediaThumbnailFrame: async (mediaId: string, seconds: number) =>
    convertFileSrc(
      await invoke<string>('set_media_thumbnail_frame', { mediaId, seconds }),
    ),
  revealMediaInExplorer: (mediaId: string) =>
    invoke<void>('reveal_media_in_explorer', { mediaId }),
  revealIngestCleanupIssue: (
    jobId: string,
    fileId: string,
    target: 'source' | 'destination',
  ) =>
    invoke<void>('reveal_ingest_cleanup_issue', {
      jobId,
      fileId,
      target,
    }),
  openMediaFolder: (mediaId: string) =>
    invoke<void>('open_media_folder', { mediaId }),
  revealLibraryFolder: (relativePath: string) =>
    invoke<void>('reveal_library_folder', { relativePath }),
  loadThumbnail: (mediaId: string) =>
    invoke<string | null>('load_thumbnail', { mediaId }),
  loadThumbnailSources: async (mediaIds: string[]) => {
    const sources = await invoke<Record<string, string>>(
      'load_thumbnail_sources',
      { mediaIds },
    );
    return Object.fromEntries(
      Object.entries(sources).map(([mediaId, path]) => [
        mediaId,
        convertFileSrc(path),
      ]),
    );
  },
  prepareMediaThumbnail: async (mediaId: string) => {
    const path = await invoke<string | null>('prepare_media_thumbnail', {
      mediaId,
    });
    return path ? convertFileSrc(path) : undefined;
  },
  loadHoverPreviewStatuses: (mediaIds: string[]) =>
    invoke<string[]>('load_hover_preview_statuses', { mediaIds }),
  loadHoverPreview: async (mediaId: string) => {
    const preview = await invoke<HoverPreview>('load_hover_preview', {
      mediaId,
    });
    return {
      ...preview,
      frames: preview.frames.map((path) => convertFileSrc(path)),
    };
  },
  prepareHoverPreview: (mediaId: string) =>
    invoke<void>('prepare_hover_preview', { mediaId }),
  hoverPreviewCacheUsage: () => invoke<number>('hover_preview_cache_usage'),
  sharedHoverPreviewUsage: () => invoke<number>('shared_hover_preview_usage'),
  clearHoverPreviewCache: () => invoke<number>('clear_hover_preview_cache'),
  choosePremiereManifestDestination: () =>
    save({
      defaultPath: 'kairix-pimp-import.pimp-premiere.json',
      filters: [
        { name: 'Kairix PIMP Premiere manifest', extensions: ['json'] },
      ],
    }),
  exportPremiereManifest: (mediaIds: string[], destinationPath: string) =>
    invoke<number>('export_premiere_manifest', { mediaIds, destinationPath }),
};
