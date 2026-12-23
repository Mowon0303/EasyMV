use crate::model::{AudioRouting, PlaybackMode, SlotId, SplitLayout};
use std::path::PathBuf;

/// High-level commands dispatched from UI / hotkeys / drag-and-drop into `AppState`.
#[derive(Debug, Clone)]
pub enum PlayerCommand {
    /// Load a media file into a slot. If `enter_split` is true and slot is `Secondary`, enters split layout.
    LoadFile {
        slot: SlotId,
        path: PathBuf,
        enter_split: bool,
    },
    /// Attach an external subtitle file to a slot.
    AddSubtitle { slot: SlotId, path: PathBuf },
    /// Toggle play/pause. `None` targets focused slot (or both in Sync mode).
    TogglePlay(Option<SlotId>),
    /// Explicitly set paused state.
    SetPaused { slot: Option<SlotId>, paused: bool },
    /// Seek to absolute position in seconds.
    SeekAbsolute { slot: Option<SlotId>, seconds: f64 },
    /// Seek relative by delta seconds.
    SeekRelative { slot: Option<SlotId>, delta_sec: f64 },
    /// Step one frame forward (`+1`) or backward (`-1`).
    StepFrame { slot: Option<SlotId>, forward: bool },
    /// Set playback speed (`0.25..=4.0`).
    SetSpeed { slot: Option<SlotId>, speed: f64 },
    /// Cycle preset playback speeds.
    CycleSpeed(Option<SlotId>),
    /// Set volume for a slot (`0.0..=150.0`).
    SetVolume { slot: SlotId, volume: f32 },
    /// Adjust volume relatively for focused slot (or specified slot).
    AdjustVolume { slot: Option<SlotId>, delta: f32 },
    /// Toggle mute for a specific slot (smartly coordinates with AudioRouting in split mode).
    ToggleSlotMute(SlotId),
    /// Set multi-option audio routing mode explicitly.
    SetAudioRouting(AudioRouting),
    /// Cycle audio routing mode.
    CycleAudioRouting,
    /// Focus a specific slot.
    FocusSlot(SlotId),
    /// Set split layout (Single / SideBySide / Curtain).
    SetSplitLayout(SplitLayout),
    /// Update divider ratio during drag.
    SetSplitRatio(f32),
    /// Toggle between Independent and Synchronized playback modes.
    TogglePlaybackMode,
    /// Set playback mode directly.
    SetPlaybackMode(PlaybackMode),
    /// Swap Primary and Secondary videos (re-routes layout).
    SwapSlots,
    /// Close one slot in split mode and collapse smoothly back to single screen.
    CloseSlot(SlotId),
    /// Cycle A-B loop state (Set A -> Set B -> Clear).
    CycleAbLoop(Option<SlotId>),
    /// Cycle audio track on slot.
    CycleAudioTrack(SlotId),
    /// Cycle subtitle track on slot.
    CycleSubTrack(SlotId),
    /// Request screenshot of a slot (or focused slot).
    Screenshot(Option<SlotId>),

    // Playback history & playlist management
    /// Remove a single entry from playback history by index.
    RemoveHistory(usize),
    /// Clear all playback history and resume points.
    ClearHistory,
    /// Toggle privacy switch for recording playback history.
    ToggleRecordHistory,
    /// Add one or more user-selected video files to the current session playlist.
    AddToPlaylist(Vec<PathBuf>),
    /// Remove an entry from the current session playlist.
    RemovePlaylistItem(usize),
    /// Clear the current session playlist.
    ClearPlaylist,
    /// Play a specific playlist index into a slot (optionally entering split mode).
    PlayPlaylistIndex {
        index: usize,
        slot: SlotId,
        enter_split: bool,
    },
    /// Jump to next/previous video in the session playlist.
    StepPlaylist { forward: bool },
}

/// Low-level side effects emitted by `AppState` for the engine / window shell to execute.
#[derive(Debug, Clone)]
pub enum EngineAction {
    EnsureEngine(SlotId),
    DestroyEngine(SlotId),
    LoadFile {
        slot: SlotId,
        path: PathBuf,
        start_sec: Option<f64>,
    },
    AddSubtitle {
        slot: SlotId,
        path: PathBuf,
    },
    SetPaused {
        slot: SlotId,
        paused: bool,
    },
    SeekAbsolute {
        slot: SlotId,
        seconds: f64,
    },
    SeekRelative {
        slot: SlotId,
        delta_sec: f64,
    },
    StepFrame {
        slot: SlotId,
        forward: bool,
    },
    SetSpeed {
        slot: SlotId,
        speed: f64,
    },
    SetAudio {
        slot: SlotId,
        volume: f32,
        muted: bool,
    },
    SetAbLoop {
        slot: SlotId,
        a: Option<f64>,
        b: Option<f64>,
    },
    CycleAudioTrack(SlotId),
    CycleSubTrack(SlotId),
    Screenshot(SlotId),
    SwapEngines,
    ShowToast(String),
}
