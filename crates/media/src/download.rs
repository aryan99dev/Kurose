use crate::error::MediaError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DownloadState {
    Queued,
    Running,
    Paused,
    Completed,
    Failed { reason: String, retryable: bool },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResumeDecision {
    Continue,
    Restart,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadTask {
    pub id: u64,
    pub url: String,
    pub etag: Option<String>,
    pub expected_size: Option<u64>,
    pub downloaded: u64,
    pub state: DownloadState,
    pub attempts: u32,
}

impl DownloadTask {
    pub fn fraction(&self) -> Option<f32> {
        self.expected_size
            .filter(|size| *size > 0)
            .map(|size| (self.downloaded as f32 / size as f32).clamp(0.0, 1.0))
    }

    /// Validate a resume against the server's current ETag before appending bytes.
    pub fn validate_resume(&self, server_etag: Option<&str>) -> ResumeDecision {
        if self.downloaded == 0 {
            return ResumeDecision::Restart;
        }
        match (self.etag.as_deref(), server_etag) {
            (Some(local), Some(server)) if local == server => ResumeDecision::Continue,
            (Some(_), None) | (None, Some(_)) => ResumeDecision::Restart,
            (Some(_), Some(_)) => ResumeDecision::Restart,
            (None, None) => ResumeDecision::Continue,
        }
    }
}

#[derive(Debug, Clone)]
pub struct DownloadQueue {
    max_concurrent: u32,
    max_attempts: u32,
    tasks: Vec<DownloadTask>,
    next_id: u64,
}

impl DownloadQueue {
    pub fn new(max_concurrent: u32) -> Self {
        Self {
            max_concurrent: max_concurrent.max(1),
            max_attempts: 3,
            tasks: Vec::new(),
            next_id: 1,
        }
    }

    pub fn with_max_attempts(mut self, attempts: u32) -> Self {
        self.max_attempts = attempts.max(1);
        self
    }

    pub fn max_concurrent(&self) -> u32 {
        self.max_concurrent
    }

    pub fn enqueue(
        &mut self,
        url: impl Into<String>,
        etag: Option<String>,
        expected_size: Option<u64>,
    ) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        self.tasks.push(DownloadTask {
            id,
            url: url.into(),
            etag,
            expected_size,
            downloaded: 0,
            state: DownloadState::Queued,
            attempts: 0,
        });
        id
    }

    pub fn task(&self, id: u64) -> Option<&DownloadTask> {
        self.tasks.iter().find(|t| t.id == id)
    }

    pub fn tasks(&self) -> &[DownloadTask] {
        &self.tasks
    }

    pub fn active_count(&self) -> u32 {
        self.tasks
            .iter()
            .filter(|t| t.state == DownloadState::Running)
            .count() as u32
    }

    /// Start the next queued task if capacity allows.
    pub fn start_next(&mut self) -> Option<u64> {
        if self.active_count() >= self.max_concurrent {
            return None;
        }
        let task = self
            .tasks
            .iter_mut()
            .find(|t| t.state == DownloadState::Queued)?;
        task.state = DownloadState::Running;
        Some(task.id)
    }

    pub fn advance(&mut self, id: u64, bytes: u64) -> Result<(), MediaError> {
        let task = self
            .tasks
            .iter_mut()
            .find(|t| t.id == id)
            .ok_or(MediaError::UnknownDownload(id))?;
        if task.state != DownloadState::Running {
            return Ok(());
        }
        task.downloaded = task.downloaded.saturating_add(bytes);
        if let Some(size) = task.expected_size {
            task.downloaded = task.downloaded.min(size);
        }
        Ok(())
    }

    pub fn complete(&mut self, id: u64) -> Result<(), MediaError> {
        let task = self
            .tasks
            .iter_mut()
            .find(|t| t.id == id)
            .ok_or(MediaError::UnknownDownload(id))?;
        if let (Some(expected), actual) = (task.expected_size, task.downloaded) {
            if expected != actual {
                task.state = DownloadState::Failed {
                    reason: format!("size mismatch: expected {expected}, got {actual}"),
                    retryable: true,
                };
                return Ok(());
            }
        }
        task.state = DownloadState::Completed;
        Ok(())
    }

    /// Fail a task. Retryable failures re-queue with exponential backoff signalled to
    /// the caller; attempts are bounded.
    pub fn fail(
        &mut self,
        id: u64,
        reason: impl Into<String>,
        retryable: bool,
    ) -> Result<bool, MediaError> {
        let max_attempts = self.max_attempts;
        let task = self
            .tasks
            .iter_mut()
            .find(|t| t.id == id)
            .ok_or(MediaError::UnknownDownload(id))?;
        let reason = reason.into();
        if retryable && task.attempts + 1 < max_attempts {
            task.attempts += 1;
            task.state = DownloadState::Queued;
            Ok(true)
        } else {
            task.state = DownloadState::Failed { reason, retryable };
            Ok(false)
        }
    }

    pub fn pause(&mut self, id: u64) -> Result<(), MediaError> {
        let task = self
            .tasks
            .iter_mut()
            .find(|t| t.id == id)
            .ok_or(MediaError::UnknownDownload(id))?;
        if matches!(task.state, DownloadState::Queued | DownloadState::Running) {
            task.state = DownloadState::Paused;
        }
        Ok(())
    }

    pub fn resume(&mut self, id: u64) -> Result<(), MediaError> {
        let task = self
            .tasks
            .iter_mut()
            .find(|t| t.id == id)
            .ok_or(MediaError::UnknownDownload(id))?;
        if task.state == DownloadState::Paused {
            task.state = DownloadState::Queued;
        }
        Ok(())
    }

    /// Apply a resume decision, clearing partial data when a restart is required.
    pub fn apply_resume(&mut self, id: u64, decision: ResumeDecision) -> Result<(), MediaError> {
        let task = self
            .tasks
            .iter_mut()
            .find(|t| t.id == id)
            .ok_or(MediaError::UnknownDownload(id))?;
        if decision == ResumeDecision::Restart {
            task.downloaded = 0;
            task.etag = None;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn concurrency_is_bounded() {
        let mut q = DownloadQueue::new(2);
        let a = q.enqueue("https://cdn.test/a", None, Some(100));
        let b = q.enqueue("https://cdn.test/b", None, Some(100));
        let _c = q.enqueue("https://cdn.test/c", None, Some(100));
        assert_eq!(q.start_next(), Some(a));
        assert_eq!(q.start_next(), Some(b));
        assert_eq!(q.start_next(), None);
        assert_eq!(q.active_count(), 2);
    }

    #[test]
    fn retries_are_bounded() {
        let mut q = DownloadQueue::new(1).with_max_attempts(2);
        let id = q.enqueue("https://cdn.test/a", None, None);
        q.start_next();
        assert!(q.fail(id, "timeout", true).unwrap());
        assert_eq!(q.task(id).unwrap().state, DownloadState::Queued);
        q.start_next();
        assert!(!q.fail(id, "timeout", true).unwrap());
        assert!(matches!(
            q.task(id).unwrap().state,
            DownloadState::Failed {
                retryable: true,
                ..
            }
        ));
    }

    #[test]
    fn etag_mismatch_restarts_cleanly() {
        let mut q = DownloadQueue::new(1);
        let id = q.enqueue("https://cdn.test/a", Some("v1".into()), Some(1000));
        q.start_next();
        q.advance(id, 400).unwrap();
        assert_eq!(q.task(id).unwrap().fraction(), Some(0.4));

        let decision = q.task(id).unwrap().validate_resume(Some("v2"));
        assert_eq!(decision, ResumeDecision::Restart);
        q.apply_resume(id, decision).unwrap();
        assert_eq!(q.task(id).unwrap().downloaded, 0);

        let same = q.task(id).unwrap().validate_resume(Some("v2"));
        assert_eq!(same, ResumeDecision::Restart); // no etag stored after restart
    }

    #[test]
    fn matching_etag_continues() {
        let task = DownloadTask {
            id: 1,
            url: "u".into(),
            etag: Some("v1".into()),
            expected_size: Some(100),
            downloaded: 40,
            state: DownloadState::Running,
            attempts: 0,
        };
        assert_eq!(task.validate_resume(Some("v1")), ResumeDecision::Continue);
        assert_eq!(task.validate_resume(None), ResumeDecision::Restart);
    }

    #[test]
    fn size_mismatch_fails_completion() {
        let mut q = DownloadQueue::new(1);
        let id = q.enqueue("u", None, Some(100));
        q.start_next();
        q.advance(id, 40).unwrap();
        q.complete(id).unwrap();
        assert!(matches!(
            q.task(id).unwrap().state,
            DownloadState::Failed {
                retryable: true,
                ..
            }
        ));
    }

    #[test]
    fn pause_and_resume_cycle() {
        let mut q = DownloadQueue::new(1);
        let id = q.enqueue("u", None, None);
        q.start_next();
        q.pause(id).unwrap();
        assert_eq!(q.task(id).unwrap().state, DownloadState::Paused);
        assert_eq!(q.active_count(), 0);
        q.resume(id).unwrap();
        assert_eq!(q.start_next(), Some(id));
    }

    #[test]
    fn unknown_id_is_an_error() {
        let mut q = DownloadQueue::new(1);
        assert!(matches!(
            q.advance(99, 1),
            Err(MediaError::UnknownDownload(99))
        ));
    }
}
