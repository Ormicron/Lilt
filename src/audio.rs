//! Playback thread: rodio output + symphonia-backed decoding.
//!
//! Owns the `OutputStream` and `Sink`, receives [`PlayerCommand`]s, and pushes
//! [`PlaybackState`] snapshots back to the UI. Nothing here touches GPUI.

use std::collections::VecDeque;
use std::fs::File;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rodio::Source;

use crate::model::{PlaybackState, PlaybackStatus, PlayerCommand, RepeatMode};

/// Interval between progress snapshots pushed to the UI while playing.
const PROGRESS_INTERVAL: Duration = Duration::from_millis(250);

/// Shuffle bookkeeping, owned by the playback thread.
///
/// `upcoming` is the rest of the current shuffle cycle in play order; it is
/// drawn from the front. `history` records tracks left by moving forwards, so
/// Previous can walk back through what was actually played.
#[derive(Default)]
struct ShuffleDeck {
    upcoming: VecDeque<usize>,
    history: Vec<usize>,
}

impl ShuffleDeck {
    fn clear(&mut self) {
        self.upcoming.clear();
        self.history.clear();
    }

    /// Rebuild the deck for a queue of `len` tracks, leaving out `current`
    /// (already playing) so it cannot come up next.
    fn reset(&mut self, len: usize, current: Option<usize>) {
        self.history.clear();
        self.fill(len, current);
    }

    fn fill(&mut self, len: usize, current: Option<usize>) {
        self.upcoming = (0..len).filter(|ix| Some(*ix) != current).collect();
        let mut rng = Rng::seeded();
        let mut items: Vec<usize> = self.upcoming.drain(..).collect();
        for i in (1..items.len()).rev() {
            let j = rng.below(i + 1);
            items.swap(i, j);
        }
        self.upcoming.extend(items);
    }

    /// Pick the first track of a fresh shuffle cycle without following the
    /// queue order.
    fn start(&mut self, len: usize) -> usize {
        let start = if len == 0 {
            0
        } else {
            Rng::seeded().below(len)
        };
        self.reset(len, Some(start));
        start
    }

    /// Next track of the cycle. A new cycle is rolled once the current one is
    /// exhausted, so every queued track plays once before any repeats.
    fn draw(&mut self, len: usize, current: usize) -> usize {
        if len <= 1 {
            return 0;
        }
        if self.upcoming.is_empty() {
            self.fill(len, Some(current));
        }
        // The current index is normally absent by construction; drop it if a
        // queue edit ever left it behind.
        if let Some(pos) = self.upcoming.iter().position(|&ix| ix == current) {
            self.upcoming.remove(pos);
        }
        if self.upcoming.is_empty() {
            self.fill(len, Some(current));
        }
        self.upcoming.pop_front().unwrap_or(current)
    }

    /// Walk back to the previously played track; `None` when nothing has been
    /// played forwards in shuffle mode yet.
    fn back(&mut self, len: usize, current: usize) -> Option<usize> {
        let prev = self.history.pop()?;
        if prev >= len {
            return None;
        }
        // The track just left rejoins the end of this cycle.
        self.upcoming.push_back(current);
        Some(prev)
    }
}

/// Tiny xorshift PRNG: shuffle order needs speed and spread, not
/// cryptographic randomness, and a `rand` dependency for four lines is not
/// worth it. Seeded from the clock once per shuffle/cycle.
struct Rng(u64);

impl Rng {
    fn seeded() -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x9e37_79b9_7f4a_7c15);
        Self(nanos | 1)
    }

    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    fn below(&mut self, bound: usize) -> usize {
        (self.next_u64() % bound as u64) as usize
    }
}

/// Spawn the playback thread. Returns the command sender. The UI holds a clone
/// and the thread itself holds the other side of the state sender.
pub fn spawn(state_tx: Sender<PlaybackState>) -> std::io::Result<Sender<PlayerCommand>> {
    let (cmd_tx, cmd_rx) = std::sync::mpsc::channel::<PlayerCommand>();

    std::thread::Builder::new()
        .name("lilt-playback".into())
        .spawn(move || run(cmd_rx, state_tx))
        .expect("spawn playback thread");

    Ok(cmd_tx)
}

fn run(cmd_rx: Receiver<PlayerCommand>, state_tx: Sender<PlaybackState>) {
    // Audio output. If no device is available (headless CI, containers) we keep
    // the thread alive and simply report a stopped/empty state.
    let (stream, sink) = match rodio::OutputStreamBuilder::open_default_stream() {
        Ok(stream) => {
            let mixer = stream.mixer();
            let sink = rodio::Sink::connect_new(mixer);
            (Some(stream), sink)
        }
        Err(_) => (None, rodio::Sink::new().0),
    };
    // Without an output device the sink drains instantly; advancing on an empty
    // sink would then race through the whole queue every tick. Degrade to a
    // silent player instead.
    let has_output = stream.is_some();

    let mut state = PlaybackState::default();
    let mut deck = ShuffleDeck::default();
    // Keep the UI slider and the sink in agreement from the first frame.
    sink.set_volume(state.volume);
    let _ = state_tx.send(state.clone());

    loop {
        // While playing, tick progress without blocking command handling.
        match cmd_rx.recv_timeout(if state.status == PlaybackStatus::Playing {
            PROGRESS_INTERVAL
        } else {
            Duration::from_secs(3600)
        }) {
            Ok(cmd) => handle_command(cmd, &sink, &mut state, &state_tx, &mut deck),
            Err(RecvTimeoutError::Timeout) => {
                if state.status == PlaybackStatus::Playing {
                    state.position = sink.get_pos();
                    // Auto-advance when the sink drained the current track.
                    if has_output && sink.empty() && !state.queue.is_empty() {
                        state.current_index = auto_advance_index(&state, &mut deck);
                        load_current(&sink, &mut state);
                    }
                    let _ = state_tx.send(state.clone());
                }
            }
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
}

fn handle_command(
    cmd: PlayerCommand,
    sink: &rodio::Sink,
    state: &mut PlaybackState,
    state_tx: &Sender<PlaybackState>,
    deck: &mut ShuffleDeck,
) {
    match cmd {
        PlayerCommand::LoadQueue { queue, start_index } => {
            state.queue = std::sync::Arc::new(queue);
            state.current_index = start_index.min(state.queue.len().saturating_sub(1));
            deck.clear();
            if state.shuffle {
                deck.reset(state.queue.len(), Some(state.current_index));
            }
            load_current(sink, state);
        }
        PlayerCommand::SetLibrary(queue) => {
            // A rescan replaces the queue: stop whatever is sounding, otherwise
            // audio keeps playing while every UI/MPRIS surface says Stopped.
            sink.pause();
            sink.clear();
            state.queue = std::sync::Arc::new(queue);
            state.current_index = 0;
            state.current = None;
            state.status = PlaybackStatus::Stopped;
            state.position = Duration::ZERO;
            state.duration = Duration::ZERO;
            deck.clear();
            if state.shuffle {
                // Nothing is loaded yet, so every track is a candidate.
                deck.reset(state.queue.len(), None);
            }
        }
        PlayerCommand::Play => {
            if state.current.is_none() && !state.queue.is_empty() {
                if state.shuffle {
                    state.current_index = deck.start(state.queue.len());
                }
                load_current(sink, state);
            }
            sink.play();
            state.status = PlaybackStatus::Playing;
        }
        PlayerCommand::Pause => {
            sink.pause();
            state.status = PlaybackStatus::Paused;
            state.position = sink.get_pos();
        }
        PlayerCommand::Toggle => {
            if state.status == PlaybackStatus::Playing {
                handle_command(PlayerCommand::Pause, sink, state, state_tx, deck);
            } else {
                handle_command(PlayerCommand::Play, sink, state, state_tx, deck);
            }
        }
        PlayerCommand::Seek(pos) => {
            if sink.len() == 1 {
                let _ = sink.try_seek(pos);
                state.position = sink.get_pos();
            }
        }
        PlayerCommand::SetVolume(v) => {
            let v = v.clamp(0.0, 1.0);
            sink.set_volume(v);
            state.volume = v;
        }
        PlayerCommand::Next => advance(1, sink, state, state_tx, deck),
        PlayerCommand::Prev => advance(-1, sink, state, state_tx, deck),
        PlayerCommand::Enqueue(track) => {
            if state.current.is_none() {
                // Nothing loaded: the request becomes the queue and plays.
                state.queue = std::sync::Arc::new(vec![track]);
                state.current_index = 0;
                deck.clear();
                if state.shuffle {
                    deck.reset(state.queue.len(), Some(0));
                }
                load_current(sink, state);
            } else {
                let mut queue = (*state.queue).clone();
                queue.push(track);
                state.queue = std::sync::Arc::new(queue);
                if state.shuffle {
                    // The new track joins the end of the current shuffle cycle.
                    deck.upcoming.push_back(state.queue.len() - 1);
                }
            }
        }
        PlayerCommand::ToggleRepeat => {
            state.repeat = match state.repeat {
                RepeatMode::All => RepeatMode::One,
                RepeatMode::One => RepeatMode::All,
            };
        }
        PlayerCommand::ToggleShuffle => set_shuffle(state, deck, !state.shuffle),
        PlayerCommand::SetShuffle(on) => set_shuffle(state, deck, on),
    }
    let _ = state_tx.send(state.clone());
}

/// Switch playback order. Turning shuffle on rolls a fresh cycle that leaves
/// out the playing track; turning it off restores plain queue order.
fn set_shuffle(state: &mut PlaybackState, deck: &mut ShuffleDeck, on: bool) {
    if state.shuffle == on {
        return;
    }
    state.shuffle = on;
    deck.clear();
    if on {
        let current = state.current.as_ref().map(|_| state.current_index);
        deck.reset(state.queue.len(), current);
    }
}

fn load_current(sink: &rodio::Sink, state: &mut PlaybackState) {
    let Some(track) = state.queue.get(state.current_index) else {
        state.current = None;
        state.duration = Duration::ZERO;
        state.position = Duration::ZERO;
        state.status = PlaybackStatus::Stopped;
        return;
    };

    sink.clear();
    match File::open(&track.path) {
        Ok(file) => match rodio::Decoder::new(file) {
            Ok(decoder) => {
                state.current = Some(track.clone());
                state.duration = if track.duration > Duration::ZERO {
                    track.duration
                } else {
                    decoder.total_duration().unwrap_or(Duration::ZERO)
                };
                state.position = Duration::ZERO;
                sink.append(decoder);
                sink.play();
                state.status = PlaybackStatus::Playing;
            }
            Err(_) => {
                // Undecodable file: never leave the previous track showing as
                // if it were the one that failed.
                state.current = None;
                state.status = PlaybackStatus::Stopped;
                state.position = Duration::ZERO;
                state.duration = Duration::ZERO;
            }
        },
        Err(_) => {
            state.current = None;
            state.status = PlaybackStatus::Stopped;
            state.position = Duration::ZERO;
            state.duration = Duration::ZERO;
        }
    }
}

fn advance(
    delta: i64,
    sink: &rodio::Sink,
    state: &mut PlaybackState,
    state_tx: &Sender<PlaybackState>,
    deck: &mut ShuffleDeck,
) {
    if state.queue.is_empty() {
        return;
    }
    let len = state.queue.len();
    if state.shuffle && delta > 0 {
        // Step forwards randomly, remembering the track left behind.
        if state.current.is_some() {
            deck.history.push(state.current_index);
        }
        state.current_index = deck.draw(len, state.current_index);
    } else if state.shuffle && delta < 0 {
        state.current_index = deck
            .back(len, state.current_index)
            .unwrap_or_else(|| stepped_index(state.current_index, len, -1));
    } else {
        state.current_index = stepped_index(state.current_index, len, delta);
    }
    load_current(sink, state);
    let _ = state_tx.send(state.clone());
}

/// Which queue index the end of a track moves to. Manual Next/Prev always
/// advance; repeat-one only applies to the end-of-track tick.
fn auto_advance_index(state: &PlaybackState, deck: &mut ShuffleDeck) -> usize {
    if state.queue.is_empty() {
        return state.current_index;
    }
    match (state.repeat, state.shuffle) {
        (RepeatMode::One, _) => state.current_index,
        (RepeatMode::All, true) => {
            if state.current.is_some() {
                deck.history.push(state.current_index);
            }
            deck.draw(state.queue.len(), state.current_index)
        }
        (RepeatMode::All, false) => stepped_index(state.current_index, state.queue.len(), 1),
    }
}

fn stepped_index(current: usize, len: usize, delta: i64) -> usize {
    (current as i64 + delta).rem_euclid(len as i64) as usize
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Track;

    fn idle_state() -> PlaybackState {
        PlaybackState {
            current: Some(Track::from_path("/tmp/does-not-exist.mp3".into())),
            status: PlaybackStatus::Playing,
            duration: Duration::from_secs(3),
            ..Default::default()
        }
    }

    fn queue(len: usize) -> std::sync::Arc<Vec<Track>> {
        std::sync::Arc::new(
            (0..len)
                .map(|i| Track::from_path(format!("/tmp/{i}.mp3").into()))
                .collect(),
        )
    }

    #[test]
    fn set_library_stops_the_sink() {
        // A plain Sink is a queue with no device; `pause`/`clear` are observable.
        let sink = rodio::Sink::new().0;
        let (tx, _rx) = std::sync::mpsc::channel();
        let mut state = idle_state();
        let mut deck = ShuffleDeck::default();

        handle_command(
            PlayerCommand::SetLibrary(vec![Track::from_path("/tmp/a.mp3".into())]),
            &sink,
            &mut state,
            &tx,
            &mut deck,
        );

        assert_eq!(state.status, PlaybackStatus::Stopped);
        assert!(state.current.is_none(), "no track may stay displayed");
        assert_eq!(state.duration, Duration::ZERO);
        assert!(sink.is_paused(), "rescan must silence the sink");
        assert!(sink.empty());
    }

    #[test]
    fn advance_wraps_within_the_queue() {
        let sink = rodio::Sink::new().0;
        let (tx, _rx) = std::sync::mpsc::channel();
        let mut deck = ShuffleDeck::default();
        let mut state = PlaybackState {
            queue: std::sync::Arc::new(vec![
                Track::from_path("/tmp/one.mp3".into()),
                Track::from_path("/tmp/two.mp3".into()),
            ]),
            current_index: 1,
            ..Default::default()
        };

        advance(1, &sink, &mut state, &tx, &mut deck);
        assert_eq!(state.current_index, 0, "wraps to the first track");
    }

    #[test]
    fn enqueue_appends_or_becomes_the_queue() {
        let sink = rodio::Sink::new().0;
        let (tx, _rx) = std::sync::mpsc::channel();
        let mut deck = ShuffleDeck::default();

        // Nothing loaded: the request becomes the whole queue.
        let mut state = PlaybackState::default();
        handle_command(
            PlayerCommand::Enqueue(Track::from_path("/tmp/a.mp3".into())),
            &sink,
            &mut state,
            &tx,
            &mut deck,
        );
        assert_eq!(state.queue.len(), 1);
        assert_eq!(state.current_index, 0);

        // Something loaded: the request appends without disturbing playback.
        let mut state = idle_state();
        state.queue = std::sync::Arc::new(vec![Track::from_path("/tmp/one.mp3".into())]);
        handle_command(
            PlayerCommand::Enqueue(Track::from_path("/tmp/two.mp3".into())),
            &sink,
            &mut state,
            &tx,
            &mut deck,
        );
        assert_eq!(state.queue.len(), 2);
        assert_eq!(state.current_index, 0, "playback index must not move");
        assert_eq!(state.status, PlaybackStatus::Playing);
    }

    #[test]
    fn repeat_one_keeps_the_current_index_at_end_of_track() {
        let mut deck = ShuffleDeck::default();
        let mut state = PlaybackState {
            queue: queue(2),
            current_index: 0,
            repeat: RepeatMode::One,
            ..Default::default()
        };
        assert_eq!(auto_advance_index(&state, &mut deck), 0);

        state.repeat = RepeatMode::All;
        assert_eq!(auto_advance_index(&state, &mut deck), 1);
    }

    #[test]
    fn shuffle_draws_every_track_once_before_repeating() {
        let mut deck = ShuffleDeck::default();
        deck.reset(5, Some(0));

        let mut current = 0;
        let mut played = Vec::new();
        for _ in 0..4 {
            let next = deck.draw(5, current);
            assert_ne!(next, current, "shuffle must not repeat the current track");
            played.push(next);
            current = next;
        }

        played.sort_unstable();
        assert_eq!(played, vec![1, 2, 3, 4], "one cycle covers the whole queue");
    }

    #[test]
    fn shuffle_prev_walks_back_through_played_tracks() {
        let sink = rodio::Sink::new().0;
        let (tx, _rx) = std::sync::mpsc::channel();
        let mut deck = ShuffleDeck::default();
        let mut state = idle_state();
        state.queue = queue(4);
        state.current_index = 2;
        state.shuffle = true;
        deck.reset(4, Some(2));

        advance(1, &sink, &mut state, &tx, &mut deck);
        let shuffled_to = state.current_index;
        assert_ne!(shuffled_to, 2);

        advance(-1, &sink, &mut state, &tx, &mut deck);
        assert_eq!(
            state.current_index, 2,
            "prev returns to the track left behind"
        );
    }

    #[test]
    fn repeat_one_wins_over_shuffle_at_end_of_track() {
        let mut deck = ShuffleDeck::default();
        let mut state = PlaybackState {
            queue: queue(3),
            current: Some(Track::from_path("/tmp/1.mp3".into())),
            current_index: 1,
            repeat: RepeatMode::One,
            shuffle: true,
            ..Default::default()
        };
        deck.reset(3, Some(1));
        assert_eq!(auto_advance_index(&state, &mut deck), 1);

        state.repeat = RepeatMode::All;
        let next = auto_advance_index(&state, &mut deck);
        assert_ne!(next, 1, "shuffle never picks the current track");
        assert!(next < 3);
    }
}
