use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Logical video slot. Single mode uses `Primary`; split mode uses `Primary` (Left) + `Secondary` (Right).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SlotId {
    Primary = 0,
    Secondary = 1,
}

impl SlotId {
    pub fn other(self) -> Self {
        match self {
            SlotId::Primary => SlotId::Secondary,
            SlotId::Secondary => SlotId::Primary,
        }
    }

    pub fn index(self) -> usize {
        self as usize
    }

    pub fn label_cn(self) -> &'static str {
        match self {
            SlotId::Primary => "左屏",
            SlotId::Secondary => "右屏",
        }
    }
}

/// Screen split layout.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum SplitLayout {
    /// Classic single video view.
    Single,
    /// Two videos side by side; `ratio` is the left pane fraction in [0.15, 0.85].
    SideBySide { ratio: f32 },
    /// Two videos overlapped with a draggable vertical wipe curtain at `ratio` in [0.05, 0.95].
    Curtain { ratio: f32 },
}

impl SplitLayout {
    pub fn is_split(self) -> bool {
        !matches!(self, SplitLayout::Single)
    }

    pub fn ratio(self) -> f32 {
        match self {
            SplitLayout::Single => 1.0,
            SplitLayout::SideBySide { ratio } | SplitLayout::Curtain { ratio } => ratio,
        }
    }

    pub fn with_ratio(self, ratio: f32) -> Self {
        match self {
            SplitLayout::Single => SplitLayout::Single,
            SplitLayout::SideBySide { .. } => SplitLayout::SideBySide {
                ratio: ratio.clamp(0.15, 0.85),
            },
            SplitLayout::Curtain { .. } => SplitLayout::Curtain {
                ratio: ratio.clamp(0.05, 0.95),
            },
        }
    }

    pub fn label_cn(self) -> &'static str {
        match self {
            SplitLayout::Single => "单屏",
            SplitLayout::SideBySide { .. } => "并排分屏",
            SplitLayout::Curtain { .. } => "卷帘对比",
        }
    }
}

/// Dual-video control coordination mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlaybackMode {
    /// Each slot has independent play/pause, timeline, and speed.
    Independent,
    /// Both slots share unified play/pause, seeking, frame-stepping, and speed.
    Synchronized,
}

impl PlaybackMode {
    pub fn label_cn(self) -> &'static str {
        match self {
            PlaybackMode::Independent => "独立控制",
            PlaybackMode::Synchronized => "同步对比",
        }
    }
}

/// Multi-option audio routing for dual-video playback.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AudioRouting {
    /// Only the currently focused slot plays audio; the other is muted.
    FollowFocus,
    /// Both slots play audio simultaneously (mixed at their individual volumes).
    BothMixed,
    /// Only the Left (Primary) slot plays audio.
    PrimaryOnly,
    /// Only the Right (Secondary) slot plays audio.
    SecondaryOnly,
    /// All audio muted.
    MuteAll,
}

impl AudioRouting {
    pub fn cycle_next(self) -> Self {
        match self {
            AudioRouting::FollowFocus => AudioRouting::BothMixed,
            AudioRouting::BothMixed => AudioRouting::PrimaryOnly,
            AudioRouting::PrimaryOnly => AudioRouting::SecondaryOnly,
            AudioRouting::SecondaryOnly => AudioRouting::MuteAll,
            AudioRouting::MuteAll => AudioRouting::FollowFocus,
        }
    }

    pub fn label_cn(self) -> &'static str {
        match self {
            AudioRouting::FollowFocus => "聚焦发声",
            AudioRouting::BothMixed => "双路混音",
            AudioRouting::PrimaryOnly => "仅左声",
            AudioRouting::SecondaryOnly => "仅右声",
            AudioRouting::MuteAll => "全部静音",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            AudioRouting::FollowFocus => "聚焦",
            AudioRouting::BothMixed => "双音",
            AudioRouting::PrimaryOnly => "仅左",
            AudioRouting::SecondaryOnly => "仅右",
            AudioRouting::MuteAll => "静音",
        }
    }
}

/// Drop zone target when dragging files into the player window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DropZone {
    ReplacePrimary,
    SplitLeft,
    SplitRight,
    ReplaceSecondary,
    AddSubtitle(SlotId),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrackInfo {
    pub id: i64,
    pub title: String,
    pub lang: String,
    pub selected: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct AbLoop {
    pub a_sec: f64,
    pub b_sec: Option<f64>,
}

/// Live runtime state of one playback slot.
#[derive(Debug, Clone)]
pub struct SlotState {
    pub id: SlotId,
    pub path: Option<PathBuf>,
    pub title: String,
    pub loaded: bool,
    pub paused: bool,
    pub eof: bool,
    pub position_sec: f64,
    pub duration_sec: f64,
    pub volume: f32,
    pub user_muted: bool,
    pub speed: f64,
    pub video_width: u32,
    pub video_height: u32,
    pub audio_tracks: Vec<TrackInfo>,
    pub sub_tracks: Vec<TrackInfo>,
    pub ab_loop: Option<AbLoop>,
}

impl SlotState {
    pub fn new(id: SlotId) -> Self {
        Self {
            id,
            path: None,
            title: String::new(),
            loaded: false,
            paused: false,
            eof: false,
            position_sec: 0.0,
            duration_sec: 0.0,
            volume: 85.0,
            user_muted: false,
            speed: 1.0,
            video_width: 0,
            video_height: 0,
            audio_tracks: Vec::new(),
            sub_tracks: Vec::new(),
            ab_loop: None,
        }
    }

    pub fn progress(&self) -> f32 {
        if self.duration_sec > 0.01 {
            (self.position_sec / self.duration_sec).clamp(0.0, 1.0) as f32
        } else {
            0.0
        }
    }

    pub fn display_name(&self) -> String {
        if !self.title.is_empty() {
            return self.title.clone();
        }
        if let Some(p) = &self.path {
            if let Some(name) = p.file_name().and_then(|n| n.to_str()) {
                return name.to_string();
            }
        }
        format!("未加载 ({})", self.id.label_cn())
    }
}
