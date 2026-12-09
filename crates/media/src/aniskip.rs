use crate::error::MediaError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkipKind {
    Opening,
    Ending,
    Mixed,
}

impl SkipKind {
    /// AniSkip's skipType values are `op`, `ed`, `mixed-op`, `mixed-ed`, `recap`.
    pub fn from_skip_type(value: &str) -> Option<Self> {
        match value {
            "op" | "mixed-op" => Some(SkipKind::Opening),
            "ed" | "mixed-ed" => Some(SkipKind::Ending),
            "mixed" => Some(SkipKind::Mixed),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            SkipKind::Opening => "OP",
            SkipKind::Ending => "ED",
            SkipKind::Mixed => "Mixed",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SkipSegment {
    pub start_time: f64,
    pub end_time: f64,
    pub kind: SkipKind,
}

impl SkipSegment {
    pub fn new(start_time: f64, end_time: f64, kind: SkipKind) -> Result<Self, MediaError> {
        if !start_time.is_finite() || !end_time.is_finite() || end_time <= start_time {
            return Err(MediaError::InvalidSkipSegment {
                start: start_time,
                end: end_time,
            });
        }
        Ok(Self {
            start_time,
            end_time,
            kind,
        })
    }

    pub fn contains(&self, time: f64) -> bool {
        time >= self.start_time && time < self.end_time
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SkipHint {
    pub segment: SkipSegment,
    /// Where "Skip" should seek to (segment end).
    pub skip_to: f64,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct AniSkipSchedule {
    segments: Vec<SkipSegment>,
}

impl AniSkipSchedule {
    pub fn new(mut segments: Vec<SkipSegment>) -> Self {
        segments.sort_by(|a, b| a.start_time.total_cmp(&b.start_time));
        Self { segments }
    }

    pub fn is_empty(&self) -> bool {
        self.segments.is_empty()
    }

    pub fn segments(&self) -> &[SkipSegment] {
        &self.segments
    }

    /// The first segment containing `time`. A segment that has been skipped must be
    /// remembered by the caller so the pill does not reappear after the seek.
    pub fn active_at(&self, time: f64) -> Option<&SkipSegment> {
        self.segments.iter().find(|s| s.contains(time))
    }

    pub fn hint_at(&self, time: f64) -> Option<SkipHint> {
        self.active_at(time).map(|segment| SkipHint {
            segment: *segment,
            skip_to: segment.end_time,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn schedule() -> AniSkipSchedule {
        AniSkipSchedule::new(vec![
            SkipSegment::new(90.0, 180.0, SkipKind::Opening).unwrap(),
            SkipSegment::new(1300.0, 1390.0, SkipKind::Ending).unwrap(),
        ])
    }

    #[test]
    fn segments_are_sorted() {
        let s = schedule();
        assert!(s.segments()[0].start_time < s.segments()[1].start_time);
    }

    #[test]
    fn boundaries_are_half_open() {
        let s = schedule();
        assert!(s.active_at(90.0).is_some());
        assert!(s.active_at(179.999).is_some());
        assert!(s.active_at(180.0).is_none());
        assert!(s.active_at(89.9).is_none());
    }

    #[test]
    fn hint_targets_segment_end() {
        let s = schedule();
        let hint = s.hint_at(100.0).unwrap();
        assert_eq!(hint.skip_to, 180.0);
        assert_eq!(hint.segment.kind, SkipKind::Opening);
    }

    #[test]
    fn invalid_segments_rejected() {
        assert!(SkipSegment::new(10.0, 10.0, SkipKind::Opening).is_err());
        assert!(SkipSegment::new(10.0, 5.0, SkipKind::Ending).is_err());
        assert!(SkipSegment::new(f64::NAN, 5.0, SkipKind::Ending).is_err());
    }

    #[test]
    fn skip_types_map() {
        assert_eq!(SkipKind::from_skip_type("op"), Some(SkipKind::Opening));
        assert_eq!(SkipKind::from_skip_type("mixed-ed"), Some(SkipKind::Ending));
        assert_eq!(SkipKind::from_skip_type("recap"), None);
    }
}

/// AniSkip's public API client. Only the community skip-time database is contacted;
/// no content is fetched here.
#[derive(Debug, Clone)]
pub struct AniSkipClient {
    client: reqwest::blocking::Client,
}

#[derive(Debug, serde::Deserialize)]
struct AniSkipResponse {
    #[serde(default)]
    found: bool,
    #[serde(default)]
    results: Vec<AniSkipResult>,
}

#[derive(Debug, serde::Deserialize)]
struct AniSkipResult {
    #[serde(rename = "skipType")]
    skip_type: String,
    interval: AniSkipInterval,
}

#[derive(Debug, serde::Deserialize)]
struct AniSkipInterval {
    #[serde(rename = "startTime")]
    start_time: f64,
    #[serde(rename = "endTime")]
    end_time: f64,
}

impl AniSkipClient {
    pub fn new() -> Result<Self, MediaError> {
        let client = reqwest::blocking::Client::builder()
            .user_agent(crate::http::BROWSER_USER_AGENT)
            .timeout(std::time::Duration::from_secs(10))
            .build()
            .map_err(|e| MediaError::Http(e.to_string()))?;
        Ok(Self { client })
    }

    pub fn url(mal_id: u32, episode: u32, episode_length: f64) -> String {
        format!(
            "https://api.aniskip.com/v2/skip-times/{mal_id}/{episode}?types[]=op&types[]=ed&episodeLength={episode_length:.0}"
        )
    }

    pub fn fetch(
        &self,
        mal_id: u32,
        episode: u32,
        episode_length_seconds: f64,
    ) -> Result<AniSkipSchedule, MediaError> {
        let url = Self::url(mal_id, episode, episode_length_seconds);
        let response = self
            .client
            .get(&url)
            .send()
            .map_err(|e| MediaError::Http(e.to_string()))?;
        if !response.status().is_success() {
            return Err(MediaError::Http(format!(
                "AniSkip returned HTTP {}",
                response.status().as_u16()
            )));
        }
        let parsed: AniSkipResponse = response
            .json()
            .map_err(|e| MediaError::Http(e.to_string()))?;
        if !parsed.found {
            return Ok(AniSkipSchedule::default());
        }
        let mut segments = Vec::new();
        for result in parsed.results {
            let Some(kind) = SkipKind::from_skip_type(&result.skip_type) else {
                continue;
            };
            if let Ok(segment) = SkipSegment::new(
                result.interval.start_time,
                result.interval.end_time,
                kind,
            ) {
                segments.push(segment);
            }
        }
        Ok(AniSkipSchedule::new(segments))
    }
}

#[cfg(test)]
mod client_tests {
    use super::*;

    #[test]
    fn url_is_well_formed() {
        let url = AniSkipClient::url(52991, 3, 1440.4);
        assert!(url.starts_with("https://api.aniskip.com/v2/skip-times/52991/3?"));
        assert!(url.contains("types[]=op"));
        assert!(url.contains("types[]=ed"));
        assert!(url.contains("episodeLength=1440"));
    }

    #[test]
    fn client_constructs() {
        assert!(AniSkipClient::new().is_ok());
    }
}
