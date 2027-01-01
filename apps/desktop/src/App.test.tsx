// @vitest-environment jsdom
import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { Catalogue, DeviceSettings, IngestJob } from './bridge';
import { previewWorkQueue } from './preview-work-queue';
import { resetLastHoveredRatioMemoryCache } from './thumbnail-hold';

const mocks = vi.hoisted(() => ({
  native: true,
  settings: {
    deviceId: 'device-1',
    masterBinPath: 'C:\\Master',
    workingProjectsPath: 'C:\\Projects',
    catalogueInMasterBin: true,
    sharedCataloguePath: '',
    thumbnailCachePath: 'C:\\Cache',
    thumbnailCacheLimitBytes: 2147483648,
    hoverPreviewsEnabled: true,
    previewCacheLimitBytes: 536870912,
    playbackProxyCacheLimitBytes: 2147483648,
    thumbnailHoldFrame: 'first',
    previewPreloading: 'visible-nearby',
    previewRamCacheLimitBytes: 0,
    ingestDateOrganization: 'original-file-dates' as const,
    dateFolderPattern: 'yyyymmdd',
    initializedCataloguePath: 'C:\\Master\\.pimp',
    projectPaths: {},
    startWithWindows: false,
    closeToTray: true,
    startupPage: 'Library' as const,
    checkForUpdates: true,
    updateChannel: 'development' as const,
    theme: 'graphite' as const,
    density: 'comfortable' as const,
    libraryThumbnailWidth: 240,
    showAttachedAudioSeparately: false,
    sidebarCollapsed: false,
    libraryFolderSort: 'newest' as const,
    libraryFolderOrder: [],
    sdGrabberEnabled: true,
    sdGrabberAutoDetect: false,
    sdGrabberExtensions: ['mp4', 'wav'],
    sdGrabberSearchSubfolders: true,
    sdGrabberRememberDevices: true,
    sdGrabberRecognizedDeviceIds: [],
    resourceProfile: 'balanced' as const,
    gentleScanning: true,
    increaseProcessingWhileIdle: true,
    resourceIdleDelayMinutes: 10,
    backgroundProcessingPaused: false,
  } as DeviceSettings,
  catalogue: { media: [], projects: [], updatedAt: '' } as Catalogue,
  saveSettings: vi.fn(),
  loadCatalogue: vi.fn(),
  catalogueSignature: vi.fn(),
  jobs: [] as import('./bridge').IngestJob[],
  initializeIngestJobs: vi.fn(),
  clearCompletedIngestJobs: vi.fn(),
  setIngestCleanupAuthorization: vi.fn(),
  revealIngestCleanupIssue: vi.fn(),
  cleanupAcceptanceMode: vi.fn(),
  prepareCleanupAcceptanceFixture: vi.fn(),
  chooseCleanupAcceptanceReportDestination: vi.fn(),
  exportCleanupAcceptanceReport: vi.fn(),
  updateIngestFileMetadata: vi.fn(),
  jobListener: undefined as
    ((jobs: import('./bridge').IngestJob[]) => void) | undefined,
  refreshMediaAvailability: vi.fn(),
  discoverReturnedProjects: vi.fn(),
  chooseMainPremiereProject: vi.fn(),
  listProjectUsageEvidence: vi.fn(),
  rescan: vi.fn(),
  discoveryListener: undefined as
    ((status: import('./bridge').DiscoveryStatus) => void) | undefined,
  catalogueListener: undefined as (() => void) | undefined,
  resolveMediaPath: vi.fn(),
  nativeDragThreshold: vi.fn(),
  startNativeMediaDrag: vi.fn(),
  startNativeFolderDrag: vi.fn(),
  resolveMediaPlaybackSource: vi.fn(),
  preparePlaybackProxy: vi.fn(),
  releasePlaybackProxy: vi.fn(),
  setMediaThumbnailFrame: vi.fn(),
  revealMediaInExplorer: vi.fn(),
  openMediaFolder: vi.fn(),
  mediaToolsStatus: vi.fn(),
  chooseFiles: vi.fn(),
  chooseFolder: vi.fn(),
  reviewMediaRelocation: vi.fn(),
  approveMediaRelocation: vi.fn(),
  revealLibraryFolder: vi.fn(),
  inventorySources: vi.fn(),
  inventorySdCard: vi.fn(),
  cancelInventory: vi.fn(),
  cancelBackgroundOperation: vi.fn(),
  listBackgroundOperations: vi.fn(),
  getResourceGovernorStatus: vi.fn(),
  logUiError: vi.fn(),
  logPlaybackEvent: vi.fn(),
  listPendingVerification: vi.fn(),
  verifyDuplicateGroup: vi.fn(),
  verifyMediaIntegrity: vi.fn(),
  finishIntegrityVerification: vi.fn(),
  reapproveIngestDestinations: vi.fn(),
  replanIngestDestinations: vi.fn(),
  listRemovableVolumes: vi.fn(),
  updateMedia: vi.fn(),
  openSupportLink: vi.fn(),
  openPublicReleaseInstaller: vi.fn(),
  updaterConfiguration: vi.fn(),
  checkApprovedBetaUpdate: vi.fn(),
  checkPublicReleases: vi.fn(),
  installApprovedBetaUpdate: vi.fn(),
  retryProjectSynchronization: vi.fn(),
  inventoryProject: vi.fn(),
  reviewProjectFinalization: vi.fn(),
  setProjectCompletion: vi.fn(),
  cancelProjectFinalization: vi.fn(),
  recoverProjectArchive: vi.fn(),
  updateProject: vi.fn(),
  openProjectFolder: vi.fn(),
  revealProjectAsset: vi.fn(),
  loadHoverPreview: vi.fn(),
  loadHoverPreviewStatuses: vi.fn(),
  prepareHoverPreview: vi.fn(),
  hoverPreviewCacheUsage: vi.fn(),
  sharedHoverPreviewUsage: vi.fn(),
  clearHoverPreviewCache: vi.fn(),
  loadThumbnailSources: vi.fn(),
  prepareMediaThumbnail: vi.fn(),
  choosePremiereManifestDestination: vi.fn(),
  exportPremiereManifest: vi.fn(),
  startIngest: vi.fn(),
  backupJobs: [] as import('./bridge').BackupJob[],
  initializeBackupJobs: vi.fn(),
  listBackupJobs: vi.fn(),
  discoverBackupGenerations: vi.fn(),
  startProjectBackup: vi.fn(),
  retryProjectBackup: vi.fn(),
  cancelProjectBackup: vi.fn(),
  verifyProjectBackup: vi.fn(),
  registerVerifiedExternalStorage: vi.fn(),
  testProjectBackupRestore: vi.fn(),
  processingJobs: [] as import('./bridge').ProcessingJob[],
  analysisResults: [] as import('./bridge').AnalysisResult[],
  reviewProjectAnalysis: vi.fn(),
  recoverProjectAnalysis: vi.fn(),
  initializeProcessingJobs: vi.fn(),
  listProcessingJobs: vi.fn(),
  listAnalysisResults: vi.fn(),
  checkAudioTiming: vi.fn(),
  cancelAudioTiming: vi.fn(),
  enqueueProcessingJobs: vi.fn(),
  cancelProcessingJob: vi.fn(),
  pauseProcessingJob: vi.fn(),
  retryProcessingJob: vi.fn(),
  onProcessingStateChanged: vi.fn(),
  archiveRestoreJobs: [] as import('./bridge').ArchiveRestoreJob[],
  initializeArchiveRestoreJobs: vi.fn(),
  listArchiveRestoreJobs: vi.fn(),
  restoreVerifiedArchive: vi.fn(),
  restoreReturnedProject: vi.fn(),
  cancelArchiveRestore: vi.fn(),
  onArchiveRestoreJobsChanged: vi.fn(),
}));

vi.mock('./bridge', () => ({
  nativeAvailable: () => mocks.native,
  emptySettings: () => ({}),
  emptyCatalogue: () => ({ media: [], projects: [], updatedAt: '' }),
  desktopBridge: {
    loadSettings: vi.fn(async () => mocks.settings),
    saveSettings: mocks.saveSettings,
    loadCatalogue: mocks.loadCatalogue,
    catalogueSignature: mocks.catalogueSignature,
    refreshMediaAvailability: mocks.refreshMediaAvailability,
    discoverReturnedProjects: mocks.discoverReturnedProjects,
    chooseMainPremiereProject: mocks.chooseMainPremiereProject,
    listProjectUsageEvidence: mocks.listProjectUsageEvidence,
    getSavedProjectIndex: vi.fn(async () => null),
    initializeIngestJobs: mocks.initializeIngestJobs,
    listIngestJobs: vi.fn(async () => []),
    clearCompletedIngestJobs: mocks.clearCompletedIngestJobs,
    setIngestCleanupAuthorization: mocks.setIngestCleanupAuthorization,
    revealIngestCleanupIssue: mocks.revealIngestCleanupIssue,
    cleanupAcceptanceMode: mocks.cleanupAcceptanceMode,
    prepareCleanupAcceptanceFixture: mocks.prepareCleanupAcceptanceFixture,
    chooseCleanupAcceptanceReportDestination:
      mocks.chooseCleanupAcceptanceReportDestination,
    exportCleanupAcceptanceReport: mocks.exportCleanupAcceptanceReport,
    updateIngestFileMetadata: mocks.updateIngestFileMetadata,
    pauseIngest: vi.fn(),
    resumeIngest: vi.fn(),
    retryIngest: vi.fn(),
    onProgress: vi.fn(async () => () => undefined),
    onIngestJobsChanged: vi.fn(async (handler) => {
      mocks.jobListener = handler;
      return () => undefined;
    }),
    onBackupJobsChanged: vi.fn(async () => () => undefined),
    onDiscoveryProgress: vi.fn(async (handler) => {
      mocks.discoveryListener = handler;
      return () => undefined;
    }),
    onCatalogueChanged: vi.fn(async (handler) => {
      mocks.catalogueListener = handler;
      return () => undefined;
    }),
    getDiscoveryStatus: vi.fn(async () => ({
      running: false,
      full: false,
      filesProcessed: 0,
      totalFiles: 0,
      registered: 0,
      changed: 0,
      pending: 0,
      pendingDetails: {
        stabilizing: 0,
        needsFullVerification: 0,
        changedDuringScan: 0,
      },
      errors: 0,
    })),
    logUiError: mocks.logUiError,
    logPlaybackEvent: mocks.logPlaybackEvent,
    appInfo: vi.fn(async () => ({
      version: '0.1.1-1',
      displayVersion: '0.1.1-1',
      buildCommit: 'test-commit',
      edition: 'Kairix PIMP Light',
      releaseClassification: 'Development',
      releaseDate: '2026-11-07',
    })),
    openSupportLink: mocks.openSupportLink,
    openPublicReleaseInstaller: mocks.openPublicReleaseInstaller,
    openLogsFolder: vi.fn(),
    updaterConfiguration: mocks.updaterConfiguration,
    onFileDrop: vi.fn(async () => () => undefined),
    chooseFolder: mocks.chooseFolder,
    chooseFiles: mocks.chooseFiles,
    inventorySources: mocks.inventorySources,
    inventorySdCard: mocks.inventorySdCard,
    cancelInventory: mocks.cancelInventory,
    cancelBackgroundOperation: mocks.cancelBackgroundOperation,
    listBackgroundOperations: mocks.listBackgroundOperations,
    getResourceGovernorStatus: mocks.getResourceGovernorStatus,
    reapproveIngestDestinations: mocks.reapproveIngestDestinations,
    replanIngestDestinations: mocks.replanIngestDestinations,
    listRemovableVolumes: mocks.listRemovableVolumes,
    startIngest: mocks.startIngest,
    cancelIngest: vi.fn(),
    updateMedia: mocks.updateMedia,
    updateProject: mocks.updateProject,
    createProject: vi.fn(),
    retryProjectSynchronization: mocks.retryProjectSynchronization,
    inventoryProject: mocks.inventoryProject,
    reviewProjectFinalization: mocks.reviewProjectFinalization,
    setProjectCompletion: mocks.setProjectCompletion,
    cancelProjectFinalization: mocks.cancelProjectFinalization,
    recoverProjectArchive: mocks.recoverProjectArchive,
    initializeBackupJobs: mocks.initializeBackupJobs,
    listBackupJobs: mocks.listBackupJobs,
    discoverBackupGenerations: mocks.discoverBackupGenerations,
    startProjectBackup: mocks.startProjectBackup,
    retryProjectBackup: mocks.retryProjectBackup,
    cancelProjectBackup: mocks.cancelProjectBackup,
    verifyProjectBackup: mocks.verifyProjectBackup,
    registerVerifiedExternalStorage: mocks.registerVerifiedExternalStorage,
    testProjectBackupRestore: mocks.testProjectBackupRestore,
    reviewProjectAnalysis: mocks.reviewProjectAnalysis,
    recoverProjectAnalysis: mocks.recoverProjectAnalysis,
    initializeProcessingJobs: mocks.initializeProcessingJobs,
    listProcessingJobs: mocks.listProcessingJobs,
    listAnalysisResults: mocks.listAnalysisResults,
    checkAudioTiming: mocks.checkAudioTiming,
    cancelAudioTiming: mocks.cancelAudioTiming,
    enqueueProcessingJobs: mocks.enqueueProcessingJobs,
    cancelProcessingJob: mocks.cancelProcessingJob,
    pauseProcessingJob: mocks.pauseProcessingJob,
    retryProcessingJob: mocks.retryProcessingJob,
    onProcessingStateChanged: mocks.onProcessingStateChanged,
    initializeArchiveRestoreJobs: mocks.initializeArchiveRestoreJobs,
    listArchiveRestoreJobs: mocks.listArchiveRestoreJobs,
    restoreVerifiedArchive: mocks.restoreVerifiedArchive,
    restoreReturnedProject: mocks.restoreReturnedProject,
    cancelArchiveRestore: mocks.cancelArchiveRestore,
    onArchiveRestoreJobsChanged: mocks.onArchiveRestoreJobsChanged,
    openProjectFolder: mocks.openProjectFolder,
    revealProjectAsset: mocks.revealProjectAsset,
    rescan: mocks.rescan,
    enrichMedia: vi.fn(async () => 0),
    listPendingVerification: mocks.listPendingVerification,
    verifyDuplicateGroup: mocks.verifyDuplicateGroup,
    verifyMediaIntegrity: mocks.verifyMediaIntegrity,
    finishIntegrityVerification: mocks.finishIntegrityVerification,
    reviewMediaRelocation: mocks.reviewMediaRelocation,
    approveMediaRelocation: mocks.approveMediaRelocation,
    mediaToolsStatus: mocks.mediaToolsStatus,
    resolveMediaPath: mocks.resolveMediaPath,
    nativeDragThreshold: mocks.nativeDragThreshold,
    startNativeMediaDrag: mocks.startNativeMediaDrag,
    startNativeFolderDrag: mocks.startNativeFolderDrag,
    resolveMediaPlaybackSource: mocks.resolveMediaPlaybackSource,
    preparePlaybackProxy: mocks.preparePlaybackProxy,
    releasePlaybackProxy: mocks.releasePlaybackProxy,
    setMediaThumbnailFrame: mocks.setMediaThumbnailFrame,
    revealMediaInExplorer: mocks.revealMediaInExplorer,
    openMediaFolder: mocks.openMediaFolder,
    revealLibraryFolder: mocks.revealLibraryFolder,
    loadThumbnail: vi.fn(async () => null),
    loadThumbnailSources: mocks.loadThumbnailSources,
    prepareMediaThumbnail: mocks.prepareMediaThumbnail,
    choosePremiereManifestDestination: mocks.choosePremiereManifestDestination,
    exportPremiereManifest: mocks.exportPremiereManifest,
    loadHoverPreview: mocks.loadHoverPreview,
    loadHoverPreviewStatuses: mocks.loadHoverPreviewStatuses,
    prepareHoverPreview: mocks.prepareHoverPreview,
    hoverPreviewCacheUsage: mocks.hoverPreviewCacheUsage,
    sharedHoverPreviewUsage: mocks.sharedHoverPreviewUsage,
    clearHoverPreviewCache: mocks.clearHoverPreviewCache,
    thumbnailUrl: (path: string) => path,
  },
}));

vi.mock('./updates', () => ({
  checkApprovedBetaUpdate: mocks.checkApprovedBetaUpdate,
  installApprovedBetaUpdate: mocks.installApprovedBetaUpdate,
}));

vi.mock('./public-releases', () => ({
  checkPublicReleases: mocks.checkPublicReleases,
}));

import { App } from './App';
import { datePatternPreview } from './date-pattern';

const deferred = <T,>() => {
  let resolve!: (value: T) => void;
  let reject!: (reason: unknown) => void;
  const promise = new Promise<T>((resolvePromise, rejectPromise) => {
    resolve = resolvePromise;
    reject = rejectPromise;
  });
  return { promise, resolve, reject };
};

const testJob = (id: string, state: IngestJob['state']): IngestJob => ({
  schemaVersion: 3,
  id,
  state,
  createdAt: '2026-10-28T00:00:00Z',
  updatedAt: '2026-10-28T01:00:00Z',
  batchTimestamp: '2026-10-28T00:00:00Z',
  files: [
    {
      id: `${id}-file`,
      mediaId: `${id}-media`,
      sourcePath: `C:\\Card\\${id}.mp4`,
      destinationPath: `C:\\Master\\${id}.mp4`,
      relativePath: `${id}.mp4`,
      originalFilename: `${id}.mp4`,
      sizeBytes: 1024,
      bytesTransferred: state === 'completed' ? 1024 : 256,
      state,
      metadata: { tags: [], projectIds: [], notes: '', favourite: false },
    },
  ],
  unsupported: [],
  failures: state === 'failed' ? ['Copy failed'] : [],
  bytesTotal: 1024,
  bytesTransferred: state === 'completed' ? 1024 : 256,
  filesCompleted: state === 'completed' ? 1 : 0,
});

describe('native application integration', () => {
  const analysisReview = {
    projectId: 'project-a',
    token: 'review-1',
    recoverable: 1,
    alreadyLocal: 2,
    missing: 3,
    changed: 4,
    uncollected: 5,
    conflicts: 6,
    matchingJobs: 1,
  };
  async function openRecovery() {
    mocks.catalogue.projects = [
      {
        id: 'project-a',
        name: 'Survey',
        workingDirectory: 'Survey',
        mediaIds: [],
        tags: [],
        notes: '',
        createdAt: '2026-01-01',
      },
    ];
    const user = userEvent.setup();
    render(<App />);
    await user.click(await screen.findByRole('button', { name: 'Processing' }));
    const panel = within(
      screen.getByRole('region', { name: 'Recover saved analysis' }),
    );
    const check = panel.getByRole('button', { name: 'Review saved results' });
    expect(check).toBeDisabled();
    expect(mocks.reviewProjectAnalysis).not.toHaveBeenCalled();
    await user.type(
      panel.getByRole('combobox', { name: 'Returned project' }),
      'Surv',
    );
    await user.keyboard('{ArrowDown}{Enter}');
    expect(check).toBeEnabled();
    expect(
      panel.getByRole('combobox', { name: 'Returned project' }),
    ).toHaveAttribute('aria-expanded', 'false');
    check.focus();
    await user.keyboard('{Enter}');
    return { panel, user, check };
  }

  it('reviews project analysis by keyboard and saves only the approved project and token', async () => {
    mocks.reviewProjectAnalysis.mockResolvedValue(analysisReview);
    const saving = deferred<typeof analysisReview>();
    mocks.recoverProjectAnalysis.mockReturnValueOnce(saving.promise);
    const { panel, user, check } = await openRecovery();
    expect(mocks.reviewProjectAnalysis).toHaveBeenCalledWith('project-a');
    expect(panel.getByText('1 ready to recover')).toBeVisible();
    expect(panel.getByText('2 already local')).toBeVisible();
    expect(panel.getByText(/3 skipped · Recording missing/)).toBeVisible();
    expect(panel.getByText(/4 skipped · Recording size/)).toBeVisible();
    expect(panel.getByText(/5 skipped · No matching/)).toBeVisible();
    expect(panel.getByText(/6 skipped · Conflicting/)).toBeVisible();
    expect(mocks.recoverProjectAnalysis).not.toHaveBeenCalled();
    const save = panel.getByRole('button', {
      name: 'Recover compatible results',
    });
    save.focus();
    await user.keyboard('{Enter}');
    expect(mocks.recoverProjectAnalysis).toHaveBeenCalledWith(
      'project-a',
      'review-1',
    );
    expect(check).toBeDisabled();
    expect(panel.getByRole('status')).toHaveTextContent('Rechecking');
    mocks.analysisResults = [
      {
        schemaVersion: 1,
        id: 'result',
        mediaId: 'offline',
        contentSha256: 'a'.repeat(64),
        configurationHash: 'b'.repeat(64),
        startedAt: '2026-01-01T00:00:00Z',
        completedAt: '2026-01-01T00:00:01Z',
        provenance: {
          pipeline: 'fixture',
          pipelineVersion: '1',
          modelId: 'demo',
          modelVersion: '1',
          runtime: 'none',
          configuration: {},
        },
        summary: 'Recovered project summary',
        transcript: [],
        visualObservations: [],
        extensions: {},
      },
    ];
    await act(async () => {
      mocks.onProcessingStateChanged.mock.calls[0][0]([]);
      saving.resolve(analysisReview);
    });
    expect(await screen.findByText('Recovered project summary')).toBeVisible();
    expect(panel.getByText('1 recovered')).toBeVisible();
    expect(
      panel.queryByRole('button', { name: 'Recover compatible results' }),
    ).toBeNull();
    expect(mocks.enqueueProcessingJobs).not.toHaveBeenCalled();
  });

  it('discards stale project analysis reviews and requires another check', async () => {
    mocks.reviewProjectAnalysis
      .mockResolvedValueOnce(analysisReview)
      .mockResolvedValueOnce({ ...analysisReview, projectId: 'another' });
    mocks.recoverProjectAnalysis.mockRejectedValueOnce(
      'Project changed. Review again.',
    );
    const { panel, user, check } = await openRecovery();
    await user.click(
      panel.getByRole('button', { name: 'Recover compatible results' }),
    );
    expect(panel.getByRole('alert')).toHaveTextContent('Project changed');
    expect(
      panel.queryByRole('button', { name: 'Recover compatible results' }),
    ).toBeNull();
    await user.click(check);
    expect(panel.getByRole('alert')).toHaveTextContent('did not match');
    expect(mocks.recoverProjectAnalysis).toHaveBeenCalledTimes(1);
  });

  it('never offers a second import for identical project analysis and clears the review on deselection', async () => {
    mocks.reviewProjectAnalysis.mockResolvedValue({
      ...analysisReview,
      recoverable: 0,
      matchingJobs: 0,
    });
    const { panel, user, check } = await openRecovery();
    expect(panel.getByText('2 already local')).toBeVisible();
    expect(
      panel.queryByRole('button', { name: 'Recover compatible results' }),
    ).toBeNull();
    await user.click(
      panel.getByRole('button', { name: 'Clear Returned project' }),
    );
    expect(panel.queryByText('2 already local')).toBeNull();
    expect(check).toBeDisabled();
    expect(mocks.recoverProjectAnalysis).not.toHaveBeenCalled();
  });

  it('reconnects matching jobs when results were saved before an interruption', async () => {
    const report = { ...analysisReview, recoverable: 0 };
    mocks.reviewProjectAnalysis.mockResolvedValue(report);
    mocks.recoverProjectAnalysis.mockResolvedValue(report);
    const { panel, user } = await openRecovery();
    await user.click(
      panel.getByRole('button', { name: 'Reconnect matching jobs' }),
    );
    expect(mocks.recoverProjectAnalysis).toHaveBeenCalledWith(
      'project-a',
      'review-1',
    );
    expect(panel.getByText('1 job completed')).toBeVisible();
    expect(
      panel.queryByRole('button', { name: 'Reconnect matching jobs' }),
    ).toBeNull();
  });

  it('accepts the first Settings click after delayed startup with a large Library', async () => {
    const catalogue = deferred<Catalogue>();
    mocks.loadCatalogue.mockReturnValueOnce(catalogue.promise);
    const user = userEvent.setup();
    render(<App />);
    expect(
      await screen.findByText(/Opening the media catalogue/),
    ).toBeVisible();
    expect(screen.queryByRole('button', { name: 'Settings' })).toBeNull();
    mocks.catalogue.media = Array.from({ length: 1313 }, (_, i) => ({
      id: String(i),
      originalFilename: 'clip' + i + '.mp4',
      relativePath: 'Day/clip' + i + '.mp4',
      sha256: 'a'.repeat(64),
      fileType: 'mp4',
      captureDateProvenance: 'unknown' as const,
      ingestDate: '2026-01-01',
      technical: { sizeBytes: 120 },
      tags: [],
      notes: '',
      projectIds: [],
      available: true,
      needsReview: false,
    }));
    await act(async () => catalogue.resolve(mocks.catalogue));
    expect(document.querySelectorAll('.cards [role=option]')).toHaveLength(60);
    await user.click(screen.getByRole('button', { name: 'Settings' }));
    expect(screen.getByRole('button', { name: 'Diagnostics' })).toBeVisible();
    await user.click(screen.getByRole('button', { name: 'Diagnostics' }));
    await user.click(
      screen.getByRole('button', { name: 'Copy diagnostic summary' }),
    );
    const summary = await navigator.clipboard.readText();
    expect(summary).toContain('Catalogue items: 1313');
    expect(summary).toMatch(/Startup timings \(ms\): .*"catalogue":\d+/);
    expect(summary).not.toContain('clip0.mp4');
  });

  it('keeps controls and background reads behind startup recovery and catalogue loading', async () => {
    const ingest = deferred<IngestJob[]>();
    const catalogue = deferred<Catalogue>();
    mocks.initializeIngestJobs.mockReturnValueOnce(ingest.promise);
    mocks.loadCatalogue.mockReturnValueOnce(catalogue.promise);
    render(<App />);
    expect(await screen.findByText(/Checking previous ingests/)).toBeVisible();
    expect(screen.queryByRole('button', { name: 'Settings' })).toBeNull();
    expect(mocks.initializeBackupJobs).not.toHaveBeenCalled();
    await act(async () => ingest.resolve([]));
    expect(
      await screen.findByText(/Opening the media catalogue/),
    ).toBeVisible();
    expect(mocks.loadThumbnailSources).not.toHaveBeenCalled();
    expect(mocks.loadHoverPreviewStatuses).not.toHaveBeenCalled();
    expect(mocks.refreshMediaAvailability).not.toHaveBeenCalled();
    expect(
      screen.queryByRole('searchbox', { name: 'Search Library' }),
    ).toBeNull();
    await act(async () => catalogue.resolve(mocks.catalogue));
    expect(
      await screen.findByRole('button', { name: 'Settings' }),
    ).toBeVisible();
    expect(screen.queryByText('Opening your workspace')).toBeNull();
  });

  it('opens Library during a slow media tool probe and isolates a damaged processing store', async () => {
    const user = userEvent.setup();
    const tools = deferred<{
      ffmpegAvailable: boolean;
      ffprobeAvailable: boolean;
    }>();
    mocks.mediaToolsStatus.mockReturnValueOnce(tools.promise);
    mocks.initializeProcessingJobs.mockRejectedValueOnce(
      new Error('Invalid job settings'),
    );
    render(<App />);
    expect(
      await screen.findByRole('button', { name: 'Library' }),
    ).toBeVisible();
    await user.click(screen.getByRole('button', { name: 'Processing' }));
    expect(await screen.findByRole('alert')).toHaveTextContent(
      'Invalid job settings',
    );
    expect(screen.queryByRole('button', { name: /Queue selected/ })).toBeNull();
    await act(async () =>
      tools.resolve({ ffmpegAvailable: true, ffprobeAvailable: true }),
    );
  });

  it('offers a keyboard retry after a failed startup without exposing an empty workspace', async () => {
    const user = userEvent.setup();
    mocks.loadCatalogue.mockRejectedValueOnce(
      new Error('Storage disconnected'),
    );
    render(<App />);
    expect(await screen.findByRole('alert')).toHaveTextContent(
      'Storage disconnected',
    );
    expect(screen.queryByRole('button', { name: 'Library' })).toBeNull();
    const retry = screen.getByRole('button', { name: 'Retry startup' });
    retry.focus();
    await user.keyboard('{Enter}');
    expect(
      await screen.findByRole('button', { name: 'Library' }),
    ).toBeVisible();
    expect(mocks.initializeIngestJobs).toHaveBeenCalledTimes(2);
    expect(screen.queryByRole('alert')).toBeNull();
  });
  it('keeps cleanup unavailable in the verified backup workspace', async () => {
    render(<App />);
    const user = userEvent.setup();
    await user.click(await screen.findByRole('button', { name: 'Archive' }));
    expect(
      screen.getByRole('heading', { name: 'Verified incremental backup' }),
    ).toBeTruthy();
    expect(screen.getByText('Cleanup is unavailable')).toBeTruthy();
    expect(
      screen.getByRole('button', { name: 'Start incremental backup' }),
    ).toBeDisabled();
    expect(
      screen.getByRole('button', {
        name: 'Recover portable project metadata',
      }),
    ).toBeDisabled();
    expect(
      screen.getByRole('button', { name: 'Open official Degoo web app' }),
    ).toBeTruthy();
  });

  it('cancels an active incremental backup by keyboard', async () => {
    mocks.backupJobs = [
      {
        schemaVersion: 2,
        id: 'backup-active',
        projectId: 'project-a',
        projectName: 'Active Project',
        sourceRoot: 'C:\\Projects\\Active',
        destinationRoot: 'E:\\Backups',
        generationPath: 'E:\\Backups\\generation-a',
        generationRelativePath: 'Kairix PIMP Backups/project-a/generation-a',
        destinationVolumeId: 'volume-e',
        state: 'copying',
        createdAt: '2026-12-05T00:00:00Z',
        updatedAt: '2026-12-05T00:00:01Z',
        filesCompleted: 1,
        bytesCompleted: 4,
        manifest: {
          schemaVersion: 2,
          backupId: 'backup-active',
          projectId: 'project-a',
          createdAt: '2026-12-05T00:00:00Z',
          sourceFileCount: 2,
          sourceBytes: 8,
          collectionComplete: false,
          assets: [],
        },
      },
    ];
    const user = userEvent.setup();
    render(<App />);
    await user.click(await screen.findByRole('button', { name: 'Archive' }));
    const cancel = await screen.findByRole('button', { name: 'Cancel backup' });
    cancel.focus();
    await user.keyboard('{Enter}');
    await waitFor(() =>
      expect(mocks.cancelProjectBackup).toHaveBeenCalledWith('backup-active'),
    );
  });

  it('discovers existing verified backup generations from the selected root', async () => {
    mocks.discoverBackupGenerations.mockResolvedValue({
      root: 'E:\\Backups',
      manifestsInspected: 2,
      registered: 1,
      alreadyRegistered: 1,
      issues: [],
    });
    const user = userEvent.setup();
    render(<App />);
    await user.click(await screen.findByRole('button', { name: 'Archive' }));
    await user.type(
      screen.getByRole('textbox', {
        name: /External-drive destination/,
      }),
      'E:\\Backups',
    );
    const discover = screen.getByRole('button', {
      name: 'Discover existing backup generations',
    });
    discover.focus();
    await user.keyboard('{Enter}');
    await waitFor(() =>
      expect(mocks.discoverBackupGenerations).toHaveBeenCalledWith(
        'E:\\Backups',
      ),
    );
    expect(
      await screen.findByText(/registered 1 verified generations/),
    ).toBeVisible();
  });

  const hash = 'a'.repeat(64);
  async function openDuplicates() {
    mocks.catalogue.media = [
      'one',
      'two',
      'offline',
      'paired',
      'unrelated',
    ].map((id) => ({
      id,
      originalFilename: id === 'paired' ? 'two.mp4' : id + '.wav',
      relativePath: id === 'paired' ? 'Day/two.mp4' : 'Day/' + id + '.wav',
      sha256:
        id === 'unrelated'
          ? 'b'.repeat(64)
          : id === 'paired'
            ? 'c'.repeat(64)
            : hash,
      captureDateProvenance: 'filesystem',
      ingestDate: '2026-12-01',
      fileType: id === 'paired' ? 'mp4' : 'wav',
      tags: [],
      projectIds: id === 'one' ? ['p'] : [],
      notes: '',
      technical: { sizeBytes: 4 },
      attachedAudioId: id === 'paired' ? 'two' : undefined,
      available: id !== 'offline',
      needsReview: false,
    }));
    mocks.catalogue.projects = [
      {
        id: 'p',
        name: 'Survey',
        mediaIds: ['one'],
        workingDirectory: 'Survey',
        notes: '',
        tags: [],
        createdAt: '2026-12-01',
      },
    ];
    mocks.listProjectUsageEvidence.mockResolvedValue([
      {
        mediaId: 'paired',
        projectId: 'p',
        category: 'timeline',
        historical: false,
        uncertain: false,
      },
    ]);
    const user = userEvent.setup();
    render(<App />);
    await user.click(await screen.findByRole('button', { name: 'Archive' }));
    const toggle = await screen.findByRole('button', {
      name: 'Review duplicate files · 1 group',
    });
    toggle.focus();
    await user.keyboard('{Enter}');
    expect(toggle).toHaveAttribute('aria-expanded', 'true');
    return {
      user,
      review: within(screen.getByRole('region', { name: 'Duplicate files' })),
    };
  }
  const matchingReport = {
    mediaIds: ['one', 'two'],
    sha256: hash,
    bytesChecked: 8,
    checkedAt: '2026-12-28T00:00:00Z',
  };
  it('reviews duplicate files by keyboard without reading content and checks only selected local copies', async () => {
    mocks.verifyDuplicateGroup.mockResolvedValue(matchingReport);
    const { review, user } = await openDuplicates();
    expect(review.getByText('Survey · Assigned')).toBeVisible();
    expect(
      await review.findByText('Paired file · Survey · Timeline'),
    ).toBeVisible();
    expect(review.queryByText('Day/unrelated.wav')).toBeNull();
    expect(
      review.getByRole('checkbox', { name: 'Compare Day/offline.wav' }),
    ).toBeDisabled();
    const search = review.getByRole('searchbox', {
      name: 'Filter duplicate groups by path',
    });
    await user.type(search, 'missing');
    expect(review.getByText(/No groups match/)).toBeVisible();
    await user.clear(search);
    await user.type(search, 'one.wav');
    expect(review.getByText('Day/two.wav')).toBeVisible();
    expect(mocks.verifyDuplicateGroup).not.toHaveBeenCalled();
    const start = review.getByRole('button', {
      name: 'Verify selected copies',
    });
    start.focus();
    await user.keyboard('{Enter}');
    expect(mocks.verifyDuplicateGroup).toHaveBeenCalledWith(
      expect.stringMatching(/^duplicate-review:/),
      {
        sha256: hash,
        sizeBytes: 4,
        files: [
          { mediaId: 'one', relativePath: 'Day/one.wav' },
          { mediaId: 'two', relativePath: 'Day/two.wav' },
        ],
      },
    );
    expect(
      await review.findByText(/Content matched for 2 selected files/),
    ).toBeVisible();
    const first = review.getByRole('checkbox', { name: 'Compare Day/one.wav' });
    first.focus();
    await user.keyboard(' ');
    expect(start).toBeDisabled();
    expect(review.queryByText(/Content matched/)).toBeNull();
    expect(mocks.verifyMediaIntegrity).not.toHaveBeenCalled();
  });
  it('rejects a mismatched duplicate result and clears a previous successful check on retry', async () => {
    mocks.verifyDuplicateGroup
      .mockResolvedValueOnce(matchingReport)
      .mockResolvedValueOnce({ ...matchingReport, mediaIds: ['one', 'wrong'] })
      .mockRejectedValueOnce(new Error('Source changed'));
    const { review, user } = await openDuplicates();
    const verify = () =>
      user.click(
        review.getByRole('button', { name: 'Verify selected copies' }),
      );
    await verify();
    expect(await review.findByText(/Content matched/)).toBeVisible();
    await verify();
    expect(await review.findByRole('alert')).toHaveTextContent(
      /does not match/,
    );
    expect(review.queryByText(/Content matched/)).toBeNull();
    await verify();
    expect(await review.findByRole('alert')).toHaveTextContent(
      'Source changed',
    );
  });
  it('cancels a duplicate check by operation ID without confirming files', async () => {
    const worker = deferred<typeof matchingReport>();
    mocks.verifyDuplicateGroup.mockReturnValue(worker.promise);
    const { review, user } = await openDuplicates();
    await user.click(
      review.getByRole('button', { name: 'Verify selected copies' }),
    );
    const cancel = review.getByRole('button', {
      name: 'Cancel duplicate check',
    });
    cancel.focus();
    await user.keyboard('{Enter}');
    expect(mocks.cancelBackgroundOperation).toHaveBeenCalledWith(
      mocks.verifyDuplicateGroup.mock.calls[0][0],
    );
    await act(async () =>
      worker.reject(new Error('Duplicate check cancelled safely.')),
    );
    expect(await review.findByRole('alert')).toHaveTextContent(
      'cancelled safely',
    );
    expect(review.queryByText(/Content matched/)).toBeNull();
    expect(
      review.getByRole('button', { name: 'Verify selected copies' }),
    ).toBeEnabled();
  });
  it('stops the active duplicate check on leaving Archive and discards late results', async () => {
    const worker = deferred<typeof matchingReport>();
    mocks.verifyDuplicateGroup.mockReturnValue(worker.promise);
    const { review, user } = await openDuplicates();
    await user.click(
      review.getByRole('button', { name: 'Verify selected copies' }),
    );
    await user.click(screen.getByRole('button', { name: 'Library' }));
    expect(mocks.cancelBackgroundOperation).toHaveBeenCalledWith(
      mocks.verifyDuplicateGroup.mock.calls[0][0],
    );
    await act(async () => worker.resolve(matchingReport));
    await user.click(screen.getByRole('button', { name: 'Archive' }));
    await user.click(
      screen.getByRole('button', { name: /Review duplicate files/ }),
    );
    expect(screen.queryByText(/Content matched/)).toBeNull();
  });

  it('locates a duplicate in the Library by its stable ID', async () => {
    const { review, user } = await openDuplicates();
    const locate = review.getByRole('button', {
      name: 'Show Day/one.wav in Library',
    });
    locate.focus();
    await user.keyboard('{Enter}');
    expect(
      await screen.findByRole('option', { name: /one.wav/ }),
    ).toHaveAttribute('aria-selected', 'true');
    expect(mocks.verifyDuplicateGroup).not.toHaveBeenCalled();
  });

  const verifiedJob = () => {
    const backup: import('./bridge').BackupJob = {
      schemaVersion: 1,
      id: 'backup-a',
      projectId: 'project-a',
      projectName: 'Archive Project',
      sourceRoot: 'C:\\Projects\\Archive',
      destinationRoot: 'E:\\Backups',
      generationPath: 'E:\\Backups\\generation-a',
      generationRelativePath: 'generation-a',
      destinationVolumeId: 'volume-e',
      state: 'verified',
      createdAt: '2026-12-04T00:00:00Z',
      updatedAt: '2026-12-04T00:00:00Z',
      filesCompleted: 1,
      bytesCompleted: 4,
      manifest: {
        schemaVersion: 1,
        backupId: 'backup-a',
        projectId: 'project-a',
        createdAt: '2026-12-04T00:00:00Z',
        sourceFileCount: 1,
        sourceBytes: 4,
        collectionComplete: false,
        assets: [],
      },
    };
    return backup;
  };

  it('locates registered temporary storage from the keyboard and keeps unmatched files visible', async () => {
    const backup = verifiedJob();
    mocks.backupJobs = [backup];
    mocks.settings.temporaryStorageMediaIds = ['gone', 'here', 'unknown'];
    mocks.catalogue.media = ['gone', 'here'].map((id) => ({
      id,
      originalFilename: id + '.mp4',
      relativePath: 'Day/' + id + '.mp4',
      sha256: id,
      captureDateProvenance: 'filesystem',
      ingestDate: '2026-12-01',
      fileType: 'mp4',
      tags: [],
      projectIds: [],
      notes: '',
      technical: { sizeBytes: 4 },
      available: id === 'here',
      needsReview: false,
    }));
    mocks.settings.externalStorageRegistrations = [
      {
        backupId: backup.id,
        projectId: backup.projectId,
        generationPath: backup.generationPath,
        destinationVolumeId: backup.destinationVolumeId,
        manifestSha256: 'digest',
        verifiedAt: backup.updatedAt,
        mediaIds: ['gone', 'unknown'],
      },
    ];
    const user = userEvent.setup();
    render(<App />);
    await user.click(await screen.findByRole('button', { name: 'Archive' }));
    const panel = within(
      await screen.findByRole('region', { name: 'Temporary storage' }),
    );
    expect(
      panel.getByText(
        /3 marked · 1 available locally · 1 unavailable · 1 unknown/,
      ),
    ).toBeVisible();
    expect(panel.getAllByText('No matching registered backup')).toHaveLength(2);
    const absent = panel.getByRole('checkbox', {
      name: 'Unavailable or unknown only',
    });
    absent.focus();
    await user.keyboard(' ');
    expect(panel.queryByText('Day/here.mp4')).toBeNull();
    await user.type(panel.getByRole('searchbox'), 'gone');
    expect(panel.queryByText('unknown')).toBeNull();
    panel.getByRole('button', { name: /View backup/ }).focus();
    await user.keyboard('{Enter}');
    expect(
      screen.getByText('Archive Project').closest('article'),
    ).toHaveFocus();
    expect(mocks.restoreVerifiedArchive).not.toHaveBeenCalled();
    expect(mocks.testProjectBackupRestore).not.toHaveBeenCalled();
  });

  it.each([true, false])(
    'compares only the recorded parent on the same volume (match %s)',
    async (sameVolume) => {
      const parent = verifiedJob(),
        child = verifiedJob();
      child.id = 'backup-b';
      if (!sameVolume) child.destinationVolumeId = 'different';
      const assets = (names: string[]) =>
        names.map((name) => ({
          relativePath: name + '.wav',
          sizeBytes: 4,
          sha256: name,
        }));
      parent.manifest.assets = assets(['same', 'changed', 'before']);
      parent.manifest.sourceFileCount = 3;
      child.schemaVersion = 2;
      child.manifest = {
        ...parent.manifest,
        schemaVersion: 2,
        backupId: child.id,
        parentBackupId: parent.id,
        assets: assets(['same', 'changed', 'after']),
      };
      child.manifest.assets[1].sha256 = 'new';
      mocks.backupJobs = [child, parent];
      const user = userEvent.setup();
      render(<App />);
      await user.click(await screen.findByRole('button', { name: 'Archive' }));
      const summary = await screen.findByText(
        'Compare with previous generation',
      );
      summary.focus();
      expect(summary).toHaveFocus();
      await user.click(summary);
      if (sameVolume) {
        expect(
          await screen.findByText(
            /1 added · 1 changed · 1 previous only · 1 unchanged/,
          ),
        ).toBeVisible();
        await user.click(screen.getByText('Only in previous generation (1)'));
        expect(await screen.findByText('before.wav')).toBeVisible();
      } else {
        expect(await screen.findByText(/parent is unavailable/)).toBeVisible();
        expect(screen.queryByText(/previous only/)).toBeNull();
      }
      expect(mocks.testProjectBackupRestore).not.toHaveBeenCalled();
    },
  );

  const openRestoreTest = async () => {
    mocks.backupJobs = [verifiedJob()];
    mocks.chooseFolder.mockResolvedValue('Test copy');
    const user = userEvent.setup();
    render(<App />);
    await user.click(await screen.findByRole('button', { name: 'Archive' }));
    const button = await screen.findByRole('button', {
      name: 'Test restore to empty folder',
    });
    expect(button).toHaveAccessibleDescription(/separate empty folder/);
    button.focus();
    await user.keyboard('{Enter}');
    await waitFor(() =>
      expect(mocks.testProjectBackupRestore).toHaveBeenCalledWith(
        'backup-a',
        'Test copy',
      ),
    );
    return { user, button };
  };

  const restoreFixture = {
    backupId: 'backup-a',
    restorePath: 'Test copy',
    verifiedAt: '2026-12-27T02:00:00Z',
    filesVerified: 6,
    bytesVerified: 4500,
    projectCount: 1,
    projects: [
      {
        projectFile: 'Field project.prproj',
        findings: {
          issues: [],
          missing: ['Media/shot.mov'],
          unresolved: [],
          check: {
            outsideProject: ['External/clip.mp4'],
            absoluteLocal: [],
            relativeMatches: ['Media/sound.wav'],
          },
        },
      },
    ],
  };

  it('starts a restore test by keyboard and separates byte verification from dependency findings', async () => {
    mocks.testProjectBackupRestore.mockResolvedValue(restoreFixture);
    const { user } = await openRestoreTest();
    const report = within(
      await screen.findByRole('region', { name: 'Restore test report' }),
    );
    expect(report.getByText('Restored files verified')).toBeVisible();
    expect(report.getByText('Field project.prproj')).toBeVisible();
    expect(report.getByText('Dependencies need review')).toBeVisible();
    for (const [heading, path] of [
      [/Outside the restored/, 'External/clip.mp4'],
      [/Missing from/, 'Media/shot.mov'],
      [/Matched relative/, 'Media/sound.wav'],
    ] as const) {
      const summary = report.getByText(heading);
      summary.focus();
      expect(summary).toHaveFocus();
      await user.click(summary);
      expect(await report.findByText(path)).toBeVisible();
    }
    expect(mocks.restoreVerifiedArchive).not.toHaveBeenCalled();
    expect(report.getByText(/Cleanup remains disabled/)).toBeVisible();
  });

  it('keeps unknown coverage visible and drops a previous report on a failed restore', async () => {
    mocks.testProjectBackupRestore
      .mockResolvedValueOnce({
        ...restoreFixture,
        projectCount: 0,
        projects: [],
      })
      .mockResolvedValueOnce({ ...restoreFixture, projectCount: 12 })
      .mockResolvedValueOnce({ ...restoreFixture, backupId: 'different' });
    const { user, button } = await openRestoreTest();
    expect(
      await screen.findByText(/Dependency coverage is unknown/),
    ).toBeVisible();
    await user.click(button);
    expect(await screen.findByText(/Only 1 of 12/)).toBeVisible();
    await user.click(button);
    expect(await screen.findByText(/belongs to another backup/)).toBeVisible();
    expect(
      screen.queryByRole('region', { name: 'Restore test report' }),
    ).toBeNull();
  });

  it('cancels only the selected test and never shows a success report on cancellation', async () => {
    let reject!: (error: Error) => void;
    mocks.testProjectBackupRestore.mockReturnValue(
      new Promise((_, fail) => {
        reject = fail;
      }),
    );
    const { user, button } = await openRestoreTest();
    expect(button).toBeDisabled();
    const cancel = await screen.findByRole('button', {
      name: 'Cancel restore test',
    });
    cancel.focus();
    await user.keyboard('{Enter}');
    expect(mocks.cancelArchiveRestore).toHaveBeenCalledWith('backup-a');
    await act(async () => reject(new Error('Restore test cancelled safely')));
    expect(
      await screen.findByText(/Restore test cancelled safely/),
    ).toBeVisible();
    expect(screen.queryByText('Restored files verified')).toBeNull();
    expect(button).toBeEnabled();
  });

  it('offers registered verified restoration by keyboard and retains external originals', async () => {
    const backup = verifiedJob();
    mocks.backupJobs = [backup];
    mocks.settings.externalStorageRegistrations = [
      {
        backupId: 'backup-a',
        projectId: 'project-a',
        generationPath: backup.generationPath,
        destinationVolumeId: 'volume-e',
        manifestSha256: 'manifest-hash',
        verifiedAt: '2026-12-04T00:00:00Z',
        mediaIds: ['media-a'],
      },
    ];
    const restored: import('./bridge').ArchiveRestoreJob = {
      schemaVersion: 1,
      id: 'restore-a',
      backupId: 'backup-a',
      projectId: 'project-a',
      state: 'completed',
      createdAt: '2026-12-04T00:00:00Z',
      updatedAt: '2026-12-04T00:01:00Z',
      filesCompleted: 1,
      bytesCompleted: 4,
      bytesTotal: 4,
      files: [],
      issues: [],
    };
    mocks.archiveRestoreJobs = [restored];
    mocks.restoreVerifiedArchive.mockResolvedValue(restored);
    const user = userEvent.setup();
    render(<App />);
    await user.click(await screen.findByRole('button', { name: 'Archive' }));
    const restore = await screen.findByRole('button', {
      name: 'Restore to Master Bin',
    });
    restore.focus();
    await user.keyboard('{Enter}');
    await waitFor(() =>
      expect(mocks.restoreVerifiedArchive).toHaveBeenCalledWith('backup-a'),
    );
    expect(
      await screen.findByText(/External originals were retained/),
    ).toBeVisible();
  });

  it('restores verified recordings directly from the selected returned project by keyboard', async () => {
    mocks.catalogue = {
      media: [],
      projects: [
        {
          id: 'project-a',
          name: 'Project Alpha',
          workingDirectory: 'C:\\Projects\\Project Alpha',
          mediaIds: [],
          notes: '',
          tags: [],
          createdAt: '2026-12-04T00:00:00Z',
        },
      ],
      updatedAt: '2026-12-04T00:00:00Z',
    };
    const restored: import('./bridge').ArchiveRestoreJob = {
      schemaVersion: 1,
      id: 'returned-restore-a',
      backupId: 'returned-project:project-a',
      projectId: 'project-a',
      state: 'completed',
      createdAt: '2026-12-04T00:00:00Z',
      updatedAt: '2026-12-04T00:01:00Z',
      filesCompleted: 1,
      bytesCompleted: 4,
      bytesTotal: 4,
      files: [],
      issues: [],
    };
    mocks.restoreReturnedProject.mockResolvedValue(restored);
    const user = userEvent.setup();
    render(<App />);
    await user.click(await screen.findByRole('button', { name: 'Archive' }));
    await user.click(
      screen.getByRole('combobox', { name: 'Project to back up' }),
    );
    await user.click(screen.getByRole('option', { name: /Project Alpha/ }));
    const restore = screen.getByRole('button', {
      name: 'Restore returned recordings to Master Bin',
    });
    restore.focus();
    await user.keyboard('{Enter}');
    await waitFor(() =>
      expect(mocks.restoreReturnedProject).toHaveBeenCalledWith('project-a'),
    );
    expect(
      await screen.findByText(/Returned-project originals were retained/),
    ).toBeVisible();
  });
  it('previews date, 24-hour and 12-hour folder tokens', () => {
    const now = new Date(2026, 9, 23, 17, 42, 9);
    expect(datePatternPreview('yyyymmdd', now)).toBe('20261023');
    expect(datePatternPreview('yyyy-MM-dd HH-mm', now)).toBe(
      '2026-10-23 17-42',
    );
    expect(datePatternPreview('yyyy MM dd hh-mm a', now)).toBe(
      '2026 10 23 05-42 PM',
    );
  });
  beforeEach(() => {
    localStorage.clear();
    resetLastHoveredRatioMemoryCache();
    mocks.native = true;
    mocks.settings = {
      deviceId: 'device-1',
      masterBinPath: 'C:\\Master',
      workingProjectsPath: 'C:\\Projects',
      catalogueInMasterBin: true,
      sharedCataloguePath: '',
      thumbnailCachePath: 'C:\\Cache',
      thumbnailCacheLimitBytes: 2147483648,
      hoverPreviewsEnabled: true,
      previewCacheLimitBytes: 536870912,
      playbackProxyCacheLimitBytes: 2147483648,
      thumbnailHoldFrame: 'first',
      previewPreloading: 'visible-nearby',
      previewRamCacheLimitBytes: 0,
      ingestDateOrganization: 'original-file-dates',
      dateFolderPattern: 'yyyymmdd',
      initializedCataloguePath: 'C:\\Master\\.pimp',
      projectPaths: {},
      startWithWindows: false,
      closeToTray: true,
      startupPage: 'Library',
      checkForUpdates: true,
      updateChannel: 'development',
      theme: 'graphite',
      density: 'comfortable',
      libraryThumbnailWidth: 240,
      showAttachedAudioSeparately: false,
      sidebarCollapsed: false,
      libraryFolderSort: 'newest',
      libraryFolderOrder: [],
      sdGrabberEnabled: true,
      sdGrabberAutoDetect: false,
      sdGrabberExtensions: ['mp4', 'wav'],
      sdGrabberSearchSubfolders: true,
      sdGrabberRememberDevices: true,
      sdGrabberRecognizedDeviceIds: [],
      resourceProfile: 'balanced',
      gentleScanning: true,
      increaseProcessingWhileIdle: true,
      resourceIdleDelayMinutes: 10,
      backgroundProcessingPaused: false,
    };
    mocks.saveSettings.mockReset();
    mocks.loadCatalogue.mockReset();
    mocks.loadCatalogue.mockImplementation(async () => mocks.catalogue);
    mocks.catalogueSignature.mockReset();
    mocks.catalogueSignature.mockResolvedValue('initial-signature');
    mocks.jobs = [];
    mocks.initializeIngestJobs.mockReset();
    mocks.initializeIngestJobs.mockImplementation(async () => mocks.jobs);
    mocks.backupJobs = [];
    mocks.initializeBackupJobs.mockReset();
    mocks.initializeBackupJobs.mockImplementation(async () => mocks.backupJobs);
    mocks.listBackupJobs.mockReset();
    mocks.listBackupJobs.mockImplementation(async () => mocks.backupJobs);
    mocks.discoverBackupGenerations.mockReset();
    mocks.discoverBackupGenerations.mockResolvedValue({
      root: 'E:\\Backups',
      manifestsInspected: 0,
      registered: 0,
      alreadyRegistered: 0,
      issues: [],
    });
    mocks.startProjectBackup.mockReset();
    mocks.retryProjectBackup.mockReset();
    mocks.cancelProjectBackup.mockReset();
    mocks.cancelProjectBackup.mockResolvedValue(undefined);
    mocks.verifyProjectBackup.mockReset();
    mocks.testProjectBackupRestore.mockReset();
    mocks.processingJobs = [];
    mocks.analysisResults = [];
    mocks.reviewProjectAnalysis.mockReset();
    mocks.recoverProjectAnalysis.mockReset();
    mocks.initializeProcessingJobs.mockReset();
    mocks.initializeProcessingJobs.mockImplementation(
      async () => mocks.processingJobs,
    );
    mocks.listProcessingJobs.mockReset();
    mocks.listProcessingJobs.mockImplementation(
      async () => mocks.processingJobs,
    );
    mocks.listAnalysisResults.mockReset();
    mocks.listAnalysisResults.mockImplementation(
      async () => mocks.analysisResults,
    );
    mocks.checkAudioTiming.mockReset();
    mocks.cancelAudioTiming.mockReset();
    mocks.enqueueProcessingJobs.mockReset();
    mocks.cancelProcessingJob.mockReset();
    mocks.pauseProcessingJob.mockReset();
    mocks.retryProcessingJob.mockReset();
    mocks.onProcessingStateChanged.mockReset();
    mocks.onProcessingStateChanged.mockResolvedValue(() => undefined);
    mocks.archiveRestoreJobs = [];
    mocks.initializeArchiveRestoreJobs.mockReset();
    mocks.initializeArchiveRestoreJobs.mockImplementation(
      async () => mocks.archiveRestoreJobs,
    );
    mocks.listArchiveRestoreJobs.mockReset();
    mocks.listArchiveRestoreJobs.mockImplementation(
      async () => mocks.archiveRestoreJobs,
    );
    mocks.restoreVerifiedArchive.mockReset();
    mocks.restoreReturnedProject.mockReset();
    mocks.cancelArchiveRestore.mockReset();
    mocks.cancelArchiveRestore.mockResolvedValue(undefined);
    mocks.onArchiveRestoreJobsChanged.mockReset();
    mocks.onArchiveRestoreJobsChanged.mockResolvedValue(() => undefined);
    mocks.clearCompletedIngestJobs.mockReset();
    mocks.clearCompletedIngestJobs.mockImplementation(
      async (jobId?: string) => {
        mocks.jobs = mocks.jobs.filter(
          (job) => job.state !== 'completed' || (jobId && job.id !== jobId),
        );
        return mocks.jobs;
      },
    );
    mocks.updateIngestFileMetadata.mockReset();
    mocks.setIngestCleanupAuthorization.mockReset();
    mocks.revealIngestCleanupIssue.mockReset();
    mocks.revealIngestCleanupIssue.mockResolvedValue(undefined);
    mocks.cleanupAcceptanceMode.mockReset();
    mocks.cleanupAcceptanceMode.mockResolvedValue(false);
    mocks.prepareCleanupAcceptanceFixture.mockReset();
    mocks.chooseCleanupAcceptanceReportDestination.mockReset();
    mocks.exportCleanupAcceptanceReport.mockReset();
    mocks.jobListener = undefined;
    mocks.catalogueListener = undefined;
    mocks.refreshMediaAvailability.mockReset();
    mocks.refreshMediaAvailability.mockResolvedValue(false);
    mocks.chooseMainPremiereProject.mockReset().mockResolvedValue('project-a');
    mocks.discoverReturnedProjects.mockReset();
    mocks.discoverReturnedProjects.mockResolvedValue({
      foldersInspected: 0,
      manifestsFound: 0,
      reassociated: 0,
      metadataRestored: 0,
      conflicts: 0,
      issues: [],
      cancelled: false,
    });
    mocks.listProjectUsageEvidence.mockReset();
    mocks.listProjectUsageEvidence.mockResolvedValue([]);
    mocks.rescan.mockReset();
    mocks.rescan.mockResolvedValue({
      scanned: 0,
      registered: 0,
      changed: 0,
      pending: 0,
      pendingDetails: {
        stabilizing: 0,
        needsFullVerification: 0,
        changedDuringScan: 0,
      },
      errors: 0,
      full: false,
      completedAt: '2026-10-26T00:00:00Z',
    });
    mocks.resolveMediaPath.mockReset();
    mocks.resolveMediaPath.mockResolvedValue('C:\\Master\\20261024\\clip.mp4');
    mocks.nativeDragThreshold.mockReset();
    mocks.nativeDragThreshold.mockResolvedValue({ horizontal: 4, vertical: 4 });
    mocks.startNativeMediaDrag.mockReset();
    mocks.startNativeMediaDrag.mockResolvedValue('cancelled');
    mocks.startNativeFolderDrag.mockReset();
    mocks.startNativeFolderDrag.mockResolvedValue('cancelled');
    mocks.resolveMediaPlaybackSource.mockReset();
    mocks.preparePlaybackProxy.mockReset();
    mocks.preparePlaybackProxy.mockResolvedValue(
      'asset://localhost/playback-proxy.mp4',
    );
    mocks.releasePlaybackProxy.mockReset();
    mocks.releasePlaybackProxy.mockResolvedValue(undefined);
    mocks.resolveMediaPlaybackSource.mockResolvedValue(
      'asset://localhost/clip.mp4',
    );
    mocks.setMediaThumbnailFrame.mockReset();
    mocks.setMediaThumbnailFrame.mockResolvedValue(
      'data:image/jpeg;base64,selected',
    );
    mocks.revealMediaInExplorer.mockReset();
    mocks.revealMediaInExplorer.mockResolvedValue(undefined);
    mocks.openMediaFolder.mockReset();
    mocks.openMediaFolder.mockResolvedValue(undefined);
    mocks.updaterConfiguration.mockReset();
    mocks.updaterConfiguration.mockResolvedValue({
      configured: false,
      channel: 'Development',
      endpoint:
        'https://github.com/Dubcodes/kairix-pimp/releases/download/{{target}}/latest.json',
      target: 'development-channel',
      reason:
        'Signed updates are not configured in this build. Use the reviewed NSIS installer from GitHub Releases.',
    });
    mocks.checkApprovedBetaUpdate.mockReset();
    mocks.checkApprovedBetaUpdate.mockResolvedValue(null);
    mocks.checkPublicReleases.mockReset();
    mocks.checkPublicReleases.mockResolvedValue(null);
    mocks.installApprovedBetaUpdate.mockReset();
    mocks.mediaToolsStatus.mockReset();
    mocks.mediaToolsStatus.mockResolvedValue({
      ffmpegAvailable: true,
      ffprobeAvailable: true,
    });
    mocks.logPlaybackEvent.mockReset();
    mocks.logPlaybackEvent.mockResolvedValue(undefined);
    mocks.chooseFiles.mockReset();
    mocks.chooseFiles.mockResolvedValue([]);
    mocks.chooseFolder.mockReset();
    mocks.chooseFolder.mockResolvedValue(undefined);
    mocks.reviewMediaRelocation.mockReset();
    mocks.approveMediaRelocation.mockReset();
    mocks.approveMediaRelocation.mockResolvedValue(0);
    mocks.revealLibraryFolder.mockReset();
    mocks.revealLibraryFolder.mockResolvedValue(undefined);
    mocks.inventorySources.mockReset();
    mocks.inventorySources.mockResolvedValue({
      planId: '00000000-0000-4000-8000-000000000001',
      files: [],
      excluded: [],
      issues: [],
      totalFileCount: 0,
      totalBytes: 0,
      copyFileCount: 0,
      copyBytes: 0,
      alreadyImportedFileCount: 0,
      alreadyImportedBytes: 0,
      attentionFileCount: 0,
      attentionBytes: 0,
    });
    mocks.inventorySdCard.mockReset();
    mocks.cancelInventory.mockReset();
    mocks.cancelInventory.mockResolvedValue(undefined);
    mocks.cancelBackgroundOperation.mockReset();
    mocks.cancelBackgroundOperation.mockResolvedValue(undefined);
    mocks.listBackgroundOperations.mockReset();
    mocks.getResourceGovernorStatus.mockReset();
    mocks.getResourceGovernorStatus.mockResolvedValue({
      profile: 'balanced',
      idleBoostActive: false,
      backgroundPaused: false,
      shutdown: false,
      activeBackgroundWorkers: 0,
      queuedWorkers: 0,
      averageWaitMillis: 0,
      volumes: [],
      waiting: [],
      recentErrors: [],
      systemActivity: {
        inputIdleSeconds: 0,
        cpuLoadPercent: 10,
        availableMemoryBytes: 8 * 1024 * 1024 * 1024,
        idleBoostEligible: false,
        reason: 'Waiting for the configured input-idle period',
      },
    });
    mocks.verifyDuplicateGroup.mockReset();
    mocks.verifyMediaIntegrity.mockReset();
    mocks.verifyMediaIntegrity.mockResolvedValue(true);
    mocks.listPendingVerification.mockReset();
    mocks.listPendingVerification.mockResolvedValue([]);
    mocks.finishIntegrityVerification.mockReset();
    mocks.finishIntegrityVerification.mockResolvedValue(undefined);
    mocks.listBackgroundOperations.mockResolvedValue([]);
    mocks.reapproveIngestDestinations.mockReset();
    mocks.replanIngestDestinations.mockReset();
    mocks.inventorySdCard.mockImplementation(mocks.inventorySources);
    mocks.listRemovableVolumes.mockReset();
    mocks.listRemovableVolumes.mockResolvedValue([]);
    mocks.updateMedia.mockReset();
    mocks.updateMedia.mockImplementation(async () => mocks.catalogue);
    mocks.openSupportLink.mockReset();
    mocks.openPublicReleaseInstaller.mockReset();
    mocks.openPublicReleaseInstaller.mockResolvedValue(undefined);
    mocks.retryProjectSynchronization.mockReset();
    mocks.retryProjectSynchronization.mockResolvedValue([]);
    mocks.inventoryProject.mockReset();
    mocks.reviewProjectFinalization.mockReset();
    mocks.cancelProjectFinalization.mockReset().mockResolvedValue(undefined);
    mocks.setProjectCompletion.mockReset();
    mocks.updateProject.mockReset();
    mocks.updateProject.mockImplementation(async () => mocks.catalogue);
    mocks.openProjectFolder.mockReset();
    mocks.openProjectFolder.mockResolvedValue(undefined);
    mocks.revealProjectAsset.mockReset();
    mocks.revealProjectAsset.mockResolvedValue(undefined);
    mocks.loadHoverPreview.mockReset();
    mocks.loadHoverPreviewStatuses.mockReset();
    mocks.loadHoverPreviewStatuses.mockResolvedValue([]);
    mocks.prepareHoverPreview.mockReset();
    mocks.prepareHoverPreview.mockResolvedValue(undefined);
    mocks.hoverPreviewCacheUsage.mockReset();
    mocks.hoverPreviewCacheUsage.mockResolvedValue(0);
    mocks.sharedHoverPreviewUsage.mockReset();
    mocks.sharedHoverPreviewUsage.mockResolvedValue(0);
    mocks.clearHoverPreviewCache.mockReset();
    mocks.clearHoverPreviewCache.mockResolvedValue(0);
    mocks.loadThumbnailSources.mockReset();
    mocks.loadThumbnailSources.mockResolvedValue({});
    mocks.prepareMediaThumbnail.mockReset();
    mocks.prepareMediaThumbnail.mockResolvedValue(undefined);
    mocks.choosePremiereManifestDestination.mockReset();
    mocks.choosePremiereManifestDestination.mockResolvedValue(undefined);
    mocks.exportPremiereManifest.mockReset();
    mocks.startIngest.mockReset();
    mocks.startIngest.mockResolvedValue({
      schemaVersion: 3,
      id: 'job-batch-tags',
      state: 'queued',
      createdAt: '2026-10-28T00:00:00Z',
      updatedAt: '2026-10-28T00:00:00Z',
      batchTimestamp: '2026-10-28T00:00:00Z',
      files: [],
      unsupported: [],
      failures: [],
      bytesTotal: 0,
      bytesTransferred: 0,
      filesCompleted: 0,
    });
    mocks.catalogue = { media: [], projects: [], updatedAt: '' };
  });

  it('opens, navigates and closes the in-window Clip Viewer without losing Library state', async () => {
    mocks.catalogue = {
      media: [
        {
          id: 'portrait-clip',
          relativePath: '20261104/portrait.mp4',
          originalFilename: 'portrait.mp4',
          sha256: 'portrait',
          captureDateProvenance: 'filesystem',
          ingestDate: '2026-11-05',
          fileType: 'mp4',
          tags: ['interview'],
          projectIds: [],
          notes: 'Opening shot',
          technical: {
            sizeBytes: 2_000,
            durationSeconds: 65,
            width: 1080,
            height: 1920,
            codec: 'h264',
            frameRate: 25,
          },
          available: true,
          needsReview: false,
        },
        {
          id: 'next-clip',
          relativePath: '20261104/next.mp4',
          originalFilename: 'next.mp4',
          sha256: 'next',
          captureDateProvenance: 'filesystem',
          ingestDate: '2026-11-04',
          fileType: 'mp4',
          tags: [],
          projectIds: [],
          notes: '',
          technical: { sizeBytes: 1_000, durationSeconds: 5 },
          available: true,
          needsReview: false,
        },
      ],
      projects: [],
      updatedAt: '2026-11-04T00:00:00Z',
    };
    const user = userEvent.setup();
    render(<App />);

    const portraitName = await screen.findByText('portrait.mp4');
    fireEvent.doubleClick(portraitName.closest('article')!);

    expect(
      await screen.findByRole('region', {
        name: 'Clip viewer for portrait.mp4',
      }),
    ).toHaveClass('portrait');
    const player = await screen.findByLabelText('Playback portrait.mp4');
    expect(player).toHaveAttribute('src', 'asset://localhost/clip.mp4');
    expect(player).toHaveAttribute('playsinline');
    expect(mocks.resolveMediaPlaybackSource).toHaveBeenCalledWith(
      'portrait-clip',
    );
    const play = vi.fn().mockResolvedValue(undefined);
    const pause = vi.fn();
    Object.defineProperties(player, {
      paused: { configurable: true, value: true },
      play: { configurable: true, value: play },
      pause: { configurable: true, value: pause },
    });
    const description = screen.getByRole('textbox', { name: /Description/ });
    await user.clear(description);
    await user.type(description, 'K space');
    fireEvent.keyDown(description, { key: ' ', code: 'Space' });
    fireEvent.keyDown(description, { key: 'z', ctrlKey: true });
    expect(description).toHaveValue('K space');
    expect(play).not.toHaveBeenCalled();
    expect(pause).not.toHaveBeenCalled();
    const tagCombo = screen.getByPlaceholderText('Add tags…');
    tagCombo.focus();
    fireEvent.keyDown(tagCombo, { key: 'k' });
    expect(play).not.toHaveBeenCalled();
    tagCombo.blur();
    fireEvent.keyDown(window, { key: 'k' });
    expect(play).toHaveBeenCalledTimes(1);
    Object.defineProperty(player, 'currentTime', {
      configurable: true,
      value: 12.5,
    });
    await user.click(
      screen.getByRole('button', { name: 'Use current video frame' }),
    );
    expect(mocks.setMediaThumbnailFrame).toHaveBeenCalledWith(
      'portrait-clip',
      12.5,
    );
    expect(
      await screen.findByText(/saved to the shared catalogue/i),
    ).toBeVisible();

    await user.click(screen.getByRole('button', { name: 'Next' }));
    expect(
      await screen.findByRole('region', { name: 'Clip viewer for next.mp4' }),
    ).toBeVisible();
    expect(mocks.resolveMediaPlaybackSource).toHaveBeenCalledWith('next-clip');

    const automaticProxy = deferred<string>();
    mocks.preparePlaybackProxy.mockReturnValueOnce(automaticProxy.promise);
    fireEvent.error(await screen.findByLabelText('Playback next.mp4'));
    expect(
      await screen.findByText('Preparing compatible preview'),
    ).toBeVisible();
    expect(mocks.preparePlaybackProxy).toHaveBeenCalledWith('next-clip');
    expect(mocks.logPlaybackEvent).toHaveBeenCalledWith(
      'error',
      expect.stringContaining('code 0'),
    );
    automaticProxy.resolve('asset://localhost/playback-proxy.mp4');
    const proxyPlayer = await screen.findByLabelText('Playback next.mp4');
    expect(proxyPlayer).toHaveAttribute(
      'src',
      'asset://localhost/playback-proxy.mp4',
    );
    fireEvent.loadedMetadata(proxyPlayer);
    fireEvent.loadedData(proxyPlayer);
    fireEvent.playing(proxyPlayer);
    fireEvent.seeking(proxyPlayer);
    fireEvent.seeked(proxyPlayer);
    expect(mocks.logPlaybackEvent).toHaveBeenCalledWith(
      'metadata-loaded',
      expect.stringContaining('metadata loaded in'),
    );

    await user.click(screen.getByRole('button', { name: 'Back to Library' }));
    expect(
      screen.getByRole('heading', { name: 'Media library' }),
    ).toBeVisible();
    expect(
      screen.getByRole('checkbox', { name: 'Select next.mp4' }),
    ).toBeChecked();
    await user.click(screen.getByRole('button', { name: 'Settings' }));
    await user.click(screen.getByRole('button', { name: 'Diagnostics' }));
    expect(screen.getByText(/first frame \d+ ms/)).toBeVisible();
    expect(screen.getByText(/proxy \d+ ms/)).toBeVisible();
    await user.click(screen.getByRole('button', { name: 'Library' }));
    mocks.resolveMediaPlaybackSource.mockResolvedValueOnce(
      'asset://localhost/playback-proxy.mp4',
    );
    fireEvent.doubleClick(screen.getByText('next.mp4').closest('article')!);
    expect(await screen.findByLabelText('Playback next.mp4')).toHaveAttribute(
      'src',
      'asset://localhost/playback-proxy.mp4',
    );
    expect(mocks.preparePlaybackProxy).toHaveBeenCalledTimes(1);
  });

  it('separates active, completed and attention jobs and clears one completed entry', async () => {
    mocks.jobs = [
      testJob('active', 'copying'),
      testJob('complete', 'completed'),
      testJob('failed', 'failed'),
    ];
    const user = userEvent.setup();
    render(<App />);

    await user.click(
      await screen.findByRole('button', { name: /1 active · 25%/ }),
    );
    expect(screen.getByText('Active 1')).toBeVisible();
    expect(screen.getByText('Completed 1')).toBeVisible();
    expect(screen.getByText('Needs attention 1')).toBeVisible();
    expect(screen.queryByText(/copied and verified/)).not.toBeInTheDocument();

    await user.click(
      screen.getByRole('button', { name: 'Completed history (1)' }),
    );
    expect(screen.getByText(/1 file copied and verified/)).toBeVisible();
    await user.click(screen.getByRole('button', { name: 'Clear' }));
    await waitFor(() =>
      expect(mocks.clearCompletedIngestJobs).toHaveBeenCalledWith('complete'),
    );
    expect(screen.queryByText('Completed 1')).not.toBeInTheDocument();
    expect(screen.getByText('Completed 0')).toBeVisible();
    expect(screen.getByText('Needs attention 1')).toBeVisible();
  });

  it('shows all ingests complete and removes the indicator after clearing history', async () => {
    mocks.jobs = [
      testJob('complete-1', 'completed'),
      testJob('complete-2', 'completed'),
    ];
    const user = userEvent.setup();
    render(<App />);

    await user.click(
      await screen.findByRole('button', { name: 'All ingests complete' }),
    );
    expect(screen.getByText('Completed 2')).toBeVisible();
    expect(screen.getAllByText('All ingests complete')).toHaveLength(2);
    await user.click(screen.getByRole('button', { name: 'Clear Completed' }));
    await waitFor(() =>
      expect(mocks.clearCompletedIngestJobs).toHaveBeenCalledWith(undefined),
    );
    expect(
      screen.queryByRole('button', { name: 'All ingests complete' }),
    ).not.toBeInTheDocument();
  });

  it('offers an explicit retry for pending project manifest synchronization', async () => {
    mocks.catalogue = {
      media: [],
      projects: [
        {
          id: 'project-a',
          name: 'Simple Vlog 057',
          workingDirectory: 'C:\\Projects\\Simple Vlog 057',
          mediaIds: [],
          notes: '',
          tags: [],
          createdAt: '2026-10-28T00:00:00Z',
        },
      ],
      issues: [
        {
          code: 'project-manifest-pending',
          source: 'project-a',
          detail: 'Manifest synchronization is pending.',
        },
      ],
      updatedAt: '2026-10-28T00:00:00Z',
    };
    const user = userEvent.setup();
    render(<App />);
    await user.click(await screen.findByRole('button', { name: 'Projects' }));
    await user.click(
      screen.getByRole('button', { name: 'Retry project synchronization' }),
    );
    await waitFor(() =>
      expect(mocks.retryProjectSynchronization).toHaveBeenCalledWith(
        'project-a',
      ),
    );
    expect(
      await screen.findByText('Project manifest synchronization completed.'),
    ).toBeVisible();
  });

  const reviewFixture = {
    projectId: 'project-a',
    generatedAt: '2026-12-27T01:00:00Z',
    premiereEvidenceState: 'incomplete',
    issues: ['Time base unknown'],
    missingFiles: ['offline.mov'],
    unresolvedDependencies: ['source.mp4'],
    collectedRecordings: [
      {
        mediaId: 'm1',
        masterRelativePath: 'Day 1/video.mp4',
        projectRelativePath: 'Media/copy.mp4',
        sizeBytes: 350,
      },
    ],
    sharedWithUnfinishedProjects: [
      { mediaId: 'm1', unfinishedProjectIds: ['project-b'] },
    ],
    coverage: {
      mainPremiereProject: 'Main.prproj',
      uncollected: [{ mediaId: 'm2', masterRelativePath: 'Day 1/audio.wav' }],
      bytesHashed: 350,
      reusedMatches: 1,
    },
    archiveComplete: false,
  };
  const openReviewFixture = async (saved: object = {}) => {
    const project = {
      id: 'project-a',
      name: 'Field shoot',
      workingDirectory: '.',
      mediaIds: [],
      notes: '',
      tags: [],
      createdAt: '2026-01-01T00:00:00Z',
    };
    mocks.catalogue = {
      media: [
        {
          id: 'm2',
          originalFilename: 'audio.wav',
          relativePath: 'Day 1/audio.wav',
          sha256: 'test',
          fileType: 'wav',
          ingestDate: '2026-01-01T00:00:00Z',
          captureDateProvenance: 'unknown',
          tags: [],
          notes: '',
          projectIds: [],
          available: true,
          technical: { sizeBytes: 120 },
          needsReview: false,
        },
      ],
      projects: [project, { ...project, id: 'project-b', name: 'Follow-up' }],
      updatedAt: project.createdAt,
    };
    mocks.inventoryProject.mockResolvedValue({
      projectId: 'project-a',
      rootPath: 'Studio',
      items: [],
      itemCount: 0,
      sizeBytes: 0,
      scannedAt: project.createdAt,
      ...saved,
    });
    const user = userEvent.setup();
    render(<App />);
    await user.click(await screen.findByRole('button', { name: 'Projects' }));
    await user.click(
      screen.getByRole('button', { name: /Field shoot.*0 assigned/ }),
    );
    const review = await screen.findByRole('button', {
      name: 'Review before archiving',
    });
    await waitFor(() => expect(review).toBeEnabled());
    return { user, review };
  };
  it('reviews project coverage by keyboard without completing the project', async () => {
    mocks.reviewProjectFinalization.mockResolvedValue(reviewFixture);
    const { user, review } = await openReviewFixture();
    review.focus();
    await user.keyboard('{Enter}');
    expect(mocks.reviewProjectFinalization).toHaveBeenCalledWith(
      'project-a',
      false,
    );
    const report = within(
      await screen.findByRole('region', {
        name: 'Project finalization report',
      }),
    );
    expect(report.getByText('Read-only project review')).toBeVisible();
    expect(report.getByText(/350 B hashed/)).toBeVisible();
    expect(report.getByText(/Premiere evidence .*incomplete/)).toBeVisible();
    for (const [heading, filename] of [
      [/Linked files without/, /Day 1\/audio.wav/],
      [/Other active project assignments/, /video.mp4 .*Follow-up/],
      [/Missing file paths/, /offline.mov/],
      [/Matched project and Master Bin paths/, /Media\/copy.mp4/],
    ]) {
      await user.click(report.getByText(heading));
      expect(await report.findByText(filename)).toBeVisible();
    }
    expect(mocks.setProjectCompletion).not.toHaveBeenCalled();
    expect(
      screen.getByRole('button', { name: 'Mark as completed' }),
    ).toBeEnabled();
  });
  it('returns focus to the review action when the temporary report is closed', async () => {
    mocks.reviewProjectFinalization.mockResolvedValue(reviewFixture);
    const { user, review } = await openReviewFixture();
    await user.click(review);
    const close = await screen.findByRole('button', { name: 'Close review' });
    close.focus();
    await user.keyboard('{Enter}');
    expect(review).toHaveFocus();
    expect(screen.queryByText('Read-only project review')).toBeNull();
  });
  it('filters unmatched files and opens the original recording by stable ID', async () => {
    const gaps = Array.from({ length: 11 }, (_, i) => ({
      mediaId: 'other' + i,
      masterRelativePath: `Day 2/shot-${i}.mp4`,
    }));
    mocks.reviewProjectFinalization.mockResolvedValue({
      ...reviewFixture,
      coverage: {
        ...reviewFixture.coverage,
        uncollected: [...gaps, ...reviewFixture.coverage.uncollected],
      },
    });
    const { user, review } = await openReviewFixture();
    await user.click(review);
    await user.click(await screen.findByText(/Linked files without a matched/));
    const search = await screen.findByRole('searchbox', {
      name: /Search Linked files/,
    });
    await user.type(search, 'audio');
    expect(screen.queryByText('Day 2/shot-2.mp4')).toBeNull();
    const locate = screen.getByRole('button', {
      name: 'Show Day 1/audio.wav in Library',
    });
    locate.focus();
    await user.keyboard('{Enter}');
    expect(
      await screen.findByRole('checkbox', { name: 'Select audio.wav' }),
    ).toBeChecked();
  });
  const checkedFixture = {
    ...reviewFixture,
    premiereEvidenceState: 'current',
    issues: [],
    missingFiles: [],
    unresolvedDependencies: [],
    coverage: {
      ...reviewFixture.coverage,
      uncollected: [],
      reusedMatches: 0,
      archiveCheck: {
        outsideProject: [],
        absoluteLocal: [],
        relativeMatches: ['Media/copy.mp4'],
      },
    },
  };
  it('checks archive links by keyboard, shows external targets and restores focus', async () => {
    mocks.reviewProjectFinalization.mockResolvedValue({
      ...checkedFixture,
      coverage: {
        ...checkedFixture.coverage,
        archiveCheck: {
          ...checkedFixture.coverage.archiveCheck,
          outsideProject: [
            'Master Bin — clip.mp4 — matching copy in Media/copy.mp4',
          ],
          absoluteLocal: ['Z:/Shoot/Media/audio.wav'],
        },
      },
    });
    const { user } = await openReviewFixture();
    const check = screen.getByRole('button', {
      name: 'Check archive dependencies',
    });
    expect(check).toHaveAccessibleDescription(
      /rereads eligible project copies/,
    );
    check.focus();
    await user.keyboard('{Enter}');
    expect(mocks.reviewProjectFinalization).toHaveBeenCalledWith(
      'project-a',
      true,
    );
    expect(await screen.findByText('Dependencies need review')).toBeVisible();
    expect(screen.getByText(/Absolute paths may break/)).toBeVisible();
    await user.click(screen.getByText(/Outside the project folder/));
    expect(await screen.findByText(/matching copy in Media/)).toBeVisible();
    await user.click(screen.getByText(/Absolute paths inside/));
    expect(await screen.findByText('Z:/Shoot/Media/audio.wav')).toBeVisible();
    await user.click(screen.getByRole('button', { name: 'Close review' }));
    expect(check).toHaveFocus();
    expect(mocks.setProjectCompletion).not.toHaveBeenCalled();
  });
  it('distinguishes relative file matches from independent archive acceptance', async () => {
    mocks.reviewProjectFinalization.mockResolvedValue(checkedFixture);
    const { user } = await openReviewFixture();
    const check = screen.getByRole('button', {
      name: 'Check archive dependencies',
    });
    await user.click(check);
    expect(
      await screen.findByText(
        /All recognized paths have matching relative copies/,
      ),
    ).toBeVisible();
    expect(screen.getByText(/never authorizes deletion/)).toBeVisible();
    await user.click(screen.getByText(/Relative paths with verified copies/));
    expect(await screen.findByText('Media/copy.mp4')).toBeVisible();
    mocks.reviewProjectFinalization.mockResolvedValue({
      ...checkedFixture,
      premiereEvidenceState: 'incomplete',
    });
    await user.click(check);
    expect(await screen.findByText('Dependencies need review')).toBeVisible();
    mocks.reviewProjectFinalization.mockResolvedValue(reviewFixture);
    await user.click(check);
    expect(
      await screen.findByText(/Archive results are unavailable/),
    ).toBeVisible();
    expect(screen.queryByText('Archive dependency check')).toBeNull();
    expect(mocks.setProjectCompletion).not.toHaveBeenCalled();
  });
  it('can cancel an archive check without completing the project', async () => {
    let reject!: (error: Error) => void;
    mocks.reviewProjectFinalization.mockReturnValue(
      new Promise((_, fail) => {
        reject = fail;
      }),
    );
    const { user, review } = await openReviewFixture();
    await user.click(
      screen.getByRole('button', { name: 'Check archive dependencies' }),
    );
    expect(review).toBeDisabled();
    const cancel = await screen.findByRole('button', {
      name: 'Cancel archive check',
    });
    cancel.focus();
    await user.keyboard('{Enter}');
    expect(mocks.cancelProjectFinalization).toHaveBeenCalledOnce();
    await act(async () => reject(new Error('Archive check cancelled safely')));
    expect(
      await screen.findByText('Archive check cancelled safely'),
    ).toBeVisible();
    expect(review).toBeEnabled();
    expect(mocks.setProjectCompletion).not.toHaveBeenCalled();
  });
  it('can inspect a saved legacy report without running another review', async () => {
    const { user } = await openReviewFixture({
      savedFinalization: { ...reviewFixture, coverage: undefined },
    });
    await user.click(await screen.findByText(/View saved finalization report/));
    expect(screen.getByText(/Historical snapshot/)).toBeVisible();
    expect(screen.getByText(/predates collection coverage/)).toBeVisible();
    expect(mocks.reviewProjectFinalization).not.toHaveBeenCalled();
    expect(mocks.setProjectCompletion).not.toHaveBeenCalled();
  });
  it('shows invalid saved evidence and cancels review without a status change', async () => {
    let rejectReview!: (error: Error) => void;
    mocks.reviewProjectFinalization.mockReturnValue(
      new Promise((_, reject) => {
        rejectReview = reject;
      }),
    );
    const { user, review } = await openReviewFixture({
      savedFinalizationError: 'Unrecognized schema',
    });
    expect(
      screen.getByText(/Saved report unavailable.*Unrecognized schema/),
    ).toBeVisible();
    await user.click(review);
    expect(
      screen.getByRole('button', { name: 'Mark as completed' }),
    ).toBeDisabled();
    const cancel = screen.getByRole('button', { name: 'Cancel review' });
    cancel.focus();
    await user.keyboard('{Enter}');
    expect(mocks.cancelProjectFinalization).toHaveBeenCalledOnce();
    await act(async () => rejectReview(new Error('Review cancelled safely')));
    expect(await screen.findByText('Review cancelled safely')).toBeVisible();
    expect(review).toBeEnabled();
    expect(mocks.setProjectCompletion).not.toHaveBeenCalled();
  });
  it('discards review results after leaving the project', async () => {
    let finish!: (value: typeof reviewFixture) => void;
    mocks.reviewProjectFinalization.mockReturnValue(
      new Promise((resolve) => {
        finish = resolve;
      }),
    );
    const { user, review } = await openReviewFixture();
    await user.click(review);
    await user.click(screen.getByRole('button', { name: /Back to Projects/ }));
    await user.click(
      screen.getByRole('button', { name: /Field shoot.*0 assigned/ }),
    );
    await act(async () => finish(reviewFixture));
    expect(
      screen.queryByText('Read-only project review'),
    ).not.toBeInTheDocument();
  });

  it('marks projects from the keyboard-accessible context menu and shows safety evidence', async () => {
    const project = {
      id: 'project-a',
      name: 'Final Cut',
      workingDirectory: 'C:\\Projects\\Final Cut',
      mediaIds: [],
      notes: '',
      tags: [],
      createdAt: '2026-12-03T00:00:00Z',
    };
    mocks.catalogue = {
      media: [],
      projects: [project],
      updatedAt: '2026-12-03T00:00:00Z',
    };
    mocks.setProjectCompletion.mockResolvedValue({
      project: { ...project, completedAt: '2026-12-03T01:00:00Z' },
      portableMetadataPath: '.pimp-project-metadata.json',
      report: {
        projectId: 'project-a',
        generatedAt: '2026-12-03T01:00:00Z',
        collectedRecordings: [],
        unresolvedDependencies: ['offline.mov'],
        missingFiles: [],
        sharedWithUnfinishedProjects: [],
        issues: [],
        archiveComplete: false,
      },
    });
    const user = userEvent.setup();
    render(<App />);
    await user.click(await screen.findByRole('button', { name: 'Projects' }));
    const card = screen.getByRole('button', { name: /Final Cut/ });
    card.focus();
    await user.keyboard('{Shift>}{F10}{/Shift}');
    const menu = screen.getByRole('menu', { name: 'Project context menu' });
    await user.click(
      within(menu).getByRole('menuitem', { name: /Mark as completed/ }),
    );
    await waitFor(() =>
      expect(mocks.setProjectCompletion).toHaveBeenCalledWith(
        'project-a',
        true,
      ),
    );
    expect(
      await screen.findByRole('region', {
        name: 'Project finalization report',
      }),
    ).toBeVisible();
    expect(screen.getByText(/never authorizes deletion/i)).toBeVisible();
  });

  it('reopens completed projects without implying archive or cleanup state', async () => {
    const project = {
      id: 'project-a',
      name: 'Completed Cut',
      workingDirectory: 'C:\\Projects\\Completed Cut',
      mediaIds: [],
      notes: '',
      tags: [],
      createdAt: '2026-12-02T00:00:00Z',
      completedAt: '2026-12-03T00:00:00Z',
    };
    mocks.catalogue = {
      media: [],
      projects: [project],
      updatedAt: '2026-12-03T00:00:00Z',
    };
    mocks.setProjectCompletion.mockResolvedValue({
      project: {
        ...project,
        completedAt: undefined,
        reopenedAt: '2026-12-03T02:00:00Z',
      },
      portableMetadataPath: '.pimp-project-metadata.json',
      report: {
        projectId: 'project-a',
        generatedAt: '2026-12-03T00:00:00Z',
        collectedRecordings: [],
        unresolvedDependencies: [],
        missingFiles: [],
        sharedWithUnfinishedProjects: [],
        issues: [],
        archiveComplete: false,
      },
    });
    const user = userEvent.setup();
    render(<App />);
    await user.click(await screen.findByRole('button', { name: 'Projects' }));
    const card = screen.getByRole('button', { name: /Completed Cut/ });
    card.focus();
    await user.keyboard('{Shift>}{F10}{/Shift}');
    await user.click(
      within(
        screen.getByRole('menu', { name: 'Project context menu' }),
      ).getByRole('menuitem', { name: /Reopen project/ }),
    );
    await waitFor(() =>
      expect(mocks.setProjectCompletion).toHaveBeenCalledWith(
        'project-a',
        false,
      ),
    );
    expect(screen.getByText(/never authorizes deletion/i)).toBeVisible();
  });

  it('opens a read-only project workspace and manages linked logical recordings', async () => {
    mocks.catalogue = {
      media: [
        {
          id: 'video',
          relativePath: '20261028/DJI_0001.MP4',
          originalFilename: 'DJI_0001.MP4',
          sha256: 'video',
          captureDate: '2026-10-28T00:00:00Z',
          captureDateProvenance: 'filesystem',
          ingestDate: '2026-10-28',
          fileType: 'mp4',
          tags: ['vlog'],
          projectIds: ['project-a'],
          notes: '',
          favourite: true,
          technical: { sizeBytes: 100 },
          attachedAudioId: 'audio',
          available: true,
          needsReview: false,
        },
        {
          id: 'audio',
          relativePath: '20261028/DJI_0001.WAV',
          originalFilename: 'DJI_0001.WAV',
          sha256: 'audio',
          captureDateProvenance: 'filesystem',
          ingestDate: '2026-10-28',
          fileType: 'wav',
          tags: [],
          projectIds: ['project-a'],
          notes: '',
          technical: { sizeBytes: 20 },
          available: true,
          needsReview: false,
        },
        {
          id: 'graphic',
          relativePath: '20261028/title.png',
          originalFilename: 'title.png',
          sha256: 'graphic',
          captureDateProvenance: 'filesystem',
          ingestDate: '2026-10-28',
          fileType: 'png',
          tags: [],
          projectIds: [],
          notes: '',
          technical: { sizeBytes: 10 },
          available: true,
          needsReview: false,
        },
      ],
      projects: [
        {
          id: 'project-a',
          name: 'Simple Vlog 057',
          workingDirectory: 'C:\\Projects\\Simple Vlog 057',
          mediaIds: ['video'],
          notes: 'Original notes',
          tags: ['vlog'],
          createdAt: '2026-10-28T00:00:00Z',
        },
      ],
      updatedAt: '2026-10-28T00:00:00Z',
    };
    mocks.inventoryProject.mockResolvedValue({
      projectId: 'project-a',
      rootPath: 'C:\\Projects\\Simple Vlog 057',
      itemCount: 3,
      sizeBytes: 300,
      mainPremiereProject: 'Simple Vlog 057.prproj',
      scannedAt: '2026-10-28T01:00:00Z',
      premiereIndex: {
        parserVersion: 'pimp-prproj-1',
        sourceRelativePath: 'Simple Vlog 057.prproj',
        sourceFingerprint: 'fixture-hash',
        sourceModifiedMillis: 1,
        indexedAt: '2026-10-28T01:00:00Z',
        status: 'partial',
        formatVersion: '42',
        mediaReferences: [
          {
            path: 'C:\\Master\\20261028\\DJI_0001.MP4',
            evidence: 'imported-into-saved-project',
            mediaId: 'video',
            sequenceIds: [],
            timelinePlacements: 0,
          },
          {
            path: 'D:\\Historical\\offline.mp4',
            evidence: 'historical-reference-supported',
            sequenceIds: [],
            timelinePlacements: 0,
          },
          {
            path: 'D:\\Unclassified\\arbitrary.mp4',
            evidence: 'unclassified-project-reference',
            sequenceIds: [],
            timelinePlacements: 0,
          },
        ],
        sequences: [
          {
            id: 'sequence-main',
            name: 'Main Edit',
            nested: false,
            mediaPaths: [],
            timelinePlacements: 0,
          },
          {
            id: 'sequence-nested',
            name: 'Opening',
            nested: true,
            mediaPaths: [],
            timelinePlacements: 0,
          },
        ],
        bins: ['Media'],
        issues: [
          'Timeline track-item media relationships were not established; usage remains unknown',
        ],
      },
      items: [
        {
          relativePath: 'Simple Vlog 057.prproj',
          name: 'Simple Vlog 057.prproj',
          category: 'premiere-project',
          sizeBytes: 100,
        },
        {
          relativePath: 'Adobe Premiere Pro Auto-Save/backup.prproj',
          name: 'backup.prproj',
          category: 'premiere-auto-save',
          sizeBytes: 100,
        },
        {
          relativePath: 'Exports/final.mp4',
          name: 'final.mp4',
          category: 'exports',
          sizeBytes: 100,
        },
      ],
    });
    mocks.updateMedia.mockImplementation(async () => mocks.catalogue);
    const user = userEvent.setup();
    render(<App />);
    await user.click(await screen.findByRole('button', { name: 'Projects' }));
    await user.click(
      screen.getByRole('button', { name: /Simple Vlog 057.*1 assigned/ }),
    );
    expect(await screen.findByText('Saved-project observation')).toBeVisible();
    expect(screen.getByText('Main Edit')).toBeVisible();
    expect(screen.getByText(/Matched to Master Bin ID/)).toBeVisible();
    expect(screen.getAllByText(/Unresolved/)[0]).toBeVisible();
    expect(screen.getByText('Imported')).toBeVisible();
    expect(screen.getAllByText('Unknown').length).toBeGreaterThanOrEqual(2);
    expect(
      screen.getByText(/Historical · supported by prior observation/),
    ).toBeVisible();
    expect(screen.getByText(/Unclassified project reference/)).toBeVisible();
    await user.click(screen.getByRole('button', { name: /Main Edit/ }));
    expect(screen.getByText('Main Edit recordings')).toBeVisible();

    expect(
      (await screen.findAllByText('Simple Vlog 057.prproj'))[0],
    ).toBeVisible();
    expect(screen.getByText('Premiere auto-saves')).toBeVisible();
    expect(screen.getByText('Exports')).toBeVisible();
    await user.click(
      screen.getByRole('button', { name: /Open project folder/ }),
    );
    expect(mocks.openProjectFolder).toHaveBeenCalledWith('project-a');

    await user.click(screen.getByRole('checkbox', { name: /DJI_0001.MP4/ }));
    await user.click(screen.getByRole('button', { name: 'Mark favourite' }));
    expect(mocks.updateMedia).toHaveBeenCalledWith({
      mediaIds: ['video', 'audio'],
      favourite: true,
    });
    const recordingNotes = screen.getByRole('textbox', {
      name: 'Recording description',
    });
    await user.type(recordingNotes, 'Primary clip note');
    await user.click(screen.getByRole('button', { name: 'Save description' }));
    expect(mocks.updateMedia).toHaveBeenCalledWith({
      mediaIds: ['video'],
      notes: 'Primary clip note',
    });
    await user.click(screen.getAllByRole('button', { name: 'Reveal' })[0]);
    expect(mocks.revealMediaInExplorer).toHaveBeenCalledWith('video');
    expect(
      screen.getByRole('checkbox', { name: /DJI_0001.MP4/ }),
    ).toBeChecked();
    await user.click(
      screen.getByRole('button', { name: 'Copy original paths' }),
    );
    await waitFor(() =>
      expect(mocks.resolveMediaPath).toHaveBeenCalledWith('audio'),
    );
    await user.click(screen.getByRole('button', { name: 'Remove assignment' }));
    expect(mocks.updateMedia).toHaveBeenCalledWith({
      mediaIds: ['video', 'audio'],
      removeProjectIds: ['project-a'],
    });

    expect(
      screen.queryByRole('checkbox', { name: /title.png/ }),
    ).not.toBeInTheDocument();
    await user.click(
      screen.getByRole('button', { name: 'Available to add (1)' }),
    );
    await user.click(screen.getByRole('checkbox', { name: /title.png/ }));
    await user.click(screen.getByRole('button', { name: 'Add to project' }));
    expect(mocks.updateMedia).toHaveBeenCalledWith({
      mediaIds: ['graphic'],
      addProjectIds: ['project-a'],
    });

    const notes = screen.getByRole('textbox', {
      name: 'Description and notes',
    });
    await user.clear(notes);
    await user.type(notes, 'Updated project notes');
    await user.click(
      screen.getByRole('button', { name: 'Save project information' }),
    );
    expect(mocks.updateProject).toHaveBeenCalledWith({
      projectId: 'project-a',
      notes: 'Updated project notes',
      tags: ['vlog'],
    });

    screen.getAllByRole('button', { name: 'View in Library' })[0].focus();
    await user.keyboard('{Enter}');
    expect(
      screen.getByRole('heading', { name: 'Media library' }),
    ).toBeVisible();
    await waitFor(() =>
      expect(
        screen.getByRole('option', { name: /DJI_0001.MP4/ }),
      ).toHaveFocus(),
    );
    await user.click(screen.getByRole('button', { name: 'Simple Vlog 057' }));
    expect(
      screen.getByRole('heading', { name: 'Simple Vlog 057' }),
    ).toBeVisible();
  });

  it('keeps available project recordings collapsed and paginates mounted rows', async () => {
    mocks.catalogue = {
      media: Array.from({ length: 120 }, (_, index) => ({
        id: `available-${index}`,
        relativePath: `20261105/clip-${String(index).padStart(4, '0')}.mp4`,
        originalFilename: `clip-${String(index).padStart(4, '0')}.mp4`,
        sha256: `sha-${index}`,
        captureDateProvenance: 'filesystem',
        ingestDate: '2026-11-05',
        fileType: 'mp4',
        tags: index === 119 ? ['interview'] : [],
        projectIds: [],
        notes: '',
        technical: { sizeBytes: 100 },
        available: true,
        needsReview: false,
      })),
      projects: [
        {
          id: 'project-a',
          name: 'Large project',
          workingDirectory: 'C:\\Projects\\Large',
          mediaIds: [],
          notes: '',
          tags: [],
          createdAt: '2026-11-05T00:00:00Z',
        },
      ],
      updatedAt: '2026-11-05T00:00:00Z',
    };
    mocks.inventoryProject.mockResolvedValue({
      projectId: 'project-a',
      rootPath: 'C:\\Projects\\Large',
      itemCount: 0,
      sizeBytes: 0,
      scannedAt: '2026-11-05T00:00:00Z',
      items: [],
    });
    const user = userEvent.setup();
    render(<App />);
    await user.click(await screen.findByRole('button', { name: 'Projects' }));
    await user.click(
      screen.getByRole('button', { name: /Large project.*0 assigned/ }),
    );

    const toggle = await screen.findByRole('button', {
      name: 'Available to add (120)',
    });
    expect(toggle).toHaveAttribute('aria-expanded', 'false');
    expect(
      screen.queryByRole('checkbox', { name: 'Select clip-0000.mp4' }),
    ).not.toBeInTheDocument();
    await user.click(toggle);
    expect(
      screen.getAllByRole('checkbox', { name: /Select clip-/ }),
    ).toHaveLength(50);
    expect(screen.getByText('Page 1 of 3')).toBeVisible();
    await user.click(screen.getByRole('button', { name: 'Next' }));
    expect(
      screen.getByRole('checkbox', { name: 'Select clip-0050.mp4' }),
    ).toBeVisible();
    expect(
      screen.queryByRole('checkbox', { name: 'Select clip-0000.mp4' }),
    ).not.toBeInTheDocument();

    const availableSearch = screen.getByRole('textbox', {
      name: 'Search available recordings',
    });
    await user.type(availableSearch, 'clip-0119');
    expect(
      screen.getByRole('checkbox', { name: 'Select clip-0119.mp4' }),
    ).toBeVisible();
    expect(
      screen.getAllByRole('checkbox', { name: /Select clip-/ }),
    ).toHaveLength(1);
    await user.clear(availableSearch);
    await user.click(
      screen.getByRole('combobox', {
        name: 'Filter available recordings by tags',
      }),
    );
    await user.click(screen.getByRole('option', { name: 'interview' }));
    expect(
      screen.getByRole('checkbox', { name: 'Select clip-0119.mp4' }),
    ).toBeVisible();
    expect(
      screen.getAllByRole('checkbox', { name: /Select clip-/ }),
    ).toHaveLength(1);
  });

  it('ignores superseded project inventory results and failures', async () => {
    mocks.catalogue = {
      media: [],
      projects: [
        {
          id: 'project-a',
          name: 'Project A',
          workingDirectory: 'C:\\Projects\\A',
          mediaIds: [],
          notes: '',
          tags: [],
          createdAt: '2026-10-28T00:00:00Z',
        },
        {
          id: 'project-b',
          name: 'Project B',
          workingDirectory: 'C:\\Projects\\B',
          mediaIds: [],
          notes: '',
          tags: [],
          createdAt: '2026-10-28T00:00:00Z',
        },
      ],
      updatedAt: '2026-10-28T00:00:00Z',
    };
    const first = deferred<import('./bridge').ProjectInventory>();
    const second = deferred<import('./bridge').ProjectInventory>();
    mocks.inventoryProject
      .mockImplementationOnce(() => first.promise)
      .mockImplementationOnce(() => second.promise);
    const user = userEvent.setup();
    render(<App />);
    await user.click(await screen.findByRole('button', { name: 'Projects' }));
    await user.click(
      screen.getByRole('button', { name: /Project A.*0 assigned/ }),
    );
    await user.click(screen.getByRole('button', { name: /Back to Projects/ }));
    await user.click(
      screen.getByRole('button', { name: /Project B.*0 assigned/ }),
    );

    second.resolve({
      projectId: 'project-b',
      rootPath: 'C:\\Projects\\B',
      itemCount: 1,
      sizeBytes: 10,
      mainPremiereProject: 'Project B.prproj',
      scannedAt: '2026-10-28T01:00:00Z',
      items: [],
    });
    expect(await screen.findByText('Project B.prproj')).toBeVisible();
    first.reject(new Error('Project A drive disappeared'));
    await act(async () => first.promise.catch(() => undefined));
    expect(screen.getByText('Project B.prproj')).toBeVisible();
    expect(
      screen.queryByText(/Project A drive disappeared/),
    ).not.toBeInTheDocument();
    expect(
      screen.getByRole('button', { name: 'Refresh inventory' }),
    ).toBeEnabled();
  });

  it('shows a useful persisted empty library without demo media', async () => {
    render(<App />);
    expect(await screen.findByText('Your Master Bin is ready')).toBeVisible();
    expect(screen.queryByText('PIMP_MASTER_001.MP4')).not.toBeInTheDocument();
  });

  it('scrubs immediately, persists once on exit and restores the last hovered frame', async () => {
    mocks.settings.thumbnailHoldFrame = 'last-hovered';
    mocks.catalogue = {
      media: [
        {
          id: 'hover-video',
          relativePath: '20261028/hover.mp4',
          originalFilename: 'hover.mp4',
          sha256: 'hover-sha',
          captureDateProvenance: 'filesystem',
          ingestDate: '2026-10-28',
          fileType: 'mp4',
          tags: [],
          projectIds: [],
          notes: '',
          technical: { sizeBytes: 100, durationSeconds: 100 },
          thumbnailPath: 'hover-video.jpg',
          available: true,
          needsReview: false,
          observedSize: 100,
          observedModifiedMillis: 123,
        },
      ],
      projects: [],
      updatedAt: '2026-10-28T00:00:00Z',
    };
    mocks.loadHoverPreview.mockResolvedValue({
      mediaId: 'hover-video',
      durationSeconds: 100,
      frameTimes: [0, 50, 100],
      frames: [
        'data:image/jpeg;base64,first',
        'data:image/jpeg;base64,middle',
        'data:image/jpeg;base64,last',
      ],
    });
    mocks.loadHoverPreviewStatuses.mockResolvedValue(['hover-video']);
    const user = userEvent.setup();
    const { container } = render(<App />);
    await screen.findByRole('option', { name: /hover.mp4/ });
    const thumbnail = container.querySelector(
      '.media-thumbnail',
    ) as HTMLElement;
    await screen.findByText('Shared scrubbable preview stored in Master Bin');
    expect(
      screen.queryByLabelText('Scrubbable preview ready'),
    ).not.toBeInTheDocument();
    vi.spyOn(thumbnail, 'getBoundingClientRect').mockReturnValue({
      left: 0,
      width: 100,
      top: 0,
      right: 100,
      bottom: 60,
      height: 60,
      x: 0,
      y: 0,
      toJSON: () => ({}),
    });
    fireEvent.pointerEnter(thumbnail);
    await waitFor(() =>
      expect(mocks.loadHoverPreview).toHaveBeenCalledTimes(1),
    );
    await screen.findByLabelText('Move horizontally to preview video frames');
    expect(
      screen.getByLabelText('Scrubbable preview ready'),
    ).toBeInTheDocument();
    const setItem = vi.spyOn(Storage.prototype, 'setItem');
    fireEvent.pointerMove(thumbnail, { clientX: 10 });
    fireEvent.pointerMove(thumbnail, { clientX: 55 });
    fireEvent.pointerMove(thumbnail, { clientX: 99 });
    expect(setItem).not.toHaveBeenCalled();
    expect(container.querySelector('.media-thumbnail img')).toHaveAttribute(
      'src',
      'data:image/jpeg;base64,last',
    );
    expect(container.querySelector('.preview-timecode')).toHaveTextContent(
      '1:40',
    );
    fireEvent.pointerLeave(thumbnail);
    expect(setItem).toHaveBeenCalledTimes(1);
    expect(
      container.querySelector('.preview-timecode'),
    ).not.toBeInTheDocument();
    expect(
      screen.queryByLabelText('Move horizontally to preview video frames'),
    ).not.toBeInTheDocument();
    expect(container.querySelector('.media-thumbnail img')).toHaveAttribute(
      'src',
      'data:image/jpeg;base64,last',
    );
    fireEvent.pointerEnter(thumbnail);
    await screen.findByLabelText('Move horizontally to preview video frames');
    expect(mocks.loadHoverPreview).toHaveBeenCalledTimes(1);

    await user.click(screen.getByRole('button', { name: 'Settings' }));
    await user.click(screen.getByRole('button', { name: 'Appearance' }));
    await user.click(
      screen.getByRole('button', { name: 'Clear legacy local preview cache' }),
    );
    await waitFor(() =>
      expect(mocks.clearHoverPreviewCache).toHaveBeenCalledTimes(1),
    );
    await user.click(screen.getByRole('button', { name: 'Library' }));
    expect(
      screen.queryByLabelText('Scrubbable preview ready'),
    ).not.toBeInTheDocument();
    const refreshedThumbnail = container.querySelector(
      '.media-thumbnail',
    ) as HTMLElement;
    fireEvent.pointerEnter(refreshedThumbnail);
    await waitFor(() =>
      expect(mocks.loadHoverPreview).toHaveBeenCalledTimes(2),
    );
  });

  it('loads a stored hover preview without waiting behind the generation queue', async () => {
    mocks.catalogue = {
      media: [
        {
          id: 'cached-hover',
          relativePath: '20261108/cached.mp4',
          originalFilename: 'cached.mp4',
          sha256: 'cached-sha',
          captureDateProvenance: 'filesystem',
          ingestDate: '2026-11-08',
          fileType: 'mp4',
          tags: [],
          projectIds: [],
          notes: '',
          technical: { sizeBytes: 100, durationSeconds: 10 },
          thumbnailPath: 'cached.jpg',
          available: false,
          needsReview: false,
          observedSize: 100,
          observedModifiedMillis: 123,
        },
      ],
      projects: [],
      updatedAt: '2026-11-08T00:00:00Z',
    };
    mocks.loadHoverPreviewStatuses.mockResolvedValue(['cached-hover']);
    mocks.loadHoverPreview.mockResolvedValue({
      mediaId: 'cached-hover',
      durationSeconds: 10,
      frameTimes: [0],
      frames: ['data:image/jpeg;base64,cached'],
    });
    let releaseGeneration!: () => void;
    const blockedGeneration = previewWorkQueue.schedule(
      'test:blocked-generation',
      4,
      'blocked generation',
      () =>
        new Promise<void>((resolve) => {
          releaseGeneration = resolve;
        }),
    );
    const user = userEvent.setup();
    const { container } = render(<App />);
    await user.click(
      await screen.findByRole('switch', { name: 'Include unavailable' }),
    );
    await screen.findByText('Shared scrubbable preview stored in Master Bin');
    fireEvent.pointerEnter(
      container.querySelector('.media-thumbnail') as HTMLElement,
    );
    await waitFor(() => expect(mocks.loadHoverPreview).toHaveBeenCalledOnce());
    expect(
      screen.getByLabelText('Scrubbable preview ready'),
    ).toBeInTheDocument();
    releaseGeneration();
    await blockedGeneration;
  });

  it('persists device-local preview preparation and RAM allowance controls', async () => {
    mocks.saveSettings.mockImplementation(async (next) => next);
    const user = userEvent.setup();
    render(<App />);
    await user.click(await screen.findByRole('button', { name: 'Settings' }));
    await user.click(screen.getByRole('button', { name: 'Appearance' }));
    await user.selectOptions(
      screen.getByLabelText('Preview preloading'),
      'idle',
    );
    await user.selectOptions(
      screen.getByLabelText('RAM preview-cache allowance'),
      String(64 * 1024 * 1024),
    );
    await waitFor(() =>
      expect(mocks.saveSettings.mock.calls.at(-1)?.[0]).toEqual(
        expect.objectContaining({
          previewPreloading: 'idle',
          previewRamCacheLimitBytes: 64 * 1024 * 1024,
        }),
      ),
    );
    expect(screen.getByText('Generation queue idle')).toBeVisible();
    await user.selectOptions(screen.getByLabelText('Position'), 'bottom-left');
    await user.click(screen.getByRole('checkbox', { name: 'Add tags' }));
    expect(localStorage.getItem('pimp-selection-toolbar-position')).toBe(
      'bottom-left',
    );
    expect(
      localStorage.getItem('pimp-selection-toolbar-actions'),
    ).not.toContain('tags');
    await user.click(
      screen.getByRole('button', { name: 'Reset toolbar to defaults' }),
    );
    expect(localStorage.getItem('pimp-selection-toolbar-position')).toBeNull();
  });

  it('persists enforceable resource profiles and gentle-drive controls', async () => {
    mocks.saveSettings.mockImplementation(async (next) => next);
    const user = userEvent.setup();
    render(<App />);
    await user.click(await screen.findByRole('button', { name: 'Settings' }));
    await user.click(
      screen.getByRole('button', { name: 'Resource Management' }),
    );
    await user.click(screen.getByRole('radio', { name: /Performance/ }));
    await user.click(
      screen.getByRole('switch', {
        name: /Gentle scanning for older drives/,
      }),
    );
    await user.click(
      screen.getByRole('switch', {
        name: /Pause automatic background processing/,
      }),
    );
    await waitFor(() =>
      expect(mocks.saveSettings.mock.calls.at(-1)?.[0]).toEqual(
        expect.objectContaining({
          resourceProfile: 'performance',
          gentleScanning: false,
          backgroundProcessingPaused: true,
        }),
      ),
    );
    expect(screen.getByText(/stable volume identity/i)).toBeVisible();
    expect(
      screen.getByRole('button', { name: 'Generate missing thumbnails' }),
    ).toBeEnabled();
  });

  it.each([100, 700, 1000, 3000])(
    'batches thumbnail source lookup once for %i recordings',
    async (count) => {
      mocks.catalogue = {
        media: Array.from({ length: count }, (_, index) => ({
          id: `media-${count}-${index}`,
          relativePath: `20261028/clip-${index}.mp4`,
          originalFilename: `clip-${index}.mp4`,
          sha256: `sha-${index}`,
          captureDateProvenance: 'filesystem' as const,
          ingestDate: '2026-10-28',
          fileType: 'mp4',
          tags: [],
          projectIds: [],
          notes: '',
          technical: { sizeBytes: 100 },
          thumbnailPath: `media-${count}-${index}.jpg`,
          available: true,
          needsReview: false,
        })),
        projects: [],
        updatedAt: '2026-10-28T00:00:00Z',
      };
      render(<App />);
      await waitFor(
        () =>
          expect(
            mocks.loadThumbnailSources.mock.calls.some(
              ([mediaIds]) => mediaIds.length === count,
            ),
          ).toBe(true),
        { timeout: 10_000 },
      );
      expect(
        mocks.loadThumbnailSources.mock.calls.filter(
          ([mediaIds]) => mediaIds.length === count,
        ),
      ).toHaveLength(1);
      expect(document.querySelector('[value="NaN"]')).toBeNull();
      const cards = document.querySelectorAll('.cards [role="option"]');
      expect(cards).toHaveLength(60);
      expect(cards[0]).toHaveAttribute('aria-setsize', String(count));
      if (count === 100) {
        fireEvent.keyDown(cards[59], { key: 'ArrowRight' });
        expect(
          document.querySelectorAll('.cards [role="option"]'),
        ).toHaveLength(100);
        expect(document.activeElement).toHaveAttribute('aria-posinset', '61');
      }
    },
    15_000,
  );

  it('retains a valid static thumbnail when a catalogue refresh has no replacement source', async () => {
    mocks.catalogue = {
      media: [
        {
          id: 'persistent-thumbnail',
          relativePath: '20261107/clip.mp4',
          originalFilename: 'clip.mp4',
          sha256: 'persistent-sha',
          captureDateProvenance: 'filesystem',
          ingestDate: '2026-11-07',
          fileType: 'mp4',
          tags: [],
          projectIds: [],
          notes: '',
          technical: { sizeBytes: 100 },
          thumbnailPath: 'persistent.jpg',
          available: true,
          needsReview: false,
        },
      ],
      projects: [],
      updatedAt: '2026-11-07T00:00:00Z',
    };
    let suppliedSource = false;
    mocks.loadThumbnailSources.mockImplementation(async (mediaIds) => {
      if (!suppliedSource && mediaIds.includes('persistent-thumbnail')) {
        suppliedSource = true;
        return {
          'persistent-thumbnail': 'asset://localhost/persistent.jpg',
        };
      }
      return {};
    });
    render(<App />);
    await waitFor(() =>
      expect(
        document.querySelector('img[src="asset://localhost/persistent.jpg"]'),
      ).not.toBeNull(),
    );
    mocks.catalogue = {
      ...mocks.catalogue,
      media: [...mocks.catalogue.media],
      updatedAt: '2026-11-07T00:01:00Z',
    };
    mocks.catalogueSignature.mockResolvedValue('refreshed-signature');
    await act(async () => mocks.catalogueListener?.());
    await waitFor(() =>
      expect(
        mocks.loadThumbnailSources.mock.calls.filter(([ids]) =>
          ids.includes('persistent-thumbnail'),
        ),
      ).toHaveLength(2),
    );
    expect(
      document.querySelector('img[src="asset://localhost/persistent.jpg"]'),
    ).not.toBeNull();
  });

  it('renders an existing static source before viewport observation and after folder remount', async () => {
    const originalObserver = globalThis.IntersectionObserver;
    class InertIntersectionObserver {
      constructor() {}
      observe() {}
      unobserve() {}
      disconnect() {}
      takeRecords() {
        return [];
      }
      root = null;
      rootMargin = '0px';
      thresholds = [0];
    }
    globalThis.IntersectionObserver =
      InertIntersectionObserver as unknown as typeof IntersectionObserver;
    mocks.catalogue = {
      media: [
        {
          id: 'mounted-thumbnail',
          relativePath: '20261108/clip.mp4',
          originalFilename: 'clip.mp4',
          sha256: 'mounted-sha',
          captureDateProvenance: 'filesystem',
          ingestDate: '2026-11-08',
          fileType: 'mp4',
          tags: [],
          projectIds: [],
          notes: '',
          technical: { sizeBytes: 100 },
          thumbnailPath: 'mounted.jpg',
          available: true,
          needsReview: false,
        },
      ],
      projects: [],
      updatedAt: '2026-11-08T00:00:00Z',
    };
    mocks.loadThumbnailSources.mockResolvedValue({
      'mounted-thumbnail': 'asset://localhost/mounted.jpg',
    });
    const user = userEvent.setup();
    try {
      render(<App />);
      await waitFor(() =>
        expect(
          document.querySelector('img[src="asset://localhost/mounted.jpg"]'),
        ).not.toBeNull(),
      );
      await user.click(screen.getByRole('button', { name: /20261108/ }));
      expect(
        document.querySelector('img[src="asset://localhost/mounted.jpg"]'),
      ).not.toBeNull();
      await user.click(screen.getByRole('button', { name: /All media/ }));
      expect(
        document.querySelector('img[src="asset://localhost/mounted.jpg"]'),
      ).not.toBeNull();
    } finally {
      globalThis.IntersectionObserver = originalObserver;
    }
  });

  it('gives Library and ordinary pages distinct scroll ownership', async () => {
    const user = userEvent.setup();
    render(<App />);
    expect(
      (await screen.findByRole('heading', { name: 'Library' })).closest('main'),
    ).toHaveClass('library-main');
    await user.click(screen.getByRole('button', { name: 'Settings' }));
    expect(
      screen.getByRole('heading', { name: 'Settings' }).closest('main'),
    ).toHaveClass('page-main');
  });

  it('persists sidebar collapse and accessible logical folder ordering', async () => {
    mocks.catalogue = {
      media: [
        {
          id: 'alpha',
          relativePath: 'Alpha/one.mp4',
          originalFilename: 'one.mp4',
          sha256: 'alpha',
          captureDate: '2026-10-20T00:00:00Z',
          captureDateProvenance: 'filesystem',
          ingestDate: '2026-10-20',
          fileType: 'mp4',
          tags: [],
          projectIds: [],
          notes: '',
          technical: { sizeBytes: 10 },
          available: true,
          needsReview: false,
        },
        ...['two', 'three'].map((name) => ({
          id: name,
          relativePath: `Zeta/${name}.mp4`,
          originalFilename: `${name}.mp4`,
          sha256: name,
          captureDate: '2026-10-27T00:00:00Z',
          captureDateProvenance: 'filesystem' as const,
          ingestDate: '2026-10-27',
          fileType: 'mp4',
          tags: [],
          projectIds: [],
          notes: '',
          technical: { sizeBytes: 10 },
          available: true,
          needsReview: false,
        })),
      ],
      projects: [],
      updatedAt: '2026-10-27T00:00:00Z',
    };
    mocks.saveSettings.mockImplementation(async (settings) => settings);
    const user = userEvent.setup();
    render(<App />);

    expect(
      await screen.findByRole('button', { name: /^Zeta/ }),
    ).toHaveTextContent('2 recordings');
    const folderButtons = () =>
      [
        ...document.querySelectorAll<HTMLButtonElement>(
          '.folder-row > .folder',
        ),
      ].map((button) => button.textContent);
    expect(folderButtons()[0]).toContain('Zeta');

    const orderSelect = screen.getByRole('combobox', {
      name: 'Folder order',
    });
    for (const [order, firstFolder] of [
      ['oldest', 'Alpha'],
      ['name-asc', 'Alpha'],
      ['name-desc', 'Zeta'],
      ['most-recordings', 'Zeta'],
      ['fewest-recordings', 'Alpha'],
      ['newest', 'Zeta'],
      ['name-asc', 'Alpha'],
    ] as const) {
      await user.selectOptions(orderSelect, order);
      expect(folderButtons()[0]).toContain(firstFolder);
    }
    expect(mocks.saveSettings).toHaveBeenCalledWith(
      expect.objectContaining({ libraryFolderSort: 'name-asc' }),
    );

    const mediaOrderSelect = screen.getByRole('combobox', {
      name: 'Media order',
    });
    expect(mediaOrderSelect).toHaveValue('ingested-newest');
    await user.selectOptions(mediaOrderSelect, 'recorded-oldest');
    expect(mocks.saveSettings).toHaveBeenCalledWith(
      expect.objectContaining({ libraryMediaSort: 'recorded-oldest' }),
    );

    await user.selectOptions(orderSelect, 'custom');
    await user.click(screen.getByRole('button', { name: 'Move Zeta up' }));
    await waitFor(() =>
      expect(mocks.saveSettings).toHaveBeenLastCalledWith(
        expect.objectContaining({
          libraryFolderSort: 'custom',
          libraryFolderOrder: ['Zeta', 'Alpha'],
        }),
      ),
    );

    await user.click(
      screen.getByRole('button', { name: 'Collapse application sidebar' }),
    );
    expect(
      screen.getByRole('button', { name: 'Expand application sidebar' }),
    ).toBeVisible();
    await waitFor(() =>
      expect(mocks.saveSettings).toHaveBeenLastCalledWith(
        expect.objectContaining({ sidebarCollapsed: true }),
      ),
    );
  });

  it('opens the pending estimate by keyboard without hashing or counting past paths', async () => {
    mocks.listPendingVerification.mockResolvedValue([
      {
        id: 'path:old',
        originalFilename: 'old.wav',
        relativePath: 'past/old.wav',
        available: false,
        classification: 'unavailable',
        reason: 'Absent',
        evidenceStatus: 'snapshot only',
        selectable: false,
      },
    ]);
    const user = userEvent.setup();
    render(<App />);
    await screen.findByRole('button', {
      name: 'Inventory and reconcile moved files',
    });
    act(() =>
      mocks.discoveryListener?.({
        running: false,
        full: false,
        filesProcessed: 1313,
        totalFiles: 1313,
        registered: 0,
        changed: 0,
        pending: 39,
        errors: 0,
        pendingDetails: {
          stabilizing: 0,
          needsFullVerification: 39,
          changedDuringScan: 0,
          reasons: {
            noLocalEvidence: 39,
            registered: 0,
            stale: 0,
            mismatched: 0,
            discovered: 0,
            unresolved: 0,
            deferred: 0,
            estimatedBytes: 22500000000,
          },
        },
      }),
    );
    const review = screen.getByRole('button', {
      name: 'Review pending · 22.50 GB',
    });
    review.focus();
    const calls = mocks.rescan.mock.calls.length;
    await user.keyboard('{Enter}');
    expect(
      await screen.findByRole('group', { name: 'Pending Verification' }),
    ).toHaveFocus();
    expect(
      screen.getByText(/39 registered without local evidence/),
    ).toBeVisible();
    const paths = await screen.findByRole('checkbox', {
      name: /Show previously seen paths now absent/,
    });
    expect(screen.queryByText('old.wav')).toBeNull();
    await user.click(paths);
    expect(screen.getByText('old.wav')).toBeVisible();
    expect(mocks.rescan).toHaveBeenCalledTimes(calls);
    expect(mocks.verifyMediaIntegrity).not.toHaveBeenCalled();
  });

  it('verifies the pending set by keyboard without requesting a full scan', async () => {
    const user = userEvent.setup();
    render(<App />);
    await screen.findByRole('button', {
      name: 'Inventory and reconcile moved files',
    });
    act(() =>
      mocks.discoveryListener?.({
        running: false,
        full: false,
        filesProcessed: 1313,
        totalFiles: 1313,
        registered: 0,
        changed: 0,
        pending: 39,
        pendingDetails: {
          stabilizing: 0,
          needsFullVerification: 39,
          changedDuringScan: 0,
        },
        errors: 0,
      }),
    );
    mocks.rescan.mockResolvedValueOnce({
      scanned: 1313,
      registered: 1,
      changed: 37,
      pending: 1,
      pendingDetails: {
        stabilizing: 0,
        needsFullVerification: 1,
        changedDuringScan: 0,
      },
      errors: 0,
      bytesHashed: 390,
      full: false,
      completedAt: '2026-12-26T01:00:00Z',
    });
    const verify = screen.getByRole('button', { name: 'Verify pending (39)' });
    verify.focus();
    await user.keyboard('{Enter}');
    expect(mocks.rescan).toHaveBeenCalledWith(false, true);
    expect(mocks.rescan).not.toHaveBeenCalledWith(true);
    expect(
      await screen.findByText(
        /Pending verification complete: .*1 pending .*390 B hashed/,
      ),
    ).toBeVisible();
    expect(
      screen.getByRole('button', { name: 'Verify pending (1)' }),
    ).toBeEnabled();
  });

  it('requires an explicit main file and keeps the picker after a stale choice', async () => {
    mocks.discoverReturnedProjects.mockResolvedValue({
      reassociated: 0,
      metadataRestored: 0,
      conflicts: 0,
      issues: [],
      cancelled: false,
      primaryChoices: [
        {
          folder: 'Episode',
          options: [
            { fileName: 'Edit.prproj', token: 'original' },
            { fileName: 'Updated.prproj', token: 'updated' },
          ],
        },
      ],
    });
    mocks.chooseMainPremiereProject.mockRejectedValueOnce(
      new Error('Project file changed'),
    );
    const user = userEvent.setup();
    render(<App />);
    const summary = await screen.findByText(
      /Choose main Premiere project .*Episode/,
    );
    summary.focus();
    await user.keyboard('{Enter}');
    if (!summary.closest('details')?.open) await user.click(summary);
    const save = screen.getByRole('button', {
      name: 'Register and set main project',
    });
    expect(save).toBeDisabled();
    await user.type(
      screen.getByRole('combobox', { name: 'Main Premiere file' }),
      'Updated',
    );
    await user.keyboard('{ArrowDown}{Enter}');
    expect(save).toBeEnabled();
    save.focus();
    await user.keyboard('{Enter}');
    expect(mocks.chooseMainPremiereProject).toHaveBeenCalledWith(
      null,
      'Episode',
      'updated',
    );
    expect(await screen.findByText(/Project file changed/)).toBeVisible();
    await user.click(save);
    expect(await screen.findByText(/Main Premiere file saved/)).toBeVisible();
    expect(summary).not.toBeInTheDocument();
  });

  it('runs an explicit manual rescan from the real library', async () => {
    mocks.rescan.mockResolvedValue({
      scanned: 3,
      registered: 2,
      changed: 0,
      pending: 1,
      pendingDetails: {
        stabilizing: 0,
        needsFullVerification: 1,
        changedDuringScan: 0,
      },
      errors: 0,
      full: false,
      completedAt: '2026-10-26T00:00:00Z',
    });
    const user = userEvent.setup();
    render(<App />);
    await user.click(
      await screen.findByRole('button', {
        name: 'Inventory and reconcile moved files',
      }),
    );
    expect(mocks.rescan).toHaveBeenCalledWith(false);
    expect(
      await screen.findByText(
        'Scan complete: 2 registered, 0 relocated, 0 evidence updates, 1 pending (0 stabilizing, 1 awaiting verification or review, 0 changed during scan), 0 errors · 0 B hashed.',
      ),
    ).toBeVisible();
  });

  it('queues a manual scan behind discovery and refreshes a relocation-only result', async () => {
    const first = deferred<import('./bridge').RescanResult>();
    const result = {
      scanned: 281,
      registered: 0,
      relocated: 0,
      changed: 0,
      pending: 37,
      pendingDetails: {
        stabilizing: 0,
        needsFullVerification: 37,
        changedDuringScan: 0,
      },
      errors: 0,
      full: false,
      completedAt: '2026-12-14T00:00:00Z',
    };
    mocks.rescan
      .mockImplementationOnce(() => first.promise)
      .mockResolvedValue({ ...result, relocated: 244, bytesHashed: 2440 });
    const user = userEvent.setup();
    render(<App />);
    await waitFor(() => expect(mocks.rescan).toHaveBeenCalledTimes(1));
    await user.click(
      screen.getByRole('button', {
        name: 'Inventory and reconcile moved files',
      }),
    );
    expect(await screen.findByText(/manual request is queued/)).toBeVisible();
    const before = mocks.loadCatalogue.mock.calls.length;
    await act(async () => first.resolve(result));
    expect(await screen.findByText(/244 relocated/)).toBeVisible();
    expect(mocks.rescan).toHaveBeenCalledTimes(2);
    expect(mocks.loadCatalogue.mock.calls.length).toBeGreaterThan(before);
  });

  it('ignores a stale catalogue refresh that completes after a newer one', async () => {
    const first = deferred<typeof mocks.catalogue>();
    const second = deferred<typeof mocks.catalogue>();
    render(<App />);
    await screen.findByRole('heading', { name: 'Media library' });
    mocks.loadCatalogue
      .mockImplementationOnce(() => first.promise)
      .mockImplementationOnce(() => second.promise);

    await act(async () => {
      mocks.catalogueListener?.();
      mocks.catalogueListener?.();
    });
    second.resolve({
      ...mocks.catalogue,
      media: [
        {
          id: 'newest',
          relativePath: '20261118/newest.mp4',
          originalFilename: 'newest.mp4',
          sha256: 'newest',
          captureDateProvenance: 'unknown',
          ingestDate: '2026-11-18T10:00:00Z',
          fileType: 'mp4',
          tags: [],
          projectIds: [],
          notes: '',
          technical: { sizeBytes: 1 },
          available: true,
          needsReview: false,
        },
      ],
    });
    expect(await screen.findByText('newest.mp4')).toBeVisible();

    first.resolve({ ...mocks.catalogue, media: [] });
    await act(async () => first.promise);
    expect(screen.getByText('newest.mp4')).toBeVisible();
  });

  it('starts conservative discovery automatically for a configured library', async () => {
    render(<App />);
    await waitFor(() => expect(mocks.rescan).toHaveBeenCalledWith(false));
  });

  it('shows a complete source inventory before enabling ingest', async () => {
    mocks.chooseFiles.mockResolvedValue(['E:\\XDROOT\\Clip\\A001.MXF']);
    mocks.inventorySources.mockResolvedValue({
      planId: '00000000-0000-4000-8000-000000000002',
      files: [
        {
          sourcePath: 'E:\\XDROOT\\Clip\\A001.MXF',
          sourceRelativePath: 'XDROOT/Clip/A001.MXF',
          plannedRelativePath: '20261026/XDROOT/Clip/A001.MXF',
          sizeBytes: 4096,
          kind: 'video',
          analysisSupported: false,
          preserveHierarchy: true,
        },
      ],
      excluded: [
        {
          path: 'E:\\XDROOT\\.syncthing.A002.MXF.tmp',
          reason: 'Syncthing temporary file',
          sizeBytes: 4,
        },
      ],
      issues: [],
      totalFileCount: 2,
      totalBytes: 4100,
      copyFileCount: 1,
      copyBytes: 4096,
    });
    const user = userEvent.setup();
    render(<App />);
    await user.click(await screen.findByRole('button', { name: 'Ingest' }));
    await user.click(screen.getByRole('button', { name: 'Choose files' }));
    expect(
      await screen.findByText('1 of 2 files will be copied (4.1 KB)'),
    ).toBeVisible();
    expect(
      screen.getByText(/Excluded:.*Syncthing temporary file/),
    ).toBeVisible();
    await user.click(screen.getByText('Review 1 planned destination path'));
    expect(screen.getByTitle('XDROOT/Clip/A001.MXF')).toBeVisible();
    expect(screen.getByTitle('20261026/XDROOT/Clip/A001.MXF')).toBeVisible();
    expect(
      screen.getByRole('button', { name: 'Start verified ingest' }),
    ).toBeEnabled();
  });

  it.each([
    ['today', "Use today's date"],
    ['original-file-dates', 'Use original file dates'],
  ] as const)(
    'keeps all one-off date choices consistent when the saved mode is %s',
    async (savedMode, initialLabel) => {
      mocks.settings.ingestDateOrganization = savedMode;
      const sourceInventory = {
        planId: '00000000-0000-4000-8000-000000000020',
        files: [
          {
            sourcePath: 'E:\\DCIM\\clip.mp4',
            sourceRelativePath: 'DCIM/clip.mp4',
            plannedRelativePath: '20261105/DCIM/clip.mp4',
            sizeBytes: 100,
            kind: 'video',
            analysisSupported: true,
            preserveHierarchy: true,
          },
        ],
        excluded: [],
        issues: [],
        totalFileCount: 1,
        totalBytes: 100,
        copyFileCount: 1,
        copyBytes: 100,
      };
      mocks.chooseFiles.mockResolvedValue(['E:\\DCIM\\clip.mp4']);
      mocks.inventorySources.mockResolvedValue(sourceInventory);
      let revision = 20;
      mocks.replanIngestDestinations.mockImplementation(
        async (_planId: string, date: string) => ({
          ...sourceInventory,
          planId: `00000000-0000-4000-8000-${String(++revision).padStart(12, '0')}`,
          files: sourceInventory.files.map((file) => ({
            ...file,
            plannedRelativePath: `${date}/DCIM/clip.mp4`,
          })),
        }),
      );
      const user = userEvent.setup();
      render(<App />);
      await user.click(await screen.findByRole('button', { name: 'Ingest' }));
      await user.click(screen.getByRole('button', { name: 'Choose files' }));
      await screen.findByText('1 of 1 files will be copied (100 B)');

      expect(screen.getByRole('radio', { name: initialLabel })).toBeChecked();
      await user.click(screen.getByRole('radio', { name: 'Yesterday' }));
      await waitFor(() =>
        expect(mocks.replanIngestDestinations).toHaveBeenLastCalledWith(
          expect.any(String),
          'yesterday',
        ),
      );
      await user.click(screen.getByRole('radio', { name: 'Choose date' }));
      await user.type(
        screen.getByLabelText('Date for this batch'),
        '2026-10-31',
      );
      await waitFor(() =>
        expect(mocks.replanIngestDestinations).toHaveBeenLastCalledWith(
          expect.any(String),
          '2026-10-31',
        ),
      );
      await user.click(
        screen.getByRole('radio', { name: 'Use original file dates' }),
      );
      await waitFor(() =>
        expect(mocks.replanIngestDestinations).toHaveBeenLastCalledWith(
          expect.any(String),
          'original-file-dates',
        ),
      );
      await user.click(screen.getByRole('radio', { name: "Use today's date" }));
      await waitFor(() =>
        expect(mocks.replanIngestDestinations).toHaveBeenLastCalledWith(
          expect.any(String),
          'today',
        ),
      );
      expect(mocks.inventorySources).toHaveBeenCalledTimes(1);
      expect(mocks.saveSettings).not.toHaveBeenCalled();
    },
  );

  it('serializes rapid date changes and rebases the latest intent on the durable revision', async () => {
    mocks.settings.ingestDateOrganization = 'original-file-dates';
    const sourceInventory = {
      planId: '00000000-0000-4000-8000-000000000030',
      files: [
        {
          sourcePath: 'E:\\DCIM\\clip.mp4',
          sourceRelativePath: 'DCIM/clip.mp4',
          plannedRelativePath: '20261105/DCIM/clip.mp4',
          sizeBytes: 100,
          kind: 'video',
          analysisSupported: true,
          preserveHierarchy: true,
        },
      ],
      excluded: [],
      issues: [],
      totalFileCount: 1,
      totalBytes: 100,
      copyFileCount: 1,
      copyBytes: 100,
    };
    const firstRevision = {
      ...sourceInventory,
      planId: '00000000-0000-4000-8000-000000000031',
    };
    let resolveFirst!: (inventory: typeof sourceInventory) => void;
    mocks.chooseFiles.mockResolvedValue(['E:\\DCIM\\clip.mp4']);
    mocks.inventorySources.mockResolvedValue(sourceInventory);
    mocks.replanIngestDestinations
      .mockImplementationOnce(
        () =>
          new Promise((resolve) => {
            resolveFirst = resolve;
          }),
      )
      .mockImplementationOnce(async () => ({
        ...sourceInventory,
        planId: '00000000-0000-4000-8000-000000000032',
      }));

    const user = userEvent.setup();
    render(<App />);
    await user.click(await screen.findByRole('button', { name: 'Ingest' }));
    await user.click(screen.getByRole('button', { name: 'Choose files' }));
    await screen.findByText('1 of 1 files will be copied (100 B)');
    await user.click(screen.getByRole('radio', { name: 'Yesterday' }));
    await waitFor(() =>
      expect(mocks.replanIngestDestinations).toHaveBeenCalledWith(
        sourceInventory.planId,
        'yesterday',
      ),
    );
    await user.click(screen.getByRole('radio', { name: "Use today's date" }));
    expect(mocks.replanIngestDestinations).toHaveBeenCalledTimes(1);

    resolveFirst(firstRevision);
    await waitFor(() =>
      expect(mocks.replanIngestDestinations).toHaveBeenLastCalledWith(
        firstRevision.planId,
        'today',
      ),
    );
    expect(mocks.inventorySources).toHaveBeenCalledTimes(1);
  });

  it('scans a detected card and clearly separates new and imported files', async () => {
    mocks.saveSettings.mockImplementation(async (settings) => settings);
    mocks.listRemovableVolumes.mockResolvedValue([
      {
        rootPath: 'E:\\',
        label: 'CAMERA CARD',
        identity: 'volume:1234:FAT32:64000000000',
        capacityBytes: 64_000_000_000,
        availableBytes: 32_000_000_000,
      },
    ]);
    mocks.inventorySdCard.mockResolvedValue({
      planId: '00000000-0000-4000-8000-000000000010',
      files: [
        {
          sourcePath: 'E:\\DCIM\\new.mp4',
          sourceRelativePath: 'DCIM/new.mp4',
          plannedRelativePath: '20261030/DCIM/new.mp4',
          sizeBytes: 1_000,
          kind: 'video',
          analysisSupported: true,
          preserveHierarchy: true,
          disposition: 'new',
        },
        {
          sourcePath: 'E:\\DCIM\\old.wav',
          sourceRelativePath: 'DCIM/old.wav',
          plannedRelativePath: '20261030/DCIM/old.wav',
          sizeBytes: 2_000,
          kind: 'audio',
          analysisSupported: true,
          preserveHierarchy: true,
          disposition: 'already-imported',
          existingRelativePath: '20261020/old.wav',
        },
      ],
      excluded: [],
      issues: [],
      totalFileCount: 2,
      totalBytes: 3_000,
      copyFileCount: 1,
      copyBytes: 1_000,
      alreadyImportedFileCount: 1,
      alreadyImportedBytes: 2_000,
      attentionFileCount: 0,
      attentionBytes: 0,
    });
    const user = userEvent.setup();
    render(<App />);
    await user.click(await screen.findByRole('button', { name: 'Ingest' }));
    await user.click(
      screen.getByRole('button', { name: /Grab files from SD card/ }),
    );
    await user.click(
      await screen.findByRole('button', { name: /Scan CAMERA CARD/ }),
    );
    await waitFor(() =>
      expect(mocks.saveSettings).toHaveBeenCalledWith(
        expect.objectContaining({
          sdGrabberRecognizedDeviceIds: ['volume:1234:FAT32:64000000000'],
        }),
      ),
    );
    expect(await screen.findByText(/1 new recording/)).toBeVisible();
    expect(screen.getByText(/1 already imported/)).toBeVisible();
    expect(
      screen.getByRole('button', { name: 'Grab 1 new file' }),
    ).toBeEnabled();
  });

  it('shows cancellable checksum progress in Background Operations', async () => {
    mocks.listBackgroundOperations.mockResolvedValue([
      {
        id: '00000000-0000-4000-8000-000000000099',
        kind: 'source-inventory',
        title: 'SD-card inventory and duplicate verification',
        state: 'running',
        stage: 'Calculating checksums',
        currentItem: 'A001.MP4',
        completedItems: 3,
        totalItems: 10,
        bytesCompleted: 256,
        bytesTotal: 1024,
        counts: {
          newFiles: 2,
          duplicateFiles: 1,
          attentionFiles: 0,
          failedFiles: 0,
          attemptedFiles: 0,
          existingFiles: 0,
          pendingFiles: 8,
        },
        cancellable: true,
        pausable: false,
        retryable: false,
        startedAt: '2026-10-31T00:00:00Z',
        updatedAt: '2026-10-31T00:00:01Z',
      },
    ]);
    const user = userEvent.setup();
    render(<App />);
    await user.click(await screen.findByRole('button', { name: /1 active/ }));
    expect(
      screen.getByRole('region', { name: 'Background Operations' }),
    ).toBeVisible();
    expect(screen.getByText(/Calculating checksums · A001.MP4/)).toBeVisible();
    expect(screen.getByText(/256 B \/ 1.0 KB read/)).toBeVisible();
    await user.click(screen.getByRole('button', { name: 'Cancel scan' }));
    expect(mocks.cancelBackgroundOperation).toHaveBeenCalledWith(
      '00000000-0000-4000-8000-000000000099',
    );
  });

  it('shows real playback-proxy time progress and routes safe cancellation', async () => {
    mocks.listBackgroundOperations.mockResolvedValue([
      {
        id: 'playback-proxy:fixture',
        kind: 'playback-proxy',
        title: 'Playback proxy: interview.mxf',
        state: 'running',
        stage: 'Transcoding H.264/AAC preview',
        currentItem: 'interview.mxf',
        completedItems: 134,
        totalItems: 516,
        bytesCompleted: 0,
        counts: {
          newFiles: 0,
          duplicateFiles: 0,
          attentionFiles: 0,
          failedFiles: 0,
          attemptedFiles: 0,
          existingFiles: 0,
          pendingFiles: 0,
        },
        cancellable: true,
        pausable: false,
        retryable: false,
        startedAt: '2026-11-06T00:00:00Z',
        updatedAt: '2026-11-06T00:02:14Z',
      },
    ]);
    const user = userEvent.setup();
    render(<App />);
    await user.click(await screen.findByRole('button', { name: /1 active/ }));
    expect(screen.getByText(/2:14 \/ 8:36 processed/)).toBeVisible();
    await user.click(screen.getByRole('button', { name: 'Cancel conversion' }));
    expect(mocks.cancelBackgroundOperation).toHaveBeenCalledWith(
      'playback-proxy:fixture',
    );
  });

  it('shows the real Premiere indexing stage without a fabricated percentage', async () => {
    mocks.listBackgroundOperations.mockResolvedValue([
      {
        id: 'project-index:project-1',
        kind: 'premiere-index',
        title: 'Premiere project index: Documentary',
        state: 'running',
        stage: 'Resolving saved media references',
        currentItem: 'Documentary.prproj',
        completedItems: 0,
        bytesCompleted: 0,
        counts: {
          newFiles: 0,
          duplicateFiles: 0,
          attentionFiles: 0,
          failedFiles: 0,
          attemptedFiles: 0,
          existingFiles: 0,
          pendingFiles: 0,
        },
        cancellable: false,
        pausable: false,
        retryable: false,
        startedAt: '2026-11-06T00:00:00Z',
        updatedAt: '2026-11-06T00:00:01Z',
      },
    ]);
    const user = userEvent.setup();
    render(<App />);
    await user.click(await screen.findByRole('button', { name: /1 active/ }));
    const panel = screen.getByRole('region', { name: 'Background Operations' });
    expect(
      screen.getByText(
        /Resolving saved media references · Documentary\.prproj/,
      ),
    ).toBeVisible();
    expect(panel.querySelector('progress')).not.toHaveAttribute('value');
  });

  it('renders 63 long planned paths as bounded semantic rows', async () => {
    const files = Array.from({ length: 63 }, (_, index) => {
      const name = `DJI_20261028_${String(index).padStart(4, '0')}_VERY_LONG_CAMERA_RECORDING_NAME.MP4`;
      const sourceRelativePath = `DCIM/100MEDIA/NESTED/CAMERA/PACKAGE/${name}`;
      return {
        sourcePath: `E:\\DCIM\\100MEDIA\\NESTED\\CAMERA\\PACKAGE\\${name}`,
        sourceRelativePath,
        plannedRelativePath: `20261028/Card-E/DCIM/100MEDIA/NESTED/CAMERA/PACKAGE/${name}`,
        sizeBytes: 4096,
        kind: 'video' as const,
        analysisSupported: true,
        preserveHierarchy: true,
      };
    });
    mocks.chooseFiles.mockResolvedValue(files.map((file) => file.sourcePath));
    mocks.inventorySources.mockResolvedValue({
      planId: '00000000-0000-4000-8000-000000000003',
      files,
      excluded: [
        {
          path: 'E:\\DCIM\\.DS_Store',
          reason: 'temporary metadata',
          sizeBytes: 1,
        },
      ],
      issues: ['One unreadable sidecar was retained for review'],
      totalFileCount: 64,
      totalBytes: 63 * 4096 + 1,
      copyFileCount: 63,
      copyBytes: 63 * 4096,
    });
    const user = userEvent.setup();
    render(<App />);
    await user.click(await screen.findByRole('button', { name: 'Ingest' }));
    await user.click(screen.getByRole('button', { name: 'Choose files' }));
    await user.click(
      await screen.findByText('Review 63 planned destination paths'),
    );
    const table = screen.getByRole('table', {
      name: 'Planned ingest destination paths',
    });
    expect(table).toHaveClass('planned-paths');
    expect(screen.getAllByRole('row')).toHaveLength(64);
    expect(screen.getByText(/63 of 64 files will be copied/)).toBeVisible();
    expect(screen.getByText(/Excluded:.*temporary metadata/)).toBeVisible();
    expect(
      screen.getByText(/Inventory issue:.*unreadable sidecar/),
    ).toBeVisible();
    expect(
      screen.getByTitle(files[62].plannedRelativePath),
    ).toBeInTheDocument();
  });

  it('persists newly created batch tags in the ingest request', async () => {
    mocks.chooseFiles.mockResolvedValue(['E:\\DCIM\\clip.mp4']);
    mocks.inventorySources.mockResolvedValue({
      planId: '00000000-0000-4000-8000-000000000004',
      files: [
        {
          sourcePath: 'E:\\DCIM\\clip.mp4',
          sourceRelativePath: 'DCIM/clip.mp4',
          plannedRelativePath: '20261028/DCIM/clip.mp4',
          sizeBytes: 100,
          kind: 'video',
          analysisSupported: true,
          preserveHierarchy: true,
        },
      ],
      excluded: [],
      issues: [],
      totalFileCount: 1,
      totalBytes: 100,
      copyFileCount: 1,
      copyBytes: 100,
    });
    const user = userEvent.setup();
    render(<App />);
    await user.click(await screen.findByRole('button', { name: 'Ingest' }));
    await user.click(screen.getByRole('button', { name: 'Choose files' }));
    const tags = screen.getByRole('combobox', {
      name: 'Tags for all files in this ingest',
    });
    await user.type(tags, 'Race Day');
    await user.click(await screen.findByText('Create “Race Day”'));
    await user.click(
      screen.getByRole('checkbox', {
        name: 'Automatically delete ingested files from SD card',
      }),
    );
    await user.click(
      screen.getByRole('button', { name: 'Start verified ingest' }),
    );
    expect(mocks.startIngest).toHaveBeenCalledWith(
      expect.objectContaining({
        batchTags: ['Race Day'],
        verificationMode: 'deep',
        cleanupRequested: true,
      }),
    );
  });

  it('keeps job-specific cleanup editable until native revalidation locks it', async () => {
    const user = userEvent.setup();
    const job = {
      ...testJob('cleanup', 'copying'),
      cleanupRequested: false,
      cleanupAuthorizationRevision: 4,
      cleanupAuthorizationLockedRevision: null,
      cleanupState: 'authorized',
      cleanupIssues: [
        {
          fileId: 'cleanup-file',
          sourcePath: 'E:\\card\\clip.mp4',
          destinationPath: 'D:\\master\\clip.mp4',
          expected: 'verified evidence',
          observed: 'changed evidence',
          reason: 'Cleanup evidence changed',
          action: 'Review both files.',
        },
      ],
    };
    const updated = {
      ...job,
      cleanupRequested: true,
      cleanupAuthorizationRevision: 5,
    };
    mocks.jobs = [job];
    mocks.setIngestCleanupAuthorization.mockResolvedValue(updated);
    render(<App />);
    await user.click(await screen.findByRole('button', { name: 'Ingest' }));
    await user.click(screen.getByRole('button', { name: /1 active/i }));
    const checkboxes = await screen.findAllByRole('checkbox', {
      name: 'Automatically delete ingested files from SD card',
    });
    checkboxes[0].focus();
    await user.keyboard(' ');
    expect(mocks.setIngestCleanupAuthorization).toHaveBeenCalledWith(
      'cleanup',
      4,
      true,
    );
    expect(await screen.findByText(/changed from off to on/i)).toBeVisible();
    const revealSource = screen.getByRole('button', { name: 'Reveal source' });
    revealSource.focus();
    await user.keyboard('{Enter}');
    expect(mocks.revealIngestCleanupIssue).toHaveBeenCalledWith(
      'cleanup',
      'cleanup-file',
      'source',
    );
  });

  it('exposes fixture preparation only in the isolated cleanup acceptance build', async () => {
    mocks.cleanupAcceptanceMode.mockResolvedValue(true);
    mocks.chooseFolder.mockResolvedValue('E:\\Disposable');
    mocks.prepareCleanupAcceptanceFixture.mockResolvedValue({
      sourcePath: 'E:\\Disposable',
      fixtureId: 'fixture-1',
      manifestPath: 'E:\\Disposable\\.kairix-pimp-cleanup-acceptance.json',
      settings: mocks.settings,
    });
    const user = userEvent.setup();
    render(<App />);
    await user.click(await screen.findByRole('button', { name: 'Ingest' }));
    await user.click(
      await screen.findByRole('button', {
        name: 'Prepare disposable cleanup fixture',
      }),
    );
    expect(mocks.prepareCleanupAcceptanceFixture).toHaveBeenCalledWith(
      'E:\\Disposable',
    );
    expect(
      await screen.findByText(
        'Disposable cleanup fixture fixture-1 created in the isolated acceptance workspace.',
      ),
    ).toBeVisible();
  });

  it('offers keyboard-accessible Fast and Deep ingest verification choices', async () => {
    const user = userEvent.setup();
    render(<App />);
    await user.click(await screen.findByRole('button', { name: 'Ingest' }));
    const deep = screen.getByRole('radio', { name: 'Deep' });
    const fast = screen.getByRole('radio', { name: 'Fast' });
    expect(deep).toBeChecked();
    expect(fast).not.toBeChecked();
    fast.focus();
    await user.keyboard(' ');
    expect(fast).toBeChecked();
    expect(deep).not.toBeChecked();
    await user.click(screen.getByText('Verification details'));
    expect(screen.getByText(/records lower assurance/i)).toBeVisible();
  });

  it('keeps compact ingest choices explicit and source deletion disabled', async () => {
    const user = userEvent.setup();
    render(<App />);
    await user.click(await screen.findByRole('button', { name: 'Ingest' }));

    expect(
      screen.getByRole('radio', { name: "Use today's date" }),
    ).toBeVisible();
    expect(
      screen.getByRole('radio', { name: 'Use original file dates' }),
    ).toBeVisible();
    expect(
      screen.getByText(/ordinary build.*never removes source files/i),
    ).toBeVisible();
  });

  it('exposes persisted configuration rather than hard-coded paths', async () => {
    const user = userEvent.setup();
    render(<App />);
    await user.click(await screen.findByRole('button', { name: 'Settings' }));
    await user.click(screen.getByRole('button', { name: 'Library & Storage' }));
    expect(screen.getByDisplayValue('C:\\Master')).toBeVisible();
    expect(screen.getByText(/Catalogue location is locked/)).toBeVisible();
  });

  it('classifies pending verification without hashing until selected', async () => {
    mocks.listPendingVerification.mockResolvedValue([
      {
        id: 'media:m1',
        mediaId: 'm1',
        originalFilename: 'changed.mp4',
        relativePath: '20261124/changed.mp4',
        available: true,
        classification: 'snapshot-changed',
        reason: 'The local snapshot changed.',
        evidenceObservedAt: '2026-11-23T00:00:00Z',
        evidenceStatus: 'previous evidence is stale',
        expectedSize: 100,
        observedSize: 101,
        selectable: true,
      },
      {
        id: 'media:m2',
        mediaId: 'm2',
        originalFilename: 'remote.mp4',
        relativePath: '20261124/remote.mp4',
        available: false,
        classification: 'awaiting-syncthing',
        reason: 'The Syncthing copy has not arrived.',
        evidenceStatus: 'verified elsewhere; unavailable here',
        selectable: false,
      },
    ]);
    const user = userEvent.setup();
    render(<App />);
    await user.click(await screen.findByRole('button', { name: 'Settings' }));
    await user.click(
      screen.getByRole('button', { name: 'Ingest & Discovery' }),
    );
    expect(await screen.findByText('changed.mp4')).toBeVisible();
    expect(screen.getByText('remote.mp4')).toBeVisible();
    expect(mocks.verifyMediaIntegrity).not.toHaveBeenCalled();

    await user.click(
      screen.getByRole('checkbox', { name: 'Verify changed.mp4' }),
    );
    await user.click(screen.getByRole('button', { name: 'Verify selected' }));
    await waitFor(() =>
      expect(mocks.verifyMediaIntegrity).toHaveBeenCalledWith(
        'm1',
        expect.stringMatching(/^integrity-verification:/),
      ),
    );
    await waitFor(() =>
      expect(mocks.finishIntegrityVerification).toHaveBeenCalled(),
    );
  });

  it('finishes saving settings without waiting for catalogue indexing', async () => {
    mocks.saveSettings.mockResolvedValue(mocks.settings);
    const user = userEvent.setup();
    render(<App />);
    await user.click(await screen.findByRole('button', { name: 'Settings' }));
    await user.click(screen.getByRole('button', { name: 'Library & Storage' }));
    await user.click(
      screen.getByRole('button', { name: 'Save configuration' }),
    );
    expect(
      await screen.findByText(
        'Configuration saved. Library indexing will continue in the background.',
      ),
    ).toBeVisible();
    expect(
      screen.getByRole('button', { name: 'Save configuration' }),
    ).toBeEnabled();
  });

  it('persists close-to-tray and applies theme preferences', async () => {
    mocks.saveSettings.mockImplementation(async (settings) => settings);
    const user = userEvent.setup();
    render(<App />);
    await user.click(await screen.findByRole('button', { name: 'Settings' }));
    const closeToTray = screen.getByRole('switch', {
      name: /Close to system tray/,
    });
    expect(closeToTray).toBeChecked();
    await user.click(closeToTray);
    expect(mocks.saveSettings).toHaveBeenCalledWith(
      expect.objectContaining({ closeToTray: false }),
    );

    await user.click(screen.getByRole('button', { name: 'Appearance' }));
    await user.click(screen.getByRole('radio', { name: /Midnight/ }));
    expect(document.documentElement.dataset.theme).toBe('midnight');
    expect(mocks.saveSettings).toHaveBeenCalledWith(
      expect.objectContaining({ theme: 'midnight' }),
    );
  });

  it('applies every supported theme and opens only named native support destinations', async () => {
    mocks.saveSettings.mockImplementation(async (next) => next);
    const user = userEvent.setup();
    render(<App />);
    await user.click(await screen.findByRole('button', { name: 'Settings' }));
    await user.click(screen.getByRole('button', { name: 'Appearance' }));
    const themes = [
      ['Graphite', 'graphite'],
      ['Adobe-style Dark', 'adobe-dark'],
      ['Light', 'light'],
      ['Midnight', 'midnight'],
      ['System', 'graphite'],
      ['High Contrast', 'high-contrast'],
    ];
    for (const [label, applied] of themes) {
      await user.click(screen.getByRole('radio', { name: new RegExp(label) }));
      expect(document.documentElement.dataset.theme).toBe(applied);
    }

    await user.click(screen.getByRole('button', { name: 'About & Support' }));
    await user.click(screen.getByRole('button', { name: 'GitHub' }));
    await user.click(screen.getByRole('button', { name: 'Buy Me a Coffee' }));
    await user.click(screen.getByRole('button', { name: 'Project website' }));
    expect(mocks.openSupportLink).toHaveBeenNthCalledWith(1, 'github');
    expect(mocks.openSupportLink).toHaveBeenNthCalledWith(2, 'coffee');
    expect(mocks.openSupportLink).toHaveBeenNthCalledWith(3, 'website');
  });

  it('serializes rapid preferences without letting an older save replace newer edits', async () => {
    let finishFirstSave!: (value: typeof mocks.settings) => void;
    const firstSave = new Promise<typeof mocks.settings>((resolve) => {
      finishFirstSave = resolve;
    });
    mocks.saveSettings.mockImplementation(async (next) => {
      if (mocks.saveSettings.mock.calls.length === 1) return firstSave;
      mocks.settings = next;
      return next;
    });
    const user = userEvent.setup();
    const app = render(<App />);
    await user.click(await screen.findByRole('button', { name: 'Settings' }));

    await user.click(
      screen.getByRole('switch', { name: /Close to system tray/ }),
    );
    await user.selectOptions(
      screen.getByLabelText('Default startup page'),
      'Ingest',
    );
    await user.click(
      screen.getByRole('switch', { name: /Check for updates automatically/ }),
    );
    await user.click(screen.getByRole('button', { name: 'Appearance' }));
    await user.click(screen.getByRole('radio', { name: /Midnight/ }));
    await user.selectOptions(
      screen.getByLabelText('Layout density'),
      'compact',
    );

    expect(mocks.saveSettings).toHaveBeenCalledTimes(1);
    finishFirstSave({
      ...mocks.settings,
      closeToTray: false,
    });
    await waitFor(() => expect(mocks.saveSettings).toHaveBeenCalledTimes(5));
    expect(mocks.saveSettings.mock.calls.at(-1)?.[0]).toEqual(
      expect.objectContaining({
        closeToTray: false,
        startupPage: 'Ingest',
        checkForUpdates: false,
        theme: 'midnight',
        density: 'compact',
      }),
    );
    await waitFor(() =>
      expect(screen.getByText('Preference saved.')).toBeVisible(),
    );
    expect(document.documentElement.dataset.theme).toBe('midnight');
    expect(document.documentElement.dataset.density).toBe('compact');

    app.unmount();
    render(<App />);
    await user.click(await screen.findByRole('button', { name: 'Settings' }));
    expect(
      screen.getByRole('switch', { name: /Close to system tray/ }),
    ).not.toBeChecked();
    expect(screen.getByLabelText('Default startup page')).toHaveValue('Ingest');
    await user.click(screen.getByRole('button', { name: 'Appearance' }));
    expect(screen.getByLabelText('Layout density')).toHaveValue('compact');
  });

  it('persists Library thumbnail size without regenerating media', async () => {
    mocks.saveSettings.mockImplementation(async (next) => next);
    const user = userEvent.setup();
    render(<App />);
    await screen.findByRole('heading', { name: 'Media library' });

    fireEvent.change(screen.getByLabelText('Thumbnail size'), {
      target: { value: '320' },
    });

    await waitFor(() =>
      expect(mocks.saveSettings).toHaveBeenCalledWith(
        expect.objectContaining({ libraryThumbnailWidth: 320 }),
      ),
    );
    expect(mocks.prepareMediaThumbnail).not.toHaveBeenCalled();
    expect(mocks.prepareHoverPreview).not.toHaveBeenCalled();
    expect(screen.getByText('320px')).toBeVisible();
    await user.click(screen.getByRole('button', { name: 'Settings' }));
  });

  it('keeps a failed preference visible and retryable', async () => {
    mocks.saveSettings
      .mockRejectedValueOnce(new Error('settings file temporarily unavailable'))
      .mockImplementationOnce(async (next) => next);
    const user = userEvent.setup();
    render(<App />);
    await user.click(await screen.findByRole('button', { name: 'Settings' }));
    await user.click(
      screen.getByRole('switch', { name: /Close to system tray/ }),
    );
    expect(
      await screen.findByText(
        /Settings were not saved.*temporarily unavailable/,
      ),
    ).toBeVisible();
    await user.click(
      screen.getByRole('button', { name: 'Retry saving preferences' }),
    );
    expect(
      await screen.findByText('Settings saved after retry.'),
    ).toBeVisible();
    expect(mocks.saveSettings).toHaveBeenCalledTimes(2);
  });

  it('checks public releases even when signed updates are not configured', async () => {
    mocks.checkPublicReleases.mockResolvedValue({
      version: '0.1.1-5',
      classification: 'Development',
      publishedAt: '2026-10-28T20:27:30Z',
      notes: 'Historical beta',
      releaseUrl:
        'https://github.com/Dubcodes/kairix-pimp/releases/tag/v0.1.1-5',
      installerUrl:
        'https://github.com/Dubcodes/kairix-pimp/releases/download/v0.1.1-5/Kairix-PIMP-Light-0.1.1-5-Windows-x64-Setup-Unsigned.exe',
      installerSizeBytes: 100,
      checksumUrl:
        'https://github.com/Dubcodes/kairix-pimp/releases/download/v0.1.1-5/SHA256SUMS.txt',
      buildInfoUrl:
        'https://github.com/Dubcodes/kairix-pimp/releases/download/v0.1.1-5/BUILD-INFO.txt',
      newerThanInstalled: false,
      versionComparison: 'older',
    });
    const user = userEvent.setup();
    render(<App />);
    await user.click(await screen.findByRole('button', { name: 'Settings' }));
    await user.click(screen.getByRole('button', { name: 'Updates' }));
    expect(
      await screen.findByText('Automatic updates not configured'),
    ).toBeVisible();
    expect(
      screen.getByRole('button', { name: 'Check for updates' }),
    ).toBeEnabled();
    expect(mocks.checkApprovedBetaUpdate).not.toHaveBeenCalled();
    await user.click(screen.getByRole('button', { name: 'Check for updates' }));
    await waitFor(() => expect(mocks.checkPublicReleases).toHaveBeenCalled());
    expect(mocks.checkApprovedBetaUpdate).not.toHaveBeenCalled();
    expect(await screen.findByText(/0.1.1-5 — Development/)).toBeVisible();
    await user.click(screen.getByRole('button', { name: 'Download update' }));
    expect(mocks.openPublicReleaseInstaller).toHaveBeenCalledWith(
      expect.stringContaining('/v0.1.1-5/'),
    );
    await user.click(screen.getByRole('button', { name: 'GitHub Releases' }));
    await user.click(
      screen.getByRole('button', { name: 'View available test builds' }),
    );
    expect(mocks.openSupportLink).toHaveBeenNthCalledWith(1, 'releases');
    expect(mocks.openSupportLink).toHaveBeenNthCalledWith(2, 'test-builds');
  });

  it('does not treat equal public SemVer as proof of equal executable bytes', async () => {
    mocks.checkPublicReleases.mockResolvedValue({
      version: '0.1.1-1',
      classification: 'Development',
      publishedAt: '2026-11-24T00:00:00Z',
      notes: 'Equal-version test release',
      releaseUrl:
        'https://github.com/Dubcodes/kairix-pimp/releases/tag/v0.1.1-1',
      installerUrl:
        'https://github.com/Dubcodes/kairix-pimp/releases/download/v0.1.1-1/Kairix-PIMP-Light-0.1.1-1-Windows-x64-Setup-Unsigned.exe',
      installerSizeBytes: 100,
      checksumUrl:
        'https://github.com/Dubcodes/kairix-pimp/releases/download/v0.1.1-1/SHA256SUMS.txt',
      buildInfoUrl:
        'https://github.com/Dubcodes/kairix-pimp/releases/download/v0.1.1-1/BUILD-INFO.txt',
      newerThanInstalled: false,
      versionComparison: 'same',
    });
    const user = userEvent.setup();
    render(<App />);
    await user.click(await screen.findByRole('button', { name: 'Settings' }));
    await user.click(screen.getByRole('button', { name: 'Updates' }));
    await user.click(screen.getByRole('button', { name: 'Check for updates' }));
    expect(
      await screen.findByText(/version equality alone does not prove/i),
    ).toBeVisible();
    expect(
      screen.getByRole('button', { name: 'Download same-version installer' }),
    ).toBeEnabled();
  });

  it('reports checking, available and up-to-date states for a configured signer', async () => {
    mocks.updaterConfiguration.mockResolvedValue({
      configured: true,
      channel: 'Development',
      endpoint: 'https://example.invalid/latest.json',
    });
    mocks.settings = { ...mocks.settings, checkForUpdates: false };
    const user = userEvent.setup();
    render(<App />);
    await user.click(await screen.findByRole('button', { name: 'Settings' }));
    await user.click(screen.getByRole('button', { name: 'Updates' }));
    const pending = deferred<null>();
    mocks.checkApprovedBetaUpdate.mockReturnValueOnce(pending.promise);
    await user.click(screen.getByRole('button', { name: 'Check for updates' }));
    expect(
      screen.getByText('Checking signed update and public release channels…'),
    ).toBeVisible();
    await act(async () => pending.resolve(null));
    expect(
      await screen.findByText(
        /No newer signed Development release is available/,
      ),
    ).toBeVisible();

    mocks.checkApprovedBetaUpdate.mockResolvedValueOnce({
      currentVersion: '0.1.1-2',
      version: '0.1.1-4',
      classification: 'Development',
    });
    await user.click(screen.getByRole('button', { name: 'Check for updates' }));
    expect(
      await screen.findByText(/Signed Development 0.1.1-4 is available/),
    ).toBeVisible();

    mocks.checkApprovedBetaUpdate.mockRejectedValueOnce(
      new Error('manifest unavailable'),
    );
    await user.click(screen.getByRole('button', { name: 'Check for updates' }));
    expect(
      await screen.findByText(
        /Signed update check failed: manifest unavailable/,
      ),
    ).toBeVisible();
  });

  it('offers validated Windows file actions for one locally available recording', async () => {
    mocks.catalogue = {
      media: [
        {
          id: 'media-1',
          relativePath: '20261024/clip.mp4',
          originalFilename: 'clip.mp4',
          sha256: 'abc',
          captureDateProvenance: 'unknown',
          ingestDate: '2026-10-24',
          fileType: 'mp4',
          tags: [],
          projectIds: [],
          notes: '',
          technical: { sizeBytes: 10 },
          available: true,
          needsReview: false,
        },
      ],
      projects: [],
      updatedAt: '2026-10-24T00:00:00Z',
    };
    const user = userEvent.setup();
    const writeText = vi.fn(async () => undefined);
    Object.defineProperty(navigator, 'clipboard', {
      configurable: true,
      value: { writeText },
    });
    render(<App />);
    await user.click(await screen.findByText('clip.mp4'));
    await user.click(screen.getByRole('button', { name: 'More actions' }));

    await user.click(
      screen.getByRole('button', { name: /Reveal in Explorer/ }),
    );
    await user.click(screen.getByRole('button', { name: /Open date folder/ }));
    await user.click(screen.getByRole('button', { name: /^Copy path$/ }));

    expect(mocks.revealMediaInExplorer).toHaveBeenCalledWith('media-1');
    expect(mocks.openMediaFolder).toHaveBeenCalledWith('media-1');
    expect(writeText).toHaveBeenCalledWith('C:\\Master\\20261024\\clip.mp4');
  });

  it('presents paired video and WAV as one searchable logical recording', async () => {
    mocks.choosePremiereManifestDestination.mockResolvedValue(
      'C:\\Exports\\selection.pimp-premiere.json',
    );
    mocks.exportPremiereManifest.mockResolvedValue(2);
    mocks.catalogue = {
      media: [
        {
          id: 'video',
          relativePath: '20261024/DJI_0001.MP4',
          originalFilename: 'DJI_0001.MP4',
          sha256: 'video-hash',
          captureDateProvenance: 'unknown',
          ingestDate: '2026-10-24',
          fileType: 'mp4',
          tags: [],
          projectIds: [],
          notes: '',
          technical: { sizeBytes: 2_000, hasAudio: false },
          attachedAudioId: 'audio',
          available: true,
          needsReview: false,
        },
        {
          id: 'audio',
          relativePath: '20261024/dji_0001.wav',
          originalFilename: 'dji_0001.wav',
          sha256: 'audio-hash',
          captureDateProvenance: 'unknown',
          ingestDate: '2026-10-24',
          fileType: 'wav',
          tags: ['lav'],
          projectIds: ['project'],
          notes: '',
          technical: { sizeBytes: 1_000 },
          available: true,
          needsReview: false,
        },
      ],
      projects: [
        {
          id: 'project',
          name: 'Sound Unit',
          workingDirectory: '.',
          mediaIds: ['audio'],
          notes: '',
          tags: [],
          createdAt: '2026-10-24T00:00:00Z',
        },
      ],
      updatedAt: '2026-10-24T00:00:00Z',
    };
    mocks.resolveMediaPath.mockImplementation(
      async (mediaId: string) => `C:\\Master\\${mediaId}`,
    );
    const user = userEvent.setup();
    const writeText = vi.fn(async () => undefined);
    Object.defineProperty(navigator, 'clipboard', {
      configurable: true,
      value: { writeText },
    });
    render(<App />);

    expect(await screen.findByText('DJI_0001.MP4')).toBeVisible();
    expect(screen.queryByRole('option', { name: /dji_0001.wav/i })).toBeNull();
    expect(screen.getByText(/2 associated files/)).toBeVisible();
    expect(screen.getByText('1 recording · 2 files')).toBeVisible();
    expect(screen.getByText('lav')).toBeVisible();
    expect(screen.getByText('Sound Unit')).toBeVisible();
    await user.type(
      screen.getByPlaceholderText(/Search filenames/),
      'dji_0001.wav',
    );
    await user.click(screen.getByRole('option', { name: /DJI_0001.MP4/ }));
    await user.click(screen.getByRole('button', { name: 'More actions' }));

    const associatedFiles = screen.getByRole('group', {
      name: 'Associated physical files',
    });
    expect(associatedFiles).toHaveTextContent('dji_0001.wav');
    expect(associatedFiles).toHaveTextContent(
      /DJI_0001\.MP4.*Integrity verified.*dji_0001\.wav.*Integrity verified/i,
    );
    await user.click(screen.getByRole('button', { name: 'Favourite' }));
    expect(mocks.updateMedia).toHaveBeenCalledWith({
      mediaIds: ['video', 'audio'],
      favourite: true,
    });
    await user.click(screen.getByRole('button', { name: /Copy file paths/ }));
    await waitFor(() =>
      expect(writeText).toHaveBeenCalledWith(
        'C:\\Master\\video\r\nC:\\Master\\audio',
      ),
    );
    await user.click(
      screen.getByRole('button', { name: 'Export Premiere manifest' }),
    );
    await waitFor(() =>
      expect(mocks.exportPremiereManifest).toHaveBeenCalledWith(
        ['video', 'audio'],
        'C:\\Exports\\selection.pimp-premiere.json',
      ),
    );
    await user.click(
      screen.getByRole('button', {
        name: 'Reveal dji_0001.wav in Explorer',
      }),
    );
    expect(mocks.revealMediaInExplorer).toHaveBeenCalledWith('audio');
    await user.click(screen.getByRole('button', { name: 'Projects' }));
    expect(screen.getByText('1 assigned recordings')).toBeVisible();
  });

  it('persists the attached-audio card preference and can re-evaluate pairing', async () => {
    mocks.saveSettings.mockImplementation(async (settings) => settings);
    const user = userEvent.setup();
    render(<App />);
    await user.click(await screen.findByRole('button', { name: 'Settings' }));
    await user.click(screen.getByRole('button', { name: 'Library & Storage' }));
    await user.click(
      screen.getByRole('switch', {
        name: /Show attached audio as separate cards/,
      }),
    );
    expect(mocks.saveSettings).toHaveBeenCalledWith(
      expect.objectContaining({ showAttachedAudioSeparately: true }),
    );
    await user.click(
      screen.getByRole('button', { name: 'Re-evaluate audio pairing' }),
    );
    expect(mocks.loadCatalogue).toHaveBeenCalled();
    expect(
      await screen.findByText(
        'External-audio pairing re-evaluated from the current catalogue.',
      ),
    ).toBeVisible();
  });

  it('supports desktop selection, batch favourites, multi-path copy and context actions', async () => {
    mocks.catalogue = {
      media: ['one', 'two', 'three'].map((name, index) => ({
        id: `media-${index + 1}`,
        relativePath: `20261024/${name}.mp4`,
        originalFilename: `${name}.mp4`,
        sha256: name,
        captureDateProvenance: 'unknown' as const,
        ingestDate: '2026-10-24',
        fileType: 'mp4',
        tags: [],
        projectIds: [],
        notes: '',
        favourite: false,
        technical: { sizeBytes: 10 },
        available: true,
        needsReview: false,
      })),
      projects: [],
      updatedAt: '2026-10-24T00:00:00Z',
    };
    mocks.resolveMediaPath.mockImplementation(
      async (mediaId: string) => `C:\\Master\\${mediaId}.mp4`,
    );
    const user = userEvent.setup();
    const writeText = vi.fn(async () => undefined);
    Object.defineProperty(navigator, 'clipboard', {
      configurable: true,
      value: { writeText },
    });
    render(<App />);

    await user.click(await screen.findByText('one.mp4'));
    await user.keyboard('{Control>}');
    await user.click(screen.getByText('three.mp4'));
    await user.keyboard('{/Control}');
    expect(screen.getByText('2 selected')).toBeVisible();

    expect(
      fireEvent.mouseDown(screen.getByText('two.mp4'), { shiftKey: true }),
    ).toBe(false);
    expect(
      fireEvent.mouseDown(
        screen.getByPlaceholderText(/Search filenames, folders/),
        { shiftKey: true },
      ),
    ).toBe(true);
    await user.keyboard('{Shift>}');
    await user.click(screen.getByText('two.mp4'));
    await user.keyboard('{/Shift}');
    expect(screen.getByRole('option', { name: /one.mp4/ })).toHaveAttribute(
      'aria-selected',
      'false',
    );
    expect(screen.getByRole('option', { name: /two.mp4/ })).toHaveAttribute(
      'aria-selected',
      'true',
    );

    await user.keyboard('{Control>}a{/Control}');
    expect(screen.getByText('3 selected')).toBeVisible();
    const mediaCard = screen.getByRole('option', { name: /two.mp4/ });
    expect(mediaCard).toHaveAttribute('draggable', 'false');
    const thumbnail = mediaCard.querySelector('img');
    if (thumbnail) expect(thumbnail).toHaveAttribute('draggable', 'false');
    expect(fireEvent.dragStart(mediaCard)).toBe(false);
    fireEvent.pointerDown(mediaCard, {
      pointerId: 7,
      button: 0,
      buttons: 1,
      clientX: 10,
      clientY: 10,
    });
    fireEvent.pointerMove(mediaCard, {
      pointerId: 7,
      buttons: 1,
      clientX: 13,
      clientY: 13,
    });
    fireEvent.pointerUp(mediaCard, {
      pointerId: 7,
      button: 0,
      buttons: 0,
      clientX: 13,
      clientY: 13,
    });
    expect(mocks.startNativeMediaDrag).not.toHaveBeenCalled();
    fireEvent.pointerDown(mediaCard, {
      pointerId: 8,
      button: 0,
      buttons: 1,
      clientX: 10,
      clientY: 10,
    });
    fireEvent.pointerMove(mediaCard, {
      pointerId: 8,
      buttons: 1,
      clientX: 15,
      clientY: 10,
    });
    await waitFor(() =>
      expect(mocks.startNativeMediaDrag).toHaveBeenCalledWith([
        'media-1',
        'media-3',
        'media-2',
      ]),
    );
    expect(await screen.findByText(/Windows drag cancelled/)).toBeVisible();
    fireEvent.click(mediaCard);
    expect(screen.getByText('3 selected')).toBeVisible();
    const folderButton = screen.getByRole('button', { name: /20261024/ });
    expect(folderButton).toHaveAttribute('draggable', 'false');
    expect(fireEvent.dragStart(folderButton)).toBe(false);
    fireEvent.pointerDown(folderButton, {
      pointerId: 9,
      button: 0,
      buttons: 1,
      clientX: 20,
      clientY: 20,
    });
    fireEvent.pointerMove(folderButton, {
      pointerId: 9,
      buttons: 1,
      clientX: 20,
      clientY: 25,
    });
    await waitFor(() =>
      expect(mocks.startNativeFolderDrag).toHaveBeenCalledWith('20261024'),
    );
    expect(
      screen.getByRole('toolbar', { name: 'Selected recordings' }),
    ).toBeVisible();
    await user.keyboard('{Control>}z{/Control}');
    expect(screen.getByText('2 selected')).toBeVisible();
    await user.keyboard('{Control>}y{/Control}');
    expect(screen.getByText('3 selected')).toBeVisible();
    const search = screen.getByPlaceholderText(/Search filenames, folders/);
    await user.click(search);
    await user.type(search, 'x');
    await user.keyboard('{Control>}z{/Control}');
    expect(screen.getByText('3 selected')).toBeVisible();
    await user.clear(search);
    await user.click(screen.getByRole('button', { name: 'More actions' }));
    await user.click(screen.getByRole('button', { name: 'Favourite' }));
    expect(mocks.updateMedia).toHaveBeenCalledWith({
      mediaIds: ['media-1', 'media-3', 'media-2'],
      favourite: true,
    });

    await user.click(screen.getByRole('button', { name: /Copy file paths/ }));
    await waitFor(() =>
      expect(writeText).toHaveBeenCalledWith(
        'C:\\Master\\media-1.mp4\r\nC:\\Master\\media-3.mp4\r\nC:\\Master\\media-2.mp4',
      ),
    );

    await user.pointer({
      keys: '[MouseRight]',
      target: screen.getByText('two.mp4'),
    });
    expect(
      screen.getByRole('menu', { name: 'Recording context menu' }),
    ).toBeVisible();
    await user.click(
      screen.getByRole('menuitem', { name: 'Go to folder in PIMP' }),
    );
    expect(screen.getByRole('option', { name: /two.mp4/ })).toHaveClass(
      'located',
    );

    const content = document.querySelector('.library-panel') as HTMLElement;
    const scrollTo = vi.fn();
    Object.defineProperty(content, 'scrollTop', {
      configurable: true,
      value: 600,
      writable: true,
    });
    Object.defineProperty(content, 'scrollTo', {
      configurable: true,
      value: scrollTo,
    });
    fireEvent.scroll(content);
    vi.stubGlobal(
      'matchMedia',
      vi.fn(() => ({ matches: true })),
    );
    await user.click(
      await screen.findByRole('button', { name: 'Scroll Library to top' }),
    );
    expect(scrollTo).toHaveBeenCalledWith({ top: 0, behavior: 'auto' });
    vi.unstubAllGlobals();
  });

  it('opens keyboard-accessible folder actions and reviews relocation before approval', async () => {
    mocks.saveSettings.mockImplementation(async (settings) => settings);
    mocks.catalogue = {
      media: ['clip.mp4', 'clip.wav'].map((name, index) => ({
        id: index === 0 ? 'video' : 'audio',
        relativePath: `20261120/DCIM/DJI_001/${name}`,
        originalFilename: name,
        sha256: `hash-${index}`,
        captureDateProvenance: 'unknown' as const,
        ingestDate: '2026-11-20',
        fileType: index === 0 ? 'mp4' : 'wav',
        tags: ['DJI'],
        projectIds: ['project-1'],
        notes: 'preserved',
        attachedAudioId: index === 0 ? 'audio' : undefined,
        technical: { sizeBytes: 10 },
        available: false,
        needsReview: true,
      })),
      projects: [],
      updatedAt: '2026-11-20T00:00:00Z',
    };
    mocks.chooseFolder.mockResolvedValue('C:\\Master\\20261120');
    mocks.reviewMediaRelocation.mockResolvedValue({
      exact: 2,
      unresolved: 0,
      ambiguous: 0,
      mismatched: 0,
      matches: [
        {
          mediaId: 'video',
          previousRelativePath: '20261120/DCIM/DJI_001/clip.mp4',
          candidateRelativePath: '20261120/clip.mp4',
          originalFilename: 'clip.mp4',
          status: 'exact',
          detail: 'Filename, size and SHA-256 match',
        },
        {
          mediaId: 'audio',
          previousRelativePath: '20261120/DCIM/DJI_001/clip.wav',
          candidateRelativePath: '20261120/clip.wav',
          originalFilename: 'clip.wav',
          status: 'exact',
          detail: 'Filename, size and SHA-256 match',
        },
      ],
    });
    mocks.approveMediaRelocation.mockResolvedValue(2);
    const user = userEvent.setup();
    render(<App />);

    const folder = await screen.findByRole('button', {
      name: /20261120\/DCIM\/DJI_001/,
    });
    folder.focus();
    await user.keyboard('{Shift>}{F10}{/Shift}');
    expect(
      screen.getByRole('menu', { name: 'Folder context menu' }),
    ).toBeVisible();
    await user.click(
      screen.getByRole('menuitem', {
        name: 'Mark folder media as temporarily stored elsewhere',
      }),
    );
    await waitFor(() =>
      expect(mocks.saveSettings).toHaveBeenLastCalledWith(
        expect.objectContaining({
          temporaryStorageMediaIds: ['audio', 'video'],
        }),
      ),
    );
    await user.click(screen.getByLabelText('Include unavailable'));
    expect(
      screen.getAllByLabelText(
        'Intentionally stored elsewhere; unavailable on this device',
      ),
    ).toHaveLength(1);

    folder.focus();
    await user.keyboard('{Shift>}{F10}{/Shift}');
    await user.click(
      screen.getByRole('menuitem', {
        name: 'Select all recordings in folder',
      }),
    );
    expect(screen.getByText('1 selected')).toBeVisible();

    folder.focus();
    await user.keyboard('{Shift>}{F10}{/Shift}');
    await user.click(
      screen.getByRole('menuitem', { name: 'Locate moved folder' }),
    );
    expect(
      await screen.findByRole('dialog', { name: 'Review moved media' }),
    ).toBeVisible();
    expect(mocks.reviewMediaRelocation).toHaveBeenCalledWith(
      ['video', 'audio'],
      'C:\\Master\\20261120',
    );
    await user.click(
      screen.getByRole('button', { name: 'Approve 2 exact matches' }),
    );
    expect(mocks.approveMediaRelocation).toHaveBeenCalledWith([
      { mediaId: 'video', relativePath: '20261120/clip.mp4' },
      { mediaId: 'audio', relativePath: '20261120/clip.wav' },
    ]);
    expect(
      await screen.findByText(
        '2 physical file references relinked. No media was moved or copied.',
      ),
    ).toBeVisible();
  });

  it('filters current project usage evidence by project and category', async () => {
    mocks.catalogue = {
      media: [
        'timeline.mp4',
        'imported.mp4',
        'unverified.mp4',
        'unused.mp4',
      ].map((name, index) => ({
        id: `media-${index}`,
        relativePath: `20261130/${name}`,
        originalFilename: name,
        sha256: `hash-${index}`,
        captureDateProvenance: 'unknown' as const,
        ingestDate: '2026-11-30T00:00:00Z',
        fileType: 'mp4',
        tags: [],
        projectIds: index === 2 ? ['project-a'] : [],
        notes: '',
        technical: { sizeBytes: 10 },
        available: true,
        needsReview: false,
      })),
      projects: [
        {
          id: 'project-a',
          name: 'Project A',
          workingDirectory: 'C:\\Projects\\Project A',
          mediaIds: [],
          notes: '',
          tags: [],
          createdAt: '2026-11-30T00:00:00Z',
        },
      ],
      updatedAt: '2026-11-30T00:00:00Z',
    };
    mocks.listProjectUsageEvidence.mockResolvedValue([
      {
        projectId: 'project-a',
        mediaId: 'media-0',
        category: 'timeline',
        evidence: 'used-in-saved-timeline',
      },
      {
        projectId: 'project-a',
        mediaId: 'media-1',
        category: 'imported',
        evidence: 'imported-into-saved-project',
      },
      {
        projectId: 'project-a',
        mediaId: 'media-2',
        category: 'unverified',
        evidence: 'catalogue-association',
      },
    ]);
    const user = userEvent.setup();
    render(<App />);

    await user.click(
      await screen.findByRole('combobox', { name: 'Filter by project usage' }),
    );
    await user.click(screen.getByRole('option', { name: 'Project A' }));
    await user.selectOptions(
      screen.getByRole('combobox', { name: 'Project usage category' }),
      'timeline',
    );

    expect(screen.getByText('timeline.mp4')).toBeVisible();
    expect(screen.queryByText('imported.mp4')).not.toBeInTheDocument();
    await user.selectOptions(
      screen.getByRole('combobox', { name: 'Project usage category' }),
      'none',
    );
    expect(screen.getByText('unused.mp4')).toBeVisible();
    expect(screen.queryByText('unverified.mp4')).not.toBeInTheDocument();
  });

  it('queues one reviewed batch from Library with the paired and recording audio identities', async () => {
    mocks.catalogue.media = ['one.mp4', 'one.wav', 'two.mp4'].map(
      (filename, index) => ({
        id: String(index),
        originalFilename: filename,
        relativePath: 'Day/' + filename,
        sha256: String(index).repeat(64),
        captureDateProvenance: 'unknown' as const,
        ingestDate: '2026-10-24',
        fileType: index === 1 ? 'wav' : 'mp4',
        attachedAudioId: index === 0 ? '1' : undefined,
        tags: [],
        projectIds: [],
        notes: '',
        technical: { sizeBytes: 10, hasAudio: true },
        available: true,
        needsReview: false,
      }),
    );
    const user = userEvent.setup();
    render(<App />);
    for (const name of ['Select one.mp4', 'Select two.mp4']) {
      await user.click(await screen.findByRole('checkbox', { name }));
    }
    await user.click(screen.getByRole('button', { name: 'Processing' }));
    expect(screen.getByText(/1 paired WAV · 1 recording audio/)).toBeVisible();
    await user.click(
      screen.getByRole('button', { name: 'Queue selected (2)' }),
    );
    expect(mocks.enqueueProcessingJobs).toHaveBeenCalledTimes(1);
    const requests = mocks.enqueueProcessingJobs.mock.calls[0][0];
    expect(requests).toEqual(
      ['0', '2'].map((id, index) => ({
        mediaId: id,
        contentSha256: id.repeat(64),
        configuration: {
          schemaVersion: 1,
          execution: 'local-only',
          transcript: true,
          visualObservations: true,
          audioInput: {
            mediaId: String(index + 1),
            contentSha256: String(index + 1).repeat(64),
          },
        },
      })),
    );
    expect(
      await screen.findByText(/2 recordings checked against saved jobs/),
    ).toBeVisible();
  });

  it('toggles independent Library checkboxes without collapsing multiselection', async () => {
    mocks.catalogue = {
      media: ['one', 'two', 'three'].map((name, index) => ({
        id: `media-${index + 1}`,
        relativePath: `20261024/${name}.mp4`,
        originalFilename: `${name}.mp4`,
        sha256: name,
        captureDateProvenance: 'unknown' as const,
        ingestDate: '2026-10-24',
        fileType: 'mp4',
        tags: [],
        projectIds: [],
        notes: '',
        technical: { sizeBytes: 10 },
        available: true,
        needsReview: false,
      })),
      projects: [],
      updatedAt: '2026-10-24T00:00:00Z',
    };
    const user = userEvent.setup();
    render(<App />);

    const first = await screen.findByRole('checkbox', {
      name: 'Select one.mp4',
    });
    const third = screen.getByRole('checkbox', { name: 'Select three.mp4' });
    await user.click(first);
    await user.click(third);
    expect(first).toBeChecked();
    expect(third).toBeChecked();
    expect(screen.getByText('2 selected')).toBeVisible();
    expect(first.closest('.thumb')).toBeNull();
    expect(third.closest('.thumb')).toBeNull();

    first.focus();
    await user.keyboard(' ');
    expect(first).not.toBeChecked();
    expect(third).toBeChecked();
    expect(screen.getByText('1 selected')).toBeVisible();
  });

  it('loads the selected description and ignores a late save for another selection', async () => {
    mocks.catalogue = {
      media: ['one', 'two'].map((name, index) => ({
        id: `media-${index + 1}`,
        relativePath: `20261024/${name}.mp4`,
        originalFilename: `${name}.mp4`,
        sha256: name,
        captureDateProvenance: 'unknown' as const,
        ingestDate: '2026-10-24',
        fileType: 'mp4',
        tags: [],
        projectIds: [],
        notes: `${name} saved note`,
        technical: { sizeBytes: 10 },
        available: true,
        needsReview: false,
      })),
      projects: [],
      updatedAt: '2026-10-24T00:00:00Z',
    };
    const pending = deferred<typeof mocks.catalogue>();
    mocks.updateMedia.mockReturnValueOnce(pending.promise);
    const user = userEvent.setup();
    render(<App />);

    await user.click(
      await screen.findByRole('checkbox', { name: 'Select one.mp4' }),
    );
    await user.click(screen.getByRole('button', { name: 'More actions' }));
    const description = screen.getByRole('textbox', {
      name: /Description for one.mp4/,
    });
    expect(description).toHaveValue('one saved note');
    await user.clear(description);
    await user.type(description, 'updated one');
    await user.click(screen.getByRole('button', { name: 'Save description' }));
    expect(screen.getByRole('button', { name: 'Saving…' })).toBeDisabled();
    expect(mocks.updateMedia).toHaveBeenCalledWith({
      mediaIds: ['media-1'],
      notes: 'updated one',
    });

    await user.click(screen.getByText('two.mp4'));
    expect(
      screen.getByRole('textbox', { name: /Description for two.mp4/ }),
    ).toHaveValue('two saved note');
    pending.resolve({
      ...mocks.catalogue,
      media: mocks.catalogue.media.map((item) =>
        item.id === 'media-1' ? { ...item, notes: 'updated one' } : item,
      ),
    });
    await waitFor(() =>
      expect(
        screen.getByRole('textbox', { name: /Description for two.mp4/ }),
      ).toHaveValue('two saved note'),
    );
  });

  it('preserves a failed description draft and reports the failure', async () => {
    mocks.catalogue = {
      media: [
        {
          id: 'media-1',
          relativePath: '20261024/clip.mp4',
          originalFilename: 'clip.mp4',
          sha256: 'clip',
          captureDateProvenance: 'unknown',
          ingestDate: '2026-10-24',
          fileType: 'mp4',
          tags: [],
          projectIds: [],
          notes: '',
          technical: { sizeBytes: 10 },
          available: true,
          needsReview: false,
        },
      ],
      projects: [],
      updatedAt: '2026-10-24T00:00:00Z',
    };
    mocks.updateMedia.mockRejectedValueOnce(new Error('disk unavailable'));
    const user = userEvent.setup();
    render(<App />);
    await user.click(
      await screen.findByRole('checkbox', { name: 'Select clip.mp4' }),
    );
    await user.click(screen.getByRole('button', { name: 'More actions' }));
    const description = screen.getByRole('textbox', {
      name: /Description for clip.mp4/,
    });
    await user.type(description, 'Keep this draft');
    await user.click(screen.getByRole('button', { name: 'Save description' }));
    expect(await screen.findByText('Failed: disk unavailable')).toBeVisible();
    expect(description).toHaveValue('Keep this draft');
  });

  it('retries a broken static thumbnail twice before falling back with diagnostics', async () => {
    mocks.catalogue = {
      media: [
        {
          id: 'media-1',
          relativePath: '20261024/clip.mp4',
          originalFilename: 'clip.mp4',
          sha256: 'clip',
          captureDateProvenance: 'unknown',
          ingestDate: '2026-10-24',
          fileType: 'mp4',
          tags: [],
          projectIds: [],
          notes: '',
          technical: { sizeBytes: 10 },
          thumbnailPath: 'media-1.jpg',
          available: true,
          needsReview: false,
        },
      ],
      projects: [],
      updatedAt: '2026-10-24T00:00:00Z',
    };
    mocks.loadThumbnailSources.mockResolvedValue({
      'media-1': 'asset://localhost/media-1.jpg',
    });
    render(<App />);
    const image = await waitFor(() => {
      const candidate = document.querySelector(
        'img[src="asset://localhost/media-1.jpg"]',
      );
      expect(candidate).not.toBeNull();
      return candidate as HTMLImageElement;
    });
    expect(image).toHaveAttribute('draggable', 'false');
    expect(fireEvent.dragStart(image)).toBe(false);
    expect(mocks.startNativeMediaDrag).not.toHaveBeenCalled();
    fireEvent.error(image);
    const retryOne = await waitFor(() => {
      const candidate = document.querySelector(
        'img[src="asset://localhost/media-1.jpg?pimp_retry=1"]',
      );
      expect(candidate).not.toBeNull();
      return candidate as HTMLImageElement;
    });
    fireEvent.error(retryOne);
    const retryTwo = await waitFor(
      () => {
        const candidate = document.querySelector(
          'img[src="asset://localhost/media-1.jpg?pimp_retry=2"]',
        );
        expect(candidate).not.toBeNull();
        return candidate as HTMLImageElement;
      },
      { timeout: 2_000 },
    );
    fireEvent.error(retryTwo);
    expect(await screen.findByText('MP4')).toBeVisible();
    expect(mocks.logUiError).toHaveBeenCalledWith(
      'Static thumbnail failed after bounded retries for media media-1',
    );
  });

  it('prepares one missing visible thumbnail and reuses it in Projects', async () => {
    mocks.settings.previewPreloading = 'hovered';
    const originalObserver = globalThis.IntersectionObserver;
    class ImmediateIntersectionObserver {
      constructor(private readonly callback: IntersectionObserverCallback) {}
      observe(target: Element) {
        this.callback(
          [{ isIntersecting: true, target } as IntersectionObserverEntry],
          this as unknown as IntersectionObserver,
        );
      }
      unobserve() {}
      disconnect() {}
      takeRecords() {
        return [];
      }
      root = null;
      rootMargin = '0px';
      thresholds = [0];
    }
    globalThis.IntersectionObserver =
      ImmediateIntersectionObserver as unknown as typeof IntersectionObserver;
    mocks.catalogue = {
      media: [
        {
          id: 'shared-thumbnail',
          relativePath: '20261024/shared.mp4',
          originalFilename: 'shared.mp4',
          sha256: 'shared-sha',
          captureDateProvenance: 'unknown',
          ingestDate: '2026-10-24',
          fileType: 'mp4',
          tags: [],
          projectIds: ['project-a'],
          notes: '',
          technical: { sizeBytes: 10 },
          available: true,
          needsReview: false,
        },
      ],
      projects: [
        {
          id: 'project-a',
          name: 'Shared thumbnail project',
          workingDirectory: 'C:\\Projects\\Shared',
          mediaIds: ['shared-thumbnail'],
          notes: '',
          tags: [],
          createdAt: '2026-10-24T00:00:00Z',
        },
      ],
      updatedAt: '2026-10-24T00:00:00Z',
    };
    mocks.prepareMediaThumbnail.mockResolvedValue(
      'asset://localhost/shared-thumbnail.jpg',
    );
    mocks.inventoryProject.mockResolvedValue({
      projectId: 'project-a',
      rootPath: 'C:\\Projects\\Shared',
      itemCount: 0,
      sizeBytes: 0,
      scannedAt: '2026-10-24T00:00:00Z',
      items: [],
    });
    const user = userEvent.setup();
    try {
      render(<App />);
      await user.click(await screen.findByRole('button', { name: 'Library' }));
      await waitFor(() =>
        expect(mocks.prepareMediaThumbnail).toHaveBeenCalledTimes(1),
      );
      await user.click(screen.getByRole('button', { name: 'Projects' }));
      await user.click(
        screen.getByRole('button', { name: /Shared thumbnail project/ }),
      );
      await waitFor(() =>
        expect(
          document.querySelector(
            'img[src="asset://localhost/shared-thumbnail.jpg"]',
          ),
        ).not.toBeNull(),
      );
      expect(mocks.prepareMediaThumbnail).toHaveBeenCalledTimes(1);
    } finally {
      globalThis.IntersectionObserver = originalObserver;
    }
  });

  it('explains optional feature loss when FFmpeg tools are missing', async () => {
    mocks.mediaToolsStatus.mockResolvedValue({
      ffmpegAvailable: false,
      ffprobeAvailable: false,
    });
    render(<App />);
    expect(
      await screen.findByText(/FFmpeg thumbnails are disabled/),
    ).toHaveTextContent(
      'Verified ingest, catalogue, search and metadata remain available',
    );
    expect(screen.getByText('winget install Gyan.FFmpeg')).toBeVisible();
  });

  it.each([
    ['tag-only', ['Remote tag'], [], 'Remote tag'],
    ['project-only', [], ['remote-project'], 'Remote Project'],
  ])(
    'refreshes the open library after a remote %s event',
    async (_kind, tags, projectIds, visibleMetadata) => {
      vi.useFakeTimers();
      try {
        render(<App />);
        await act(async () => {
          await Promise.resolve();
          await Promise.resolve();
          await Promise.resolve();
        });
        mocks.catalogue = {
          media: [
            {
              id: 'media-1',
              relativePath: '2026-10-24/clip.mp4',
              originalFilename: 'clip.mp4',
              sha256: 'abc',
              captureDateProvenance: 'unknown',
              ingestDate: '2026-10-24',
              fileType: 'mp4',
              tags,
              projectIds,
              notes: '',
              technical: { sizeBytes: 10 },
              available: true,
              needsReview: false,
            },
          ],
          projects: projectIds.length
            ? [
                {
                  id: 'remote-project',
                  name: 'Remote Project',
                  workingDirectory: '.',
                  mediaIds: ['media-1'],
                  notes: '',
                  tags: [],
                  createdAt: '2026-10-24T00:00:00Z',
                },
              ]
            : [],
          updatedAt: '2026-10-24T00:00:00Z',
        };
        mocks.catalogueSignature.mockResolvedValue('remote-signature');
        await act(async () => {
          await vi.advanceTimersByTimeAsync(3_000);
        });
        expect(screen.getByText(visibleMetadata)).toBeVisible();
        expect(mocks.rescan).toHaveBeenCalledWith(false);
      } finally {
        vi.useRealTimers();
      }
    },
  );

  it('keeps the library usable while editing metadata on a copying file', async () => {
    mocks.jobs = [
      {
        schemaVersion: 1,
        id: 'job-1',
        state: 'copying',
        createdAt: '2026-10-24T00:00:00Z',
        updatedAt: '2026-10-24T00:00:00Z',
        batchTimestamp: '2026-10-24T00:00:00Z',
        files: [
          {
            id: 'file-1',
            mediaId: 'media-1',
            sourcePath: 'E:/clip.mp4',
            destinationPath: 'C:/Master/20261024/clip.mp4',
            relativePath: '20261024/clip.mp4',
            originalFilename: 'clip.mp4',
            sizeBytes: 100,
            bytesTransferred: 25,
            state: 'copying',
            metadata: {
              tags: [],
              projectIds: [],
              notes: '',
              favourite: false,
            },
          },
        ],
        unsupported: [],
        failures: [],
        currentFile: 'clip.mp4',
        bytesTotal: 100,
        bytesTransferred: 25,
        filesCompleted: 0,
      },
    ];
    mocks.updateIngestFileMetadata.mockImplementation(
      async () => mocks.jobs[0],
    );
    const user = userEvent.setup();
    render(<App />);
    await user.click(await screen.findByRole('button', { name: /1 active/ }));
    const tags = screen.getByPlaceholderText('Track, onboard, interview');
    await user.type(tags, 'Race');
    expect(mocks.updateIngestFileMetadata).toHaveBeenLastCalledWith(
      'job-1',
      'file-1',
      expect.objectContaining({ tags: ['Race'] }),
    );
    await user.type(
      screen.getByRole('textbox', { name: 'Description' }),
      'Lead lap',
    );
    expect(mocks.updateIngestFileMetadata).toHaveBeenCalledWith(
      'job-1',
      'file-1',
      { notes: 'Lead lap' },
    );
    await user.click(screen.getByRole('checkbox', { name: 'Favourite' }));
    expect(mocks.updateIngestFileMetadata).toHaveBeenLastCalledWith(
      'job-1',
      'file-1',
      { favourite: true },
    );
    await user.click(screen.getByRole('button', { name: 'Library' }));
    expect(screen.getByRole('heading', { name: 'Library' })).toBeVisible();
  });

  it('keeps an unsaved favourite edit across interleaved progress and completion updates', async () => {
    mocks.jobs = [
      {
        schemaVersion: 1,
        id: 'job-1',
        state: 'copying',
        createdAt: '2026-10-24T00:00:00Z',
        updatedAt: '2026-10-24T00:00:00Z',
        batchTimestamp: '2026-10-24T00:00:00Z',
        files: [
          {
            id: 'file-1',
            mediaId: 'media-1',
            sourcePath: 'E:/clip.mp4',
            destinationPath: 'C:/Master/20261024/clip.mp4',
            relativePath: '20261024/clip.mp4',
            originalFilename: 'clip.mp4',
            sizeBytes: 100,
            bytesTransferred: 25,
            state: 'copying',
            metadata: { tags: [], projectIds: [], notes: '', favourite: false },
          },
        ],
        unsupported: [],
        failures: [],
        currentFile: 'clip.mp4',
        bytesTotal: 100,
        bytesTransferred: 25,
        filesCompleted: 0,
      },
    ];
    let resolveWrite: ((job: import('./bridge').IngestJob) => void) | undefined;
    mocks.updateIngestFileMetadata.mockImplementation(
      () =>
        new Promise((resolve) => {
          resolveWrite = resolve;
        }),
    );
    const user = userEvent.setup();
    render(<App />);
    await user.click(await screen.findByRole('button', { name: /1 active/ }));
    const favourite = screen.getByRole('checkbox', { name: 'Favourite' });
    await user.click(favourite);
    expect(favourite).toBeChecked();

    const staleCompletion = structuredClone(mocks.jobs);
    staleCompletion[0].state = 'completed';
    staleCompletion[0].files[0].state = 'completed';
    staleCompletion[0].files[0].bytesTransferred = 100;
    await act(async () => mocks.jobListener?.(staleCompletion));
    expect(screen.getByRole('checkbox', { name: 'Favourite' })).toBeChecked();

    await act(async () => resolveWrite?.(staleCompletion[0]));
  });

  it('reports a metadata persistence error without reverting the local edit', async () => {
    mocks.jobs = [
      {
        schemaVersion: 1,
        id: 'job-1',
        state: 'copying',
        createdAt: '2026-10-24T00:00:00Z',
        updatedAt: '2026-10-24T00:00:00Z',
        batchTimestamp: '2026-10-24T00:00:00Z',
        files: [
          {
            id: 'file-1',
            mediaId: 'media-1',
            sourcePath: 'E:/clip.mp4',
            destinationPath: 'C:/Master/20261024/clip.mp4',
            relativePath: '20261024/clip.mp4',
            originalFilename: 'clip.mp4',
            sizeBytes: 100,
            bytesTransferred: 25,
            state: 'copying',
            metadata: { tags: [], projectIds: [], notes: '', favourite: false },
          },
        ],
        unsupported: [],
        failures: [],
        currentFile: 'clip.mp4',
        bytesTotal: 100,
        bytesTransferred: 25,
        filesCompleted: 0,
      },
    ];
    mocks.updateIngestFileMetadata.mockRejectedValue(
      new Error('simulated metadata write failure'),
    );
    const user = userEvent.setup();
    render(<App />);
    await user.click(await screen.findByRole('button', { name: /1 active/ }));
    await user.click(screen.getByRole('checkbox', { name: 'Favourite' }));
    expect(screen.getByRole('checkbox', { name: 'Favourite' })).toBeChecked();
    expect(
      await screen.findByText('simulated metadata write failure'),
    ).toBeVisible();
  });

  it('refreshes local availability without a catalogue event or media rescan', async () => {
    vi.useFakeTimers();
    try {
      render(<App />);
      await act(async () => {
        await Promise.resolve();
        await Promise.resolve();
        await Promise.resolve();
      });
      mocks.catalogue = {
        media: [
          {
            id: 'arrived',
            relativePath: '20261024/arrived.mp4',
            originalFilename: 'arrived.mp4',
            sha256: 'abc',
            captureDateProvenance: 'unknown',
            ingestDate: '2026-10-24',
            fileType: 'mp4',
            tags: [],
            projectIds: [],
            notes: '',
            technical: { sizeBytes: 10 },
            available: true,
            needsReview: false,
          },
        ],
        projects: [],
        updatedAt: '2026-10-24T00:00:00Z',
      };
      mocks.refreshMediaAvailability.mockResolvedValue(true);
      await act(async () => {
        await vi.advanceTimersByTimeAsync(3_000);
      });
      expect(screen.getByText('arrived.mp4')).toBeVisible();
      expect(mocks.rescan).toHaveBeenCalledWith(false);
    } finally {
      vi.useRealTimers();
    }
  });

  it('switches the main file on a registered project without registering it again', async () => {
    mocks.catalogue = {
      ...mocks.catalogue,
      projects: [
        {
          id: 'project-a',
          name: 'Studio',
          workingDirectory: '.',
          notes: '',
          tags: [],
          mediaIds: [],
          createdAt: '2026-01-01T00:00:00Z',
        },
      ],
    };
    const inventory = {
      projectId: 'project-a',
      rootPath: 'C:\\Projects\\Studio',
      itemCount: 2,
      sizeBytes: 10,
      scannedAt: '2026-12-20T00:00:00Z',
      items: [],
      premiereChoices: [
        { fileName: 'Main.prproj', token: 'first' },
        { fileName: 'Second.prproj', token: 'second' },
      ],
    };
    mocks.inventoryProject
      .mockResolvedValueOnce({
        ...inventory,
        mainPremiereProject: 'Main.prproj',
      })
      .mockResolvedValue({
        ...inventory,
        mainPremiereProject: 'Second.prproj',
      });
    const user = userEvent.setup();
    render(<App />);
    await user.click(await screen.findByRole('button', { name: 'Projects' }));
    await user.click(
      screen.getByRole('button', { name: /Studio.*0 assigned/ }),
    );
    await user.click(
      await screen.findByRole('combobox', { name: 'Main Premiere file' }),
    );
    await user.click(screen.getByRole('option', { name: 'Second.prproj' }));
    const save = screen.getByRole('button', { name: 'Set main project' });
    save.focus();
    await user.keyboard('{Enter}');
    expect(mocks.chooseMainPremiereProject).toHaveBeenCalledWith(
      'project-a',
      null,
      'second',
    );
    expect(
      await screen.findByText('Second.prproj', { selector: 'strong' }),
    ).toBeVisible();
  });

  it('surfaces returned-project discovery issues concisely', async () => {
    mocks.discoverReturnedProjects.mockResolvedValue({
      foldersInspected: 2,
      manifestsFound: 1,
      reassociated: 0,
      metadataRestored: 0,
      conflicts: 0,
      issues: [
        'Returned project manifest changed after discovery',
        'Another bounded manifest could not be read',
      ],
      cancelled: false,
    });
    render(<App />);
    expect(
      await screen.findByText(
        'Returned-project discovery: Returned project manifest changed after discovery (1 more)',
      ),
    ).toBeVisible();
  });
});
