use crate::error::MediaError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlaybackState {
    Idle,
    Loading,
    Buffering,
    Playing,
    Paused,
    Ended,
    Failed(String),
}

impl PlaybackState {
    pub fn label(&self) -> &'static str {
        match self {
            PlaybackState::Idle => "idle",
            PlaybackState::Loading => "loading",
            PlaybackState::Buffering => "buffering",
            PlaybackState::Playing => "playing",
            PlaybackState::Paused => "paused",
            PlaybackState::Ended => "ended",
            PlaybackState::Failed(_) => "failed",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlaybackEvent {
    Load,
    Ready,
    BufferStart,
    BufferEnd,
    Play,
    Pause,
    Ended,
    Failure(String),
    Stop,
}

impl PlaybackEvent {
    fn label(&self) -> &'static str {
        match self {
            PlaybackEvent::Load => "load",
            PlaybackEvent::Ready => "ready",
            PlaybackEvent::BufferStart => "buffer-start",
            PlaybackEvent::BufferEnd => "buffer-end",
            PlaybackEvent::Play => "play",
            PlaybackEvent::Pause => "pause",
            PlaybackEvent::Ended => "ended",
            PlaybackEvent::Failure(_) => "failure",
            PlaybackEvent::Stop => "stop",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Player {
    state: PlaybackState,
    position: f64,
    duration: f64,
    speed: f32,
    volume: f32,
    /// State to return to after buffering.
    resume_after_buffer: Option<PlaybackState>,
}

impl Default for Player {
    fn default() -> Self {
        Self {
            state: PlaybackState::Idle,
            position: 0.0,
            duration: 0.0,
            speed: 1.0,
            volume: 1.0,
            resume_after_buffer: None,
        }
    }
}

impl Player {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn state(&self) -> &PlaybackState {
        &self.state
    }

    pub fn position(&self) -> f64 {
        self.position
    }

    pub fn duration(&self) -> f64 {
        self.duration
    }

    pub fn speed(&self) -> f32 {
        self.speed
    }

    pub fn volume(&self) -> f32 {
        self.volume
    }

    pub fn apply(&mut self, event: PlaybackEvent) -> Result<(), MediaError> {
        use PlaybackEvent as E;
        use PlaybackState as S;

        let next: Option<PlaybackState> = match (&self.state, &event) {
            (_, E::Stop) => Some(S::Idle),
            (_, E::Failure(reason)) => Some(S::Failed(reason.clone())),
            (S::Idle | S::Ended | S::Failed(_), E::Load) => Some(S::Loading),
            (S::Loading, E::Ready) => Some(S::Paused),
            (S::Playing | S::Paused, E::BufferStart) => {
                self.resume_after_buffer = Some(self.state.clone());
                Some(S::Buffering)
            }
            (S::Buffering, E::BufferEnd) => {
                Some(self.resume_after_buffer.take().unwrap_or(S::Paused))
            }
            (_, E::BufferStart) => Some(S::Buffering),
            (S::Paused | S::Buffering, E::Play) => Some(S::Playing),
            (S::Playing | S::Buffering, E::Pause) => Some(S::Paused),
            (S::Playing, E::Ended) => Some(S::Ended),
            _ => None,
        };

        match next {
            Some(next) => {
                if next == PlaybackState::Idle {
                    self.position = 0.0;
                    self.duration = 0.0;
                    self.resume_after_buffer = None;
                }
                self.state = next;
                Ok(())
            }
            None => Err(MediaError::InvalidTransition {
                from: self.state.label(),
                event: event.label(),
            }),
        }
    }

    pub fn set_duration(&mut self, duration: f64) {
        self.duration = duration.max(0.0);
    }

    pub fn set_speed(&mut self, speed: f32) -> Result<(), MediaError> {
        if !(0.25..=3.0).contains(&speed) || speed.is_nan() {
            return Err(MediaError::SpeedOutOfRange(speed));
        }
        self.speed = speed;
        Ok(())
    }

    pub fn set_volume(&mut self, volume: f32) {
        self.volume = volume.clamp(0.0, 1.0);
    }

    pub fn seek(&mut self, position: f64) -> Result<(), MediaError> {
        if position < 0.0 || (self.duration > 0.0 && position > self.duration + 0.5) {
            return Err(MediaError::SeekOutOfRange {
                position,
                duration: self.duration,
            });
        }
        self.position = position.clamp(0.0, self.duration.max(position));
        Ok(())
    }

    /// Advance playback. Returns true when the media just ended.
    pub fn tick(&mut self, dt_seconds: f64) -> bool {
        if self.state != PlaybackState::Playing {
            return false;
        }
        self.position += dt_seconds.max(0.0) * self.speed as f64;
        if self.duration > 0.0 && self.position >= self.duration {
            self.position = self.duration;
            self.state = PlaybackState::Ended;
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ready_player() -> Player {
        let mut p = Player::new();
        p.apply(PlaybackEvent::Load).unwrap();
        p.apply(PlaybackEvent::Ready).unwrap();
        p.set_duration(1440.0);
        p
    }

    #[test]
    fn happy_path() {
        let mut p = ready_player();
        assert_eq!(p.state(), &PlaybackState::Paused);
        p.apply(PlaybackEvent::Play).unwrap();
        assert_eq!(p.state(), &PlaybackState::Playing);
        p.apply(PlaybackEvent::Pause).unwrap();
        assert_eq!(p.state(), &PlaybackState::Paused);
    }

    #[test]
    fn buffering_returns_to_previous_state() {
        let mut p = ready_player();
        p.apply(PlaybackEvent::Play).unwrap();
        p.apply(PlaybackEvent::BufferStart).unwrap();
        assert_eq!(p.state(), &PlaybackState::Buffering);
        p.apply(PlaybackEvent::BufferEnd).unwrap();
        assert_eq!(p.state(), &PlaybackState::Playing);

        p.apply(PlaybackEvent::Pause).unwrap();
        p.apply(PlaybackEvent::BufferStart).unwrap();
        p.apply(PlaybackEvent::BufferEnd).unwrap();
        assert_eq!(p.state(), &PlaybackState::Paused);
    }

    #[test]
    fn invalid_transition_is_rejected_without_mutation() {
        let mut p = Player::new();
        let err = p.apply(PlaybackEvent::Play).unwrap_err();
        assert!(matches!(err, MediaError::InvalidTransition { .. }));
        assert_eq!(p.state(), &PlaybackState::Idle);
    }

    #[test]
    fn failure_is_terminal_and_recoverable_by_load() {
        let mut p = ready_player();
        p.apply(PlaybackEvent::Failure("decoder".into())).unwrap();
        assert_eq!(p.state(), &PlaybackState::Failed("decoder".into()));
        p.apply(PlaybackEvent::Load).unwrap();
        assert_eq!(p.state(), &PlaybackState::Loading);
    }

    #[test]
    fn tick_ends_media() {
        let mut p = ready_player();
        p.apply(PlaybackEvent::Play).unwrap();
        assert!(p.tick(1439.0) == false);
        assert!(p.tick(2.0));
        assert_eq!(p.state(), &PlaybackState::Ended);
        assert_eq!(p.position(), 1440.0);
    }

    #[test]
    fn speed_and_seek_are_validated() {
        let mut p = ready_player();
        assert!(p.set_speed(0.1).is_err());
        assert!(p.set_speed(3.1).is_err());
        p.set_speed(2.0).unwrap();
        assert_eq!(p.speed(), 2.0);
        assert!(p.seek(2000.0).is_err());
        p.seek(100.0).unwrap();
        assert_eq!(p.position(), 100.0);
    }

    #[test]
    fn stop_resets_position() {
        let mut p = ready_player();
        p.seek(500.0).unwrap();
        p.apply(PlaybackEvent::Stop).unwrap();
        assert_eq!(p.state(), &PlaybackState::Idle);
        assert_eq!(p.position(), 0.0);
        assert_eq!(p.duration(), 0.0);
    }
}
