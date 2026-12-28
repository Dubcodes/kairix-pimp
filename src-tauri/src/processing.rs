use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use uuid::Uuid;

use crate::resource_governor;

pub const RESULT_SCHEMA_VERSION: u32 = 1;
pub const JOB_SCHEMA_VERSION: u32 = 1;
pub const PORTABLE_EXTENSION_KEY: &str = "kairix.analysis.v1";

/// Runs a future local worker inside the same low-priority admission lifetime.
/// Keeping the permit around the closure prevents an inference adapter from
/// accidentally escaping resource governance. No worker is connected in Light.
#[allow(dead_code)] // Called by the future inference adapter; tested now to lock the safety boundary.
pub fn with_resource_admission<T>(
    governor: &resource_governor::VolumeGovernor,
    volume_id: String,
    cancelled: impl Fn() -> bool,
    work: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    let _permit = governor.acquire(
        resource_governor::Request::new(
            "Local analysis processing",
            resource_governor::PRIORITY_MAINTENANCE,
            true,
            vec![resource_governor::VolumeNeed::read(volume_id)],
        ),
        cancelled,
    )?;
    work()
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ModelProvenance {
    pub pipeline: String,
    pub pipeline_version: String,
    pub model_id: String,
    pub model_version: String,
    pub runtime: String,
    #[serde(default)]
    pub configuration: BTreeMap<String, serde_json::Value>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TranscriptObservation {
    pub start_seconds: f64,
    pub end_seconds: f64,
    pub text: String,
    #[serde(default)]
    pub speaker: Option<String>,
    #[serde(default)]
    pub confidence: Option<f64>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct VisualObservation {
    pub timestamp_seconds: f64,
    pub kind: String,
    pub label: String,
    #[serde(default)]
    pub confidence: Option<f64>,
    #[serde(default)]
    pub detail: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AnalysisResult {
    pub schema_version: u32,
    pub id: String,
    pub media_id: String,
    pub content_sha256: String,
    pub configuration_hash: String,
    pub started_at: String,
    pub completed_at: String,
    pub provenance: ModelProvenance,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub transcript: Vec<TranscriptObservation>,
    #[serde(default)]
    pub visual_observations: Vec<VisualObservation>,
    #[serde(default)]
    pub extensions: BTreeMap<String, serde_json::Value>,
}

/// Persist only the local request supported by Light. No command strings,
/// paths, provider credentials or model parameters are accepted here.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProcessingConfiguration {
    schema_version: u32,
    transcript: bool,
    visual_observations: bool,
    execution: String,
}

impl ProcessingConfiguration {
    fn hash(&self) -> Result<String, String> {
        use sha2::{Digest, Sha256};
        if self.schema_version != 1
            || self.execution != "local-only"
            || !(self.transcript || self.visual_observations)
        {
            return Err("Select a supported local processing request.".into());
        }
        // Hash the same JSON Value representation used for the original queue.
        let value = serde_json::to_value(self).map_err(|e| e.to_string())?;
        let bytes = serde_json::to_vec(&value).map_err(|e| e.to_string())?;
        Ok(format!("{:x}", Sha256::digest(bytes)))
    }

    fn original_request() -> Self {
        Self {
            schema_version: 1,
            transcript: true,
            visual_observations: true,
            execution: "local-only".into(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ProcessingJob {
    pub schema_version: u32,
    pub id: String,
    pub media_id: String,
    pub content_sha256: String,
    pub configuration_hash: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub configuration: Option<ProcessingConfiguration>,
    pub state: String,
    pub stage: String,
    pub progress: f64,
    pub attempt: u32,
    pub queued_at: String,
    pub updated_at: String,
    #[serde(default)]
    pub started_at: Option<String>,
    #[serde(default)]
    pub completed_at: Option<String>,
    #[serde(default)]
    pub result_id: Option<String>,
    #[serde(default)]
    pub error: Option<String>,
}

impl ProcessingJob {
    fn new(media_id: &str, content_sha256: &str, configuration_hash: &str) -> Self {
        let now = Utc::now().to_rfc3339();
        Self {
            schema_version: JOB_SCHEMA_VERSION,
            id: Uuid::new_v4().to_string(),
            media_id: media_id.into(),
            content_sha256: content_sha256.to_ascii_lowercase(),
            configuration_hash: configuration_hash.to_ascii_lowercase(),
            configuration: None,
            state: "queued".into(),
            stage: "Awaiting a compatible local analysis worker".into(),
            progress: 0.0,
            attempt: 1,
            queued_at: now.clone(),
            updated_at: now,
            started_at: None,
            completed_at: None,
            result_id: None,
            error: None,
        }
    }
}

fn valid_hash(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn valid_timestamp(value: &str) -> bool {
    DateTime::parse_from_rfc3339(value).is_ok()
}

pub fn validate_result(result: &AnalysisResult) -> Result<(), String> {
    if result.schema_version != RESULT_SCHEMA_VERSION {
        return Err(format!(
            "Analysis schema {} is not supported",
            result.schema_version
        ));
    }
    if result.id.trim().is_empty() || result.media_id.trim().is_empty() {
        return Err("Analysis result and media IDs are required".into());
    }
    if !valid_hash(&result.content_sha256) || !valid_hash(&result.configuration_hash) {
        return Err("Analysis content and configuration hashes must be SHA-256 values".into());
    }
    if !valid_timestamp(&result.started_at) || !valid_timestamp(&result.completed_at) {
        return Err("Analysis timestamps must be RFC 3339 values".into());
    }
    if DateTime::parse_from_rfc3339(&result.completed_at).unwrap()
        < DateTime::parse_from_rfc3339(&result.started_at).unwrap()
    {
        return Err("Analysis completion precedes its start timestamp".into());
    }
    if result.provenance.pipeline.trim().is_empty()
        || result.provenance.pipeline_version.trim().is_empty()
        || result.provenance.model_id.trim().is_empty()
        || result.provenance.model_version.trim().is_empty()
        || result.provenance.runtime.trim().is_empty()
    {
        return Err("Complete analysis model provenance is required".into());
    }
    if result.transcript.iter().any(|segment| {
        !segment.start_seconds.is_finite()
            || !segment.end_seconds.is_finite()
            || segment.start_seconds < 0.0
            || segment.end_seconds < segment.start_seconds
            || segment.text.trim().is_empty()
            || segment
                .confidence
                .is_some_and(|value| !(0.0..=1.0).contains(&value))
    }) {
        return Err("Analysis transcript contains an invalid observation".into());
    }
    if result.visual_observations.iter().any(|observation| {
        !observation.timestamp_seconds.is_finite()
            || observation.timestamp_seconds < 0.0
            || observation.kind.trim().is_empty()
            || observation.label.trim().is_empty()
            || observation
                .confidence
                .is_some_and(|value| !(0.0..=1.0).contains(&value))
    }) {
        return Err("Analysis visuals contain an invalid observation".into());
    }
    Ok(())
}

pub fn validate_job(job: &ProcessingJob) -> Result<(), String> {
    if job.schema_version != JOB_SCHEMA_VERSION {
        return Err(format!(
            "Processing job schema {} is not supported",
            job.schema_version
        ));
    }
    if job.id.trim().is_empty()
        || job.media_id.trim().is_empty()
        || !valid_hash(&job.content_sha256)
        || !valid_hash(&job.configuration_hash)
        || !valid_timestamp(&job.queued_at)
        || !valid_timestamp(&job.updated_at)
        || job.attempt == 0
        || !job.progress.is_finite()
        || !(0.0..=1.0).contains(&job.progress)
        || !matches!(
            job.state.as_str(),
            "queued" | "running" | "paused" | "interrupted" | "failed" | "cancelled" | "completed"
        )
    {
        return Err(format!(
            "Processing job {} contains invalid durable state",
            job.id
        ));
    }
    if let Some(config) = &job.configuration {
        if !config.hash()?.eq_ignore_ascii_case(&job.configuration_hash) {
            return Err("Processing settings do not match their recorded hash".into());
        }
    }
    if job.state == "completed" && job.result_id.as_deref().is_none_or(str::is_empty) {
        return Err(format!(
            "Completed processing job {} has no result evidence",
            job.id
        ));
    }
    Ok(())
}

pub fn enqueue(
    jobs: &mut Vec<ProcessingJob>,
    results: &[AnalysisResult],
    media_id: &str,
    content_sha256: &str,
    configuration: ProcessingConfiguration,
) -> Result<ProcessingJob, String> {
    if media_id.trim().is_empty() || !valid_hash(content_sha256) {
        return Err("A stable media ID and SHA-256 content hash are required".into());
    }
    let hash = configuration.hash()?;
    let mut job = ProcessingJob::new(media_id, content_sha256, &hash);
    job.configuration = Some(configuration);
    let mut matches = results.iter().filter(|result| compatible(&job, result));
    let candidate = matches.next();
    if matches.next().is_some() {
        return Err("Multiple compatible results require review".into());
    }
    if let Some(existing) = jobs.iter_mut().find(|item| {
        item.media_id == media_id
            && item.content_sha256.eq_ignore_ascii_case(content_sha256)
            && item.configuration_hash.eq_ignore_ascii_case(&hash)
            && matches!(
                item.state.as_str(),
                "queued" | "running" | "paused" | "completed"
            )
    }) {
        existing.configuration = job.configuration;
        if existing.state == "completed"
            && existing.result_id.as_deref() != candidate.map(|r| r.id.as_str())
        {
            return Err("Completed job has no matching saved result".into());
        }
        if let Some(result) =
            candidate.filter(|_| matches!(existing.state.as_str(), "queued" | "running"))
        {
            complete(existing, result, "Recovered saved result");
        }
        return Ok(existing.clone());
    }
    if let Some(result) = candidate {
        complete(&mut job, result, "Reused compatible result");
    }
    jobs.push(job.clone());
    Ok(job)
}

pub fn register_result(
    jobs: &mut [ProcessingJob],
    results: &mut Vec<AnalysisResult>,
    result: AnalysisResult,
) -> Result<AnalysisResult, String> {
    validate_result(&result)?;
    let stored = results.iter().find(|item| item.id == result.id);
    if stored.is_some_and(|previous| previous != &result) {
        return Err("Analysis result ID already exists with different evidence".into());
    }
    for job in jobs.iter_mut().filter(|job| {
        compatible(job, &result)
            && !matches!(job.state.as_str(), "cancelled" | "completed" | "paused")
            && job.result_id.as_ref().is_none_or(|id| id == &result.id)
    }) {
        complete(job, &result, "Compatible result registered");
    }
    if stored.is_none() {
        results.push(result.clone());
    }
    Ok(result)
}

pub fn cancel(jobs: &mut [ProcessingJob], id: &str) -> Result<ProcessingJob, String> {
    let job = jobs
        .iter_mut()
        .find(|job| job.id == id)
        .ok_or("Processing job was not found")?;
    if job.state == "completed" {
        return Err("A completed processing job cannot be cancelled".into());
    }
    job.state = "cancelled".into();
    job.stage = "Cancelled without changing media or results".into();
    job.updated_at = Utc::now().to_rfc3339();
    job.error = None;
    Ok(job.clone())
}

pub fn pause(jobs: &mut [ProcessingJob], id: &str) -> Result<ProcessingJob, String> {
    let job = jobs
        .iter_mut()
        .find(|job| job.id == id)
        .ok_or("Processing job was not found")?;
    if !matches!(job.state.as_str(), "queued" | "running" | "interrupted") {
        return Err("Only queued, running or interrupted processing can be paused".into());
    }
    job.state = "paused".into();
    job.stage = "Paused safely".into();
    job.updated_at = Utc::now().to_rfc3339();
    Ok(job.clone())
}

pub fn retry(jobs: &mut [ProcessingJob], id: &str) -> Result<ProcessingJob, String> {
    let job = jobs
        .iter_mut()
        .find(|job| job.id == id)
        .ok_or("Processing job was not found")?;
    if !matches!(
        job.state.as_str(),
        "paused" | "cancelled" | "failed" | "interrupted"
    ) {
        return Err("This processing job is not retryable".into());
    }
    if job.configuration.is_none() {
        return Err("Missing processing settings. Queue the recording again.".into());
    }
    job.result_id = None;
    job.state = "queued".into();
    job.stage = "Awaiting a compatible local analysis worker".into();
    job.progress = 0.0;
    job.attempt = job.attempt.saturating_add(1);
    job.updated_at = Utc::now().to_rfc3339();
    job.started_at = None;
    job.completed_at = None;
    job.error = None;
    Ok(job.clone())
}

fn compatible(job: &ProcessingJob, result: &AnalysisResult) -> bool {
    job.media_id == result.media_id
        && job
            .content_sha256
            .eq_ignore_ascii_case(&result.content_sha256)
        && job
            .configuration_hash
            .eq_ignore_ascii_case(&result.configuration_hash)
}

fn complete(job: &mut ProcessingJob, result: &AnalysisResult, stage: &str) {
    job.state = "completed".into();
    job.stage = stage.into();
    job.progress = 1.0;
    job.updated_at = Utc::now().to_rfc3339();
    job.completed_at = Some(job.updated_at.clone());
    job.result_id = Some(result.id.clone());
    job.error = None;
}

// The result store is committed first. Recover that exact evidence after a
// crash between writes, without rerunning work or cancelling a user's pause.
pub fn reconcile(jobs: &mut [ProcessingJob], results: &[AnalysisResult]) -> Result<bool, String> {
    let mut by_id = BTreeMap::new();
    let mut by_request = BTreeMap::new();
    for result in results {
        if by_id.insert(&result.id, result).is_some() {
            return Err("Duplicate analysis result identity. Review saved results.".into());
        }
        let key = (
            &result.media_id,
            result.content_sha256.to_ascii_lowercase(),
            result.configuration_hash.to_ascii_lowercase(),
        );
        by_request
            .entry(key)
            .and_modify(|candidate| *candidate = None)
            .or_insert(Some(result));
    }
    let original = ProcessingConfiguration::original_request();
    let original_hash = original.hash()?;
    let mut changed = false;
    for job in jobs {
        if job.configuration.is_none()
            && job.configuration_hash.eq_ignore_ascii_case(&original_hash)
        {
            job.configuration = Some(original.clone());
            changed = true;
        }
        if job.state == "completed" {
            if job
                .result_id
                .as_ref()
                .and_then(|id| by_id.get(id))
                .is_some_and(|result| compatible(job, result))
            {
                continue;
            }
            job.state = "interrupted".into();
            job.stage = "Saved result is missing or incompatible".into();
            job.error = Some("Review the saved result before retrying.".into());
            job.progress = 0.0;
            job.completed_at = None;
            job.updated_at = Utc::now().to_rfc3339();
            changed = true;
            continue;
        }
        if !matches!(job.state.as_str(), "running" | "queued" | "interrupted") {
            continue;
        }
        let key = (
            &job.media_id,
            job.content_sha256.to_ascii_lowercase(),
            job.configuration_hash.to_ascii_lowercase(),
        );
        let candidate = match &job.result_id {
            Some(id) => by_id
                .get(id)
                .copied()
                .filter(|result| compatible(job, result)),
            None => by_request.get(&key).copied().flatten(),
        };
        if let Some(result) = candidate {
            complete(job, result, "Recovered saved result");
            changed = true;
        } else if job.state == "running" || (job.state == "queued" && job.configuration.is_none()) {
            job.state = "interrupted".into();
            job.stage = "Interrupted before a result could be confirmed".into();
            job.updated_at = Utc::now().to_rfc3339();
            job.error = Some(
                if job.configuration.is_none() {
                    "Settings unavailable. Queue the recording again with explicit settings."
                } else {
                    "No unique matching result was found. Review before retrying."
                }
                .into(),
            );
            changed = true;
        }
    }
    Ok(changed)
}

pub fn merge_portable_extension(
    existing: Option<&serde_json::Value>,
    local_results: &[AnalysisResult],
    media_ids: &HashSet<String>,
) -> Result<Option<serde_json::Value>, String> {
    let mut merged = Vec::<AnalysisResult>::new();
    if let Some(existing) = existing {
        if existing
            .get("schemaVersion")
            .and_then(serde_json::Value::as_u64)
            != Some(RESULT_SCHEMA_VERSION as u64)
        {
            return Err("Existing portable analysis extension uses an unsupported schema".into());
        }
        merged = serde_json::from_value(
            existing
                .get("results")
                .cloned()
                .ok_or("Portable analysis extension has no results")?,
        )
        .map_err(|error| format!("Portable analysis extension is invalid: {error}"))?;
        for result in &merged {
            validate_result(result)?;
        }
    }
    for result in local_results
        .iter()
        .filter(|result| media_ids.contains(&result.media_id))
    {
        if let Some(existing) = merged.iter().find(|candidate| candidate.id == result.id) {
            if existing != result {
                return Err(format!(
                    "Analysis result {} conflicts with portable evidence",
                    result.id
                ));
            }
        } else {
            merged.push(result.clone());
        }
    }
    merged.retain(|result| media_ids.contains(&result.media_id));
    merged.sort_by(|left, right| left.id.cmp(&right.id));
    Ok((!merged.is_empty())
        .then(|| serde_json::json!({ "schemaVersion": RESULT_SCHEMA_VERSION, "results": merged })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn result(id: &str) -> AnalysisResult {
        AnalysisResult {
            schema_version: 1,
            id: id.into(),
            media_id: "media-a".into(),
            content_sha256: "a".repeat(64),
            configuration_hash: ProcessingConfiguration::original_request().hash().unwrap(),
            started_at: "2026-01-01T00:00:00Z".into(),
            completed_at: "2026-01-01T00:00:01Z".into(),
            provenance: ModelProvenance {
                pipeline: "synthetic-test".into(),
                pipeline_version: "1".into(),
                model_id: "fixture".into(),
                model_version: "1".into(),
                runtime: "none".into(),
                configuration: BTreeMap::new(),
            },
            summary: "Synthetic result".into(),
            transcript: vec![TranscriptObservation {
                start_seconds: 1.0,
                end_seconds: 2.0,
                text: "Synthetic transcript".into(),
                speaker: None,
                confidence: Some(1.0),
            }],
            visual_observations: vec![VisualObservation {
                timestamp_seconds: 3.0,
                kind: "fixture".into(),
                label: "Synthetic frame".into(),
                confidence: Some(1.0),
                detail: String::new(),
            }],
            extensions: BTreeMap::new(),
        }
    }

    #[test]
    fn schema_requires_identity_timestamps_observations_and_provenance() {
        assert!(validate_result(&result("result-a")).is_ok());
        let mut invalid = result("result-b");
        invalid.transcript[0].end_seconds = -1.0;
        assert!(validate_result(&invalid).is_err());
        invalid = result("result-c");
        invalid.provenance.model_id.clear();
        assert!(validate_result(&invalid).is_err());
        invalid = result("result-d");
        invalid.completed_at = "2025-12-31T23:59:59Z".into();
        assert!(validate_result(&invalid).is_err());
    }

    #[test]
    fn durable_job_validation_rejects_unsupported_or_impossible_state() {
        let mut jobs = vec![];
        let mut job = enqueue(
            &mut jobs,
            &[],
            "media-a",
            &"a".repeat(64),
            ProcessingConfiguration::original_request(),
        )
        .unwrap();
        assert!(validate_job(&job).is_ok());
        job.schema_version = 99;
        assert!(validate_job(&job).is_err());
        job.schema_version = 1;
        job.progress = 2.0;
        assert!(validate_job(&job).is_err());
    }

    #[test]
    fn content_and_configuration_reuse_avoids_duplicate_processing() {
        let stored = result("result-a");
        let mut jobs = vec![];
        let job = enqueue(
            &mut jobs,
            &[stored.clone()],
            "media-a",
            &"a".repeat(64),
            ProcessingConfiguration::original_request(),
        )
        .unwrap();
        assert_eq!(job.state, "completed");
        assert_eq!(job.result_id.as_deref(), Some("result-a"));
        assert_eq!(
            enqueue(
                &mut jobs,
                &[stored],
                "media-a",
                &"a".repeat(64),
                ProcessingConfiguration::original_request()
            )
            .unwrap()
            .id,
            job.id
        );
    }

    #[test]
    fn cancellation_pause_recovery_and_retry_are_durable_states() {
        let mut jobs = vec![];
        let first = enqueue(
            &mut jobs,
            &[],
            "media-a",
            &"a".repeat(64),
            ProcessingConfiguration::original_request(),
        )
        .unwrap();
        assert_eq!(pause(&mut jobs, &first.id).unwrap().state, "paused");
        assert_eq!(retry(&mut jobs, &first.id).unwrap().state, "queued");
        jobs[0].state = "running".into();
        assert!(reconcile(&mut jobs, &[]).unwrap());
        assert_eq!(jobs[0].state, "interrupted");
        assert_eq!(retry(&mut jobs, &first.id).unwrap().attempt, 3);
        assert_eq!(cancel(&mut jobs, &first.id).unwrap().state, "cancelled");
    }

    #[test]
    fn result_registration_is_idempotent_and_completes_matching_work() {
        let mut jobs = vec![];
        enqueue(
            &mut jobs,
            &[],
            "media-a",
            &"a".repeat(64),
            ProcessingConfiguration::original_request(),
        )
        .unwrap();
        let mut results = vec![];
        register_result(&mut jobs, &mut results, result("result-a")).unwrap();
        assert_eq!(jobs[0].state, "completed");
        register_result(&mut jobs, &mut results, result("result-a")).unwrap();
        assert_eq!(results.len(), 1);
        let mut conflict = result("result-a");
        conflict.summary = "different".into();
        assert!(register_result(&mut jobs, &mut results, conflict).is_err());
    }

    #[test]
    fn request_round_trip_preserves_legacy_digest_and_rejects_tampering() {
        use sha2::{Digest, Sha256};
        let request = ProcessingConfiguration::original_request();
        let previous = serde_json::json!({"schemaVersion":1,"transcript":true,"visualObservations":true,"execution":"local-only"});
        assert_eq!(
            request.hash().unwrap(),
            format!(
                "{:x}",
                Sha256::digest(serde_json::to_vec(&previous).unwrap())
            )
        );
        let mut jobs = vec![];
        let queued = enqueue(&mut jobs, &[], "media-a", &"a".repeat(64), request.clone()).unwrap();
        let mut json = serde_json::to_value(&queued).unwrap();
        let restored: ProcessingJob = serde_json::from_value(json.clone()).unwrap();
        validate_job(&restored).unwrap();
        assert_eq!(restored.configuration, Some(request));
        json["configuration"]["transcript"] = false.into();
        assert!(validate_job(&serde_json::from_value(json.clone()).unwrap()).is_err());
        json["configuration"]["path"] = "private".into();
        assert!(serde_json::from_value::<ProcessingJob>(json).is_err());
        let mut bad = ProcessingConfiguration::original_request();
        bad.execution = "remote".into();
        assert!(bad.hash().is_err());
        bad.execution = "local-only".into();
        bad.transcript = false;
        bad.visual_observations = false;
        assert!(bad.hash().is_err());
    }

    #[test]
    fn legacy_jobs_only_recover_exact_settings_and_never_guess() {
        let mut jobs = vec![];
        enqueue(
            &mut jobs,
            &[],
            "media-a",
            &"a".repeat(64),
            ProcessingConfiguration::original_request(),
        )
        .unwrap();
        jobs[0].configuration = None;
        let mut unknown = ProcessingJob::new("media-b", &"a".repeat(64), &"b".repeat(64));
        let id = unknown.id.clone();
        unknown.attempt = 4;
        jobs.push(unknown);
        assert!(reconcile(&mut jobs, &[]).unwrap());
        assert!(jobs[0].configuration.is_some());
        assert_eq!(jobs[1].state, "interrupted");
        assert!(retry(&mut jobs, &id).is_err());
        assert_eq!(jobs[1].attempt, 4);
        assert!(!reconcile(&mut jobs, &[]).unwrap());
    }

    #[test]
    fn restart_links_durable_results_after_partial_commit_once() {
        let mut jobs = vec![];
        let queued = enqueue(
            &mut jobs,
            &[],
            "media-a",
            &"a".repeat(64),
            ProcessingConfiguration::original_request(),
        )
        .unwrap();
        let mut results = vec![];
        register_result(&mut jobs, &mut results, result("stored")).unwrap();
        // Only the result write reached disk.
        for state in ["queued", "running", "interrupted", "paused", "cancelled"] {
            let mut copy = vec![queued.clone()];
            copy[0].state = state.into();
            let preserved = matches!(state, "paused" | "cancelled");
            assert_eq!(reconcile(&mut copy, &results).unwrap(), !preserved);
            if preserved {
                assert_eq!(copy[0].state, state);
            } else {
                assert_eq!(copy[0].state, "completed");
                assert_eq!(copy[0].result_id.as_deref(), Some("stored"));
                assert_eq!(copy[0].attempt, 1);
            }
            assert!(!reconcile(&mut copy, &results).unwrap());
        }
        let mut copy = vec![queued.clone()];
        register_result(&mut copy, &mut results, result("stored")).unwrap();
        assert_eq!(copy[0].state, "completed");
        assert_eq!(results.len(), 1);
        assert!(reconcile(&mut copy, &[]).unwrap());
        assert_eq!(copy[0].state, "interrupted");
        assert!(!reconcile(&mut copy, &[result("different-id")]).unwrap());
        assert!(reconcile(&mut copy, &results).unwrap());
        assert_eq!(copy[0].state, "completed");
    }

    #[test]
    fn recovery_rejects_wrong_content_settings_and_ambiguous_results() {
        let mut jobs = vec![];
        enqueue(
            &mut jobs,
            &[],
            "media-a",
            &"a".repeat(64),
            ProcessingConfiguration::original_request(),
        )
        .unwrap();
        jobs[0].state = "running".into();
        let mut content = result("content");
        content.content_sha256 = "c".repeat(64);
        let mut config = result("other");
        config.configuration_hash = "f".repeat(64);
        assert!(reconcile(&mut jobs, &[content, config]).unwrap());
        assert_eq!(jobs[0].state, "interrupted");
        assert!(!reconcile(&mut jobs, &[result("one"), result("two")]).unwrap());
        assert!(reconcile(&mut jobs, &[result("one"), result("one")]).is_err());
        assert!(jobs[0].result_id.is_none());
    }

    #[test]
    fn portable_extension_contains_only_relevant_results() {
        let mut other = result("result-b");
        other.media_id = "media-b".into();
        let value = merge_portable_extension(
            None,
            &[result("result-a"), other],
            &HashSet::from(["media-a".into()]),
        )
        .unwrap()
        .unwrap();
        assert_eq!(value["results"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn portable_extension_merge_preserves_compatible_results_and_rejects_conflicts() {
        let ids = HashSet::from(["media-a".into()]);
        let existing = merge_portable_extension(None, &[result("result-a")], &ids)
            .unwrap()
            .unwrap();
        let merged = merge_portable_extension(Some(&existing), &[result("result-b")], &ids)
            .unwrap()
            .unwrap();
        assert_eq!(merged["results"].as_array().unwrap().len(), 2);
        let mut conflict = result("result-a");
        conflict.summary = "conflicting".into();
        assert!(merge_portable_extension(Some(&existing), &[conflict], &ids).is_err());
    }

    #[test]
    fn worker_admission_uses_the_paused_background_lane() {
        let governor = Arc::new(resource_governor::VolumeGovernor::default());
        governor.configure(resource_governor::Profile::Balanced, false, true, false);
        let worker_governor = governor.clone();
        let worker = std::thread::spawn(move || {
            with_resource_admission(&worker_governor, "master".into(), || false, || Ok(()))
        });
        while governor.snapshot().queued_workers == 0 {
            std::thread::yield_now();
        }
        assert_eq!(
            governor.snapshot().waiting[0].priority,
            resource_governor::PRIORITY_MAINTENANCE
        );
        governor.shutdown();
        assert!(worker.join().unwrap().is_err());
    }
}
