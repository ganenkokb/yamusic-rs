//! macOS Now Playing and remote commands. Both entry points run on the Slint thread.

use super::MediaEvent;
use block2::RcBlock;
use objc2::{rc::Retained, runtime::AnyObject};
use objc2_foundation::{NSDictionary, NSNumber, NSString};
use objc2_media_player::{
    MPMediaItemPropertyArtist, MPMediaItemPropertyPlaybackDuration, MPMediaItemPropertyTitle, MPNowPlayingInfoCenter,
    MPNowPlayingInfoPropertyElapsedPlaybackTime, MPNowPlayingInfoPropertyPlaybackRate, MPNowPlayingPlaybackState,
    MPRemoteCommand, MPRemoteCommandCenter, MPRemoteCommandEvent, MPRemoteCommandHandlerStatus,
};
use std::cell::{OnceCell, RefCell};
use std::ptr::NonNull;
use std::sync::Arc;
use std::time::Instant;
use yamusic_core::player::Shared;

thread_local! {
    static SESSION: OnceCell<Session> = const { OnceCell::new() };
}

struct Session {
    commands: Vec<(Retained<MPRemoteCommand>, Retained<AnyObject>)>,
    last: RefCell<Option<Snapshot>>,
}

impl Drop for Session {
    fn drop(&mut self) {
        for (command, target) in &self.commands {
            // Each token belongs to this command's block registration.
            unsafe { command.removeTarget(Some(target)) };
        }
    }
}

pub fn install(on_event: impl Fn(MediaEvent) + Send + Sync + 'static) {
    SESSION.with(|session| {
        session.get_or_init(|| {
            let on_event = Arc::new(on_event);
            // MediaPlayer copies the blocks and may call them off the main thread.
            // The shared handler queues each event on the Slint event loop.
            unsafe {
                let center = MPRemoteCommandCenter::sharedCommandCenter();
                let mut commands = Vec::new();
                let mut bind = |command: Retained<MPRemoteCommand>, event: fn() -> MediaEvent| {
                    let send = on_event.clone();
                    let handler = RcBlock::new(move |_: NonNull<MPRemoteCommandEvent>| {
                        send(event());
                        MPRemoteCommandHandlerStatus::Success
                    });
                    command.setEnabled(false);
                    let target = command.addTargetWithHandler(&handler);
                    commands.push((command, target));
                };
                bind(center.playCommand(), || MediaEvent::Play);
                bind(center.pauseCommand(), || MediaEvent::Pause);
                bind(center.togglePlayPauseCommand(), || MediaEvent::PlayPause);
                bind(center.nextTrackCommand(), || MediaEvent::Next);
                bind(center.previousTrackCommand(), || MediaEvent::Prev);
                Session { commands, last: RefCell::default() }
            }
        });
    });
}

struct Snapshot {
    id: String,
    playing: bool,
    position: f32,
    duration: f32,
    at: Instant,
}

impl Snapshot {
    fn current(&self, id: &str, playing: bool, position: f32, duration: f32, now: Instant) -> bool {
        // macOS advances elapsed time at the supplied rate. Only correct seeks or drift.
        let elapsed = if self.playing { now.duration_since(self.at).as_secs_f32() } else { 0.0 };
        self.id == id && self.playing == playing && self.duration == duration && (position - self.position - elapsed).abs() < 1.0
    }
}

pub fn update(state: &Shared) {
    SESSION.with(|slot| {
        let Some(session) = slot.get() else { return };
        let mut last = session.last.borrow_mut();
        let Some(track) = &state.track else {
            if last.take().is_some() {
                unsafe {
                    let center = MPNowPlayingInfoCenter::defaultCenter();
                    center.setPlaybackState(MPNowPlayingPlaybackState::Stopped);
                    center.setNowPlayingInfo(None);
                    for (command, _) in &session.commands {
                        command.setEnabled(false);
                    }
                }
            }
            return;
        };
        // A restored, paused track must not take control from another app.
        if last.is_none() && !state.playing {
            return;
        }
        let now = Instant::now();
        if last.as_ref().is_some_and(|s| s.current(&track.id, state.playing, state.position, state.duration, now)) {
            return;
        }
        // Use the types required by the MediaPlayer property keys.
        unsafe {
            if last.is_none() {
                for (command, _) in &session.commands {
                    command.setEnabled(true);
                }
            }
            let info = NSDictionary::<NSString, AnyObject>::from_slices(
                &[
                    MPMediaItemPropertyTitle,
                    MPMediaItemPropertyArtist,
                    MPMediaItemPropertyPlaybackDuration,
                    MPNowPlayingInfoPropertyElapsedPlaybackTime,
                    MPNowPlayingInfoPropertyPlaybackRate,
                ],
                &[
                    &NSString::from_str(&track.title),
                    &NSString::from_str(&track.artists),
                    &NSNumber::new_f64(state.duration.into()),
                    &NSNumber::new_f64(state.position.into()),
                    &NSNumber::new_f64(if state.playing { 1.0 } else { 0.0 }),
                ],
            );
            let center = MPNowPlayingInfoCenter::defaultCenter();
            center.setNowPlayingInfo(Some(&info));
            center.setPlaybackState(if state.playing {
                MPNowPlayingPlaybackState::Playing
            } else {
                MPNowPlayingPlaybackState::Paused
            });
        }
        *last = Some(Snapshot {
            id: track.id.clone(),
            playing: state.playing,
            position: state.position,
            duration: state.duration,
            at: now,
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn refresh_on_pause_seek_or_track_change_but_not_normal_progress() {
        let at = Instant::now();
        let snapshot = Snapshot { id: "a".into(), playing: true, position: 3.0, duration: 100.0, at };
        let later = at + Duration::from_secs(5);
        assert!(snapshot.current("a", true, 8.0, 100.0, later));
        assert!(!snapshot.current("a", false, 8.0, 100.0, later));
        assert!(!snapshot.current("a", true, 42.0, 100.0, later));
        assert!(!snapshot.current("b", true, 8.0, 100.0, later));
        let paused = Snapshot { playing: false, ..snapshot };
        assert!(paused.current("a", false, 3.0, 100.0, later));
        assert!(!paused.current("a", true, 3.0, 100.0, later));
    }
}
