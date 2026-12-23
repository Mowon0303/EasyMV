use crate::command::{EngineAction, PlayerCommand};
use crate::format_time;
use crate::model::{AbLoop, AudioRouting, PlaybackMode, SlotId, SlotState, SplitLayout};
use crate::persistence::PersistedState;
use std::path::PathBuf;

const SPEED_PRESETS: &[f64] = &[0.5, 0.75, 1.0, 1.25, 1.5, 2.0];

/// Central application state coordinating single/dual video playback, sync/independent modes,
/// and flexible audio routing.
#[derive(Debug, Clone)]
pub struct AppState {
    pub slots: [SlotState; 2],
    pub focused_slot: SlotId,
    pub layout: SplitLayout,
    pub playback_mode: PlaybackMode,
    pub audio_routing: AudioRouting,
    pub always_on_top: bool,
    pub fullscreen: bool,
    pub persisted: PersistedState,
    /// User-curated session playlist (never auto-populated from disk scans).
    pub playlist: Vec<PathBuf>,
    pub active_playlist_index: Option<usize>,
}

impl AppState {
    pub fn new(persisted: PersistedState) -> Self {
        let mut primary = SlotState::new(SlotId::Primary);
        let mut secondary = SlotState::new(SlotId::Secondary);
        primary.volume = persisted.default_volume;
        secondary.volume = persisted.default_volume;

        Self {
            slots: [primary, secondary],
            focused_slot: SlotId::Primary,
            layout: SplitLayout::Single,
            playback_mode: PlaybackMode::Independent,
            audio_routing: persisted.audio_routing,
            always_on_top: false,
            fullscreen: false,
            persisted,
            playlist: Vec::new(),
            active_playlist_index: None,
        }
    }

    pub fn slot(&self, id: SlotId) -> &SlotState {
        &self.slots[id.index()]
    }

    pub fn slot_mut(&mut self, id: SlotId) -> &mut SlotState {
        &mut self.slots[id.index()]
    }

    pub fn has_any_video(&self) -> bool {
        self.slots[0].loaded || self.slots[1].loaded
    }

    pub fn is_split(&self) -> bool {
        self.layout.is_split()
    }

    /// Computes whether a slot is effectively audible right now, combining `AudioRouting` and `user_muted`.
    pub fn effective_muted(&self, id: SlotId) -> bool {
        let slot = self.slot(id);
        if !self.is_split() {
            return slot.user_muted;
        }
        match self.audio_routing {
            AudioRouting::MuteAll => true,
            AudioRouting::BothMixed => slot.user_muted,
            AudioRouting::PrimaryOnly => id != SlotId::Primary || slot.user_muted,
            AudioRouting::SecondaryOnly => id != SlotId::Secondary || slot.user_muted,
            AudioRouting::FollowFocus => id != self.focused_slot || slot.user_muted,
        }
    }

    fn emit_audio_sync(&self, actions: &mut Vec<EngineAction>) {
        for id in [SlotId::Primary, SlotId::Secondary] {
            if self.slot(id).loaded || id == SlotId::Primary {
                actions.push(EngineAction::SetAudio {
                    slot: id,
                    volume: self.slot(id).volume,
                    muted: self.effective_muted(id),
                });
            }
        }
    }

    fn target_slots(&self, explicit: Option<SlotId>) -> Vec<SlotId> {
        if self.is_split() && self.playback_mode == PlaybackMode::Synchronized && explicit.is_none()
        {
            vec![SlotId::Primary, SlotId::Secondary]
        } else if let Some(s) = explicit {
            if self.is_split() && self.playback_mode == PlaybackMode::Synchronized {
                vec![SlotId::Primary, SlotId::Secondary]
            } else {
                vec![s]
            }
        } else {
            vec![self.focused_slot]
        }
    }

    pub fn apply(&mut self, cmd: PlayerCommand) -> Vec<EngineAction> {
        let mut actions = Vec::new();
        match cmd {
            PlayerCommand::LoadFile {
                slot,
                path,
                enter_split,
            } => {
                // In non-test runtime, reject non-existent paths before mutating slot/history state.
                if !cfg!(test) && !path.exists() {
                    actions.push(EngineAction::ShowToast("文件不存在或已移动".into()));
                    return actions;
                }
                // Save old resume position before replacing.
                if let Some(old_path) = self.slot(slot).path.clone() {
                    let pos = self.slot(slot).position_sec;
                    let dur = self.slot(slot).duration_sec;
                    self.persisted.update_resume(&old_path, pos, dur);
                }

                let start_sec = self.persisted.get_resume(&path);
                let file_title = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("")
                    .to_string();

                self.persisted
                    .record_played(&path, &file_title, start_sec.unwrap_or(0.0), 0.0);
                self.persisted.save();

                let s = self.slot_mut(slot);
                s.path = Some(path.clone());
                s.title = file_title;
                s.loaded = true;
                s.paused = false;
                s.eof = false;
                s.position_sec = start_sec.unwrap_or(0.0);
                s.duration_sec = 0.0;
                s.ab_loop = None;

                if enter_split && !self.is_split() {
                    self.layout = SplitLayout::SideBySide { ratio: 0.5 };
                }
                self.focused_slot = slot;

                actions.push(EngineAction::EnsureEngine(slot));
                actions.push(EngineAction::LoadFile {
                    slot,
                    path,
                    start_sec,
                });
                actions.push(EngineAction::SetSpeed {
                    slot,
                    speed: self.slot(slot).speed,
                });
                self.emit_audio_sync(&mut actions);

                if let Some(sec) = start_sec {
                    actions.push(EngineAction::ShowToast(format!(
                        "从 {} 继续播放",
                        format_time(sec)
                    )));
                } else if enter_split {
                    actions.push(EngineAction::ShowToast(format!(
                        "已开启分屏 · {}",
                        self.audio_routing.label_cn()
                    )));
                }
            }

            PlayerCommand::AddSubtitle { slot, path } => {
                if self.slot(slot).loaded {
                    actions.push(EngineAction::AddSubtitle { slot, path });
                    actions.push(EngineAction::ShowToast("已加载外挂字幕".into()));
                }
            }

            PlayerCommand::TogglePlay(explicit) => {
                let targets = self.target_slots(explicit);
                let ref_slot = explicit.unwrap_or(self.focused_slot);
                let ref_state = self.slot(ref_slot);
                // If at EOF, restart from 0 and play.
                let restart = ref_state.eof;
                let new_paused = if restart { false } else { !ref_state.paused };

                for id in targets {
                    if !self.slot(id).loaded {
                        continue;
                    }
                    if restart || self.slot(id).eof {
                        self.slot_mut(id).eof = false;
                        self.slot_mut(id).position_sec = 0.0;
                        actions.push(EngineAction::SeekAbsolute {
                            slot: id,
                            seconds: 0.0,
                        });
                    }
                    self.slot_mut(id).paused = new_paused;
                    actions.push(EngineAction::SetPaused {
                        slot: id,
                        paused: new_paused,
                    });
                }
            }

            PlayerCommand::SetPaused { slot, paused } => {
                for id in self.target_slots(slot) {
                    if self.slot(id).loaded {
                        self.slot_mut(id).paused = paused;
                        actions.push(EngineAction::SetPaused { slot: id, paused });
                    }
                }
            }

            PlayerCommand::SeekAbsolute { slot, seconds } => {
                let targets = self.target_slots(slot);
                for id in targets {
                    if !self.slot(id).loaded {
                        continue;
                    }
                    let dur = self.slot(id).duration_sec;
                    let clamped = if dur > 0.0 {
                        seconds.clamp(0.0, dur)
                    } else {
                        seconds.max(0.0)
                    };
                    self.slot_mut(id).position_sec = clamped;
                    self.slot_mut(id).eof = false;
                    actions.push(EngineAction::SeekAbsolute {
                        slot: id,
                        seconds: clamped,
                    });
                }
            }

            PlayerCommand::SeekRelative { slot, delta_sec } => {
                let targets = self.target_slots(slot);
                for id in targets {
                    if !self.slot(id).loaded {
                        continue;
                    }
                    let next = (self.slot(id).position_sec + delta_sec).max(0.0);
                    let dur = self.slot(id).duration_sec;
                    self.slot_mut(id).position_sec = if dur > 0.0 { next.min(dur) } else { next };
                    self.slot_mut(id).eof = false;
                    actions.push(EngineAction::SeekRelative {
                        slot: id,
                        delta_sec,
                    });
                }
                let sign = if delta_sec >= 0.0 { "+" } else { "" };
                actions.push(EngineAction::ShowToast(format!("{sign}{delta_sec:.0}s")));
            }

            PlayerCommand::StepFrame { slot, forward } => {
                for id in self.target_slots(slot) {
                    if self.slot(id).loaded {
                        self.slot_mut(id).paused = true;
                        actions.push(EngineAction::StepFrame { slot: id, forward });
                    }
                }
                actions.push(EngineAction::ShowToast(if forward {
                    "下一帧".into()
                } else {
                    "上一帧".into()
                }));
            }

            PlayerCommand::SetSpeed { slot, speed } => {
                let clamped = speed.clamp(0.25, 4.0);
                for id in self.target_slots(slot) {
                    self.slot_mut(id).speed = clamped;
                    if self.slot(id).loaded {
                        actions.push(EngineAction::SetSpeed {
                            slot: id,
                            speed: clamped,
                        });
                    }
                }
                actions.push(EngineAction::ShowToast(format!("倍速 {clamped:.2}x")));
            }

            PlayerCommand::CycleSpeed(slot) => {
                let ref_id = slot.unwrap_or(self.focused_slot);
                let cur = self.slot(ref_id).speed;
                let next = SPEED_PRESETS
                    .iter()
                    .copied()
                    .find(|&p| p > cur + 0.01)
                    .unwrap_or(SPEED_PRESETS[0]);
                return self.apply(PlayerCommand::SetSpeed { slot, speed: next });
            }

            PlayerCommand::SetVolume { slot, volume } => {
                let v = volume.clamp(0.0, 150.0);
                self.slot_mut(slot).volume = v;
                self.persisted.default_volume = v;
                if v > 0.0 && self.slot(slot).user_muted {
                    self.slot_mut(slot).user_muted = false;
                }
                self.emit_audio_sync(&mut actions);
            }

            PlayerCommand::AdjustVolume { slot, delta } => {
                let target = slot.unwrap_or(self.focused_slot);
                let next = (self.slot(target).volume + delta).clamp(0.0, 150.0);
                self.slot_mut(target).volume = next;
                self.persisted.default_volume = next;
                if next > 0.0 {
                    self.slot_mut(target).user_muted = false;
                }
                self.emit_audio_sync(&mut actions);
                actions.push(EngineAction::ShowToast(format!("音量 {:.0}%", next)));
            }

            PlayerCommand::ToggleSlotMute(slot) => {
                if !self.is_split() {
                    let s = self.slot_mut(slot);
                    s.user_muted = !s.user_muted;
                    let muted = s.user_muted;
                    self.emit_audio_sync(&mut actions);
                    actions.push(EngineAction::ShowToast(if muted {
                        "已静音".into()
                    } else {
                        format!("音量 {:.0}%", self.slot(slot).volume)
                    }));
                } else {
                    // Intuitive multi-select audio toggle in split mode:
                    // Clicking a slot's speaker toggles its effective audibility.
                    let currently_muted = self.effective_muted(slot);
                    let other = slot.other();
                    let other_audible = !self.effective_muted(other);

                    if currently_muted {
                        self.slot_mut(slot).user_muted = false;
                        // Promote audio routing so this slot actually becomes audible!
                        if other_audible {
                            self.audio_routing = AudioRouting::BothMixed;
                            self.slot_mut(other).user_muted = false;
                        } else {
                            self.audio_routing = match slot {
                                SlotId::Primary => AudioRouting::PrimaryOnly,
                                SlotId::Secondary => AudioRouting::SecondaryOnly,
                            };
                        }
                    } else {
                        // User wants this slot silent.
                        if other_audible {
                            self.audio_routing = match other {
                                SlotId::Primary => AudioRouting::PrimaryOnly,
                                SlotId::Secondary => AudioRouting::SecondaryOnly,
                            };
                        } else {
                            self.audio_routing = AudioRouting::MuteAll;
                        }
                    }
                    self.persisted.audio_routing = self.audio_routing;
                    self.emit_audio_sync(&mut actions);
                    actions.push(EngineAction::ShowToast(format!(
                        "声音 · {}",
                        self.audio_routing.label_cn()
                    )));
                }
            }

            PlayerCommand::SetAudioRouting(routing) => {
                self.audio_routing = routing;
                self.persisted.audio_routing = routing;
                if routing != AudioRouting::MuteAll {
                    self.slots[0].user_muted = false;
                    self.slots[1].user_muted = false;
                }
                self.emit_audio_sync(&mut actions);
                actions.push(EngineAction::ShowToast(format!(
                    "声音 · {}",
                    routing.label_cn()
                )));
            }

            PlayerCommand::CycleAudioRouting => {
                let next = self.audio_routing.cycle_next();
                return self.apply(PlayerCommand::SetAudioRouting(next));
            }

            PlayerCommand::FocusSlot(slot) => {
                if self.focused_slot != slot {
                    self.focused_slot = slot;
                    if self.is_split() && self.audio_routing == AudioRouting::FollowFocus {
                        self.emit_audio_sync(&mut actions);
                    }
                }
            }

            PlayerCommand::SetSplitLayout(layout) => {
                self.layout = layout;
                if !layout.is_split() {
                    self.focused_slot = SlotId::Primary;
                }
                self.emit_audio_sync(&mut actions);
                actions.push(EngineAction::ShowToast(layout.label_cn().into()));
            }

            PlayerCommand::SetSplitRatio(ratio) => {
                self.layout = self.layout.with_ratio(ratio);
            }

            PlayerCommand::TogglePlaybackMode => {
                let next = match self.playback_mode {
                    PlaybackMode::Independent => PlaybackMode::Synchronized,
                    PlaybackMode::Synchronized => PlaybackMode::Independent,
                };
                return self.apply(PlayerCommand::SetPlaybackMode(next));
            }

            PlayerCommand::SetPlaybackMode(mode) => {
                self.playback_mode = mode;
                if mode == PlaybackMode::Synchronized && self.is_split() {
                    // Align pause state & speed to focused slot when entering Sync mode.
                    let paused = self.slot(self.focused_slot).paused;
                    let speed = self.slot(self.focused_slot).speed;
                    for id in [SlotId::Primary, SlotId::Secondary] {
                        if self.slot(id).loaded {
                            self.slot_mut(id).paused = paused;
                            self.slot_mut(id).speed = speed;
                            actions.push(EngineAction::SetPaused { slot: id, paused });
                            actions.push(EngineAction::SetSpeed { slot: id, speed });
                        }
                    }
                }
                actions.push(EngineAction::ShowToast(mode.label_cn().into()));
            }

            PlayerCommand::SwapSlots => {
                if self.is_split() {
                    self.slots.swap(0, 1);
                    self.slots[0].id = SlotId::Primary;
                    self.slots[1].id = SlotId::Secondary;
                    self.focused_slot = self.focused_slot.other();
                    actions.push(EngineAction::SwapEngines);
                    self.emit_audio_sync(&mut actions);
                    actions.push(EngineAction::ShowToast("已交换左右画面".into()));
                }
            }

            PlayerCommand::CloseSlot(slot) => {
                if let Some(p) = self.slot(slot).path.clone() {
                    let pos = self.slot(slot).position_sec;
                    let dur = self.slot(slot).duration_sec;
                    self.persisted.update_resume(&p, pos, dur);
                }

                if self.is_split() {
                    if slot == SlotId::Primary && self.slots[1].loaded {
                        // Promote Secondary to Primary and close Secondary.
                        actions.push(EngineAction::SwapEngines);
                        self.slots.swap(0, 1);
                        self.slots[0].id = SlotId::Primary;
                        self.slots[1] = SlotState::new(SlotId::Secondary);
                        actions.push(EngineAction::DestroyEngine(SlotId::Secondary));
                    } else {
                        self.slots[slot.index()] = SlotState::new(slot);
                        actions.push(EngineAction::DestroyEngine(slot));
                    }
                    self.layout = SplitLayout::Single;
                    self.focused_slot = SlotId::Primary;
                    self.emit_audio_sync(&mut actions);
                    actions.push(EngineAction::ShowToast("已返回单屏".into()));
                } else {
                    self.slots[slot.index()] = SlotState::new(slot);
                    actions.push(EngineAction::DestroyEngine(slot));
                }
            }

            PlayerCommand::CycleAbLoop(explicit) => {
                let id = explicit.unwrap_or(self.focused_slot);
                if !self.slot(id).loaded {
                    return actions;
                }
                let pos = self.slot(id).position_sec;
                let next = match self.slot(id).ab_loop {
                    None => {
                        actions.push(EngineAction::SetAbLoop {
                            slot: id,
                            a: Some(pos),
                            b: None,
                        });
                        actions.push(EngineAction::ShowToast(format!(
                            "A 点已设: {}",
                            format_time(pos)
                        )));
                        Some(AbLoop {
                            a_sec: pos,
                            b_sec: None,
                        })
                    }
                    Some(AbLoop { a_sec, b_sec: None }) => {
                        let (a, b) = if pos >= a_sec {
                            (a_sec, pos)
                        } else {
                            (pos, a_sec)
                        };
                        actions.push(EngineAction::SetAbLoop {
                            slot: id,
                            a: Some(a),
                            b: Some(b),
                        });
                        actions.push(EngineAction::ShowToast(format!(
                            "A-B 循环: {} → {}",
                            format_time(a),
                            format_time(b)
                        )));
                        Some(AbLoop {
                            a_sec: a,
                            b_sec: Some(b),
                        })
                    }
                    Some(_) => {
                        actions.push(EngineAction::SetAbLoop {
                            slot: id,
                            a: None,
                            b: None,
                        });
                        actions.push(EngineAction::ShowToast("已清除 A-B 循环".into()));
                        None
                    }
                };
                self.slot_mut(id).ab_loop = next;
            }

            PlayerCommand::CycleAudioTrack(slot) => {
                if self.slot(slot).loaded {
                    actions.push(EngineAction::CycleAudioTrack(slot));
                    actions.push(EngineAction::ShowToast("切换音轨".into()));
                }
            }

            PlayerCommand::CycleSubTrack(slot) => {
                if self.slot(slot).loaded {
                    actions.push(EngineAction::CycleSubTrack(slot));
                    actions.push(EngineAction::ShowToast("切换字幕".into()));
                }
            }

            PlayerCommand::Screenshot(explicit) => {
                let id = explicit.unwrap_or(self.focused_slot);
                if self.slot(id).loaded {
                    actions.push(EngineAction::Screenshot(id));
                    actions.push(EngineAction::ShowToast("已保存截图".into()));
                }
            }

            PlayerCommand::RemoveHistory(idx) => {
                if self.persisted.remove_history(idx) {
                    self.persisted.save();
                    actions.push(EngineAction::ShowToast("已移除该历史记录".into()));
                }
            }

            PlayerCommand::ClearHistory => {
                self.persisted.clear_history();
                self.persisted.save();
                actions.push(EngineAction::ShowToast("已清空播放历史".into()));
            }

            PlayerCommand::ToggleRecordHistory => {
                self.persisted.record_history = !self.persisted.record_history;
                self.persisted.save();
                actions.push(EngineAction::ShowToast(if self.persisted.record_history {
                    "已开启历史记录".into()
                } else {
                    "无痕模式 · 暂停记录历史".into()
                }));
            }

            PlayerCommand::AddToPlaylist(paths) => {
                let mut added = 0usize;
                for p in paths {
                    let key = p.to_string_lossy().to_ascii_lowercase();
                    if !self
                        .playlist
                        .iter()
                        .any(|e| e.to_string_lossy().to_ascii_lowercase() == key)
                    {
                        self.playlist.push(p);
                        added += 1;
                    }
                }
                if added > 0 {
                    actions.push(EngineAction::ShowToast(format!("已加入列表 ({added} 项)")));
                }
            }

            PlayerCommand::RemovePlaylistItem(idx) => {
                if idx < self.playlist.len() {
                    self.playlist.remove(idx);
                    if let Some(active) = self.active_playlist_index {
                        if active == idx {
                            self.active_playlist_index = None;
                        } else if active > idx {
                            self.active_playlist_index = Some(active - 1);
                        }
                    }
                }
            }

            PlayerCommand::ClearPlaylist => {
                self.playlist.clear();
                self.active_playlist_index = None;
                actions.push(EngineAction::ShowToast("已清空播放列表".into()));
            }

            PlayerCommand::PlayPlaylistIndex {
                index,
                slot,
                enter_split,
            } => {
                if let Some(path) = self.playlist.get(index).cloned() {
                    self.active_playlist_index = Some(index);
                    return self.apply(PlayerCommand::LoadFile {
                        slot,
                        path,
                        enter_split,
                    });
                }
            }

            PlayerCommand::StepPlaylist { forward } => {
                if self.playlist.is_empty() {
                    return actions;
                }
                let len = self.playlist.len();
                let next_idx = match self.active_playlist_index {
                    Some(i) if forward => (i + 1) % len,
                    Some(i) => (i + len - 1) % len,
                    None => 0,
                };
                let slot = self.focused_slot;
                let enter_split = self.is_split();
                return self.apply(PlayerCommand::PlayPlaylistIndex {
                    index: next_idx,
                    slot,
                    enter_split,
                });
            }
        }
        actions
    }

    /// Save current resume positions of all loaded videos to disk.
    pub fn flush_persistence(&mut self) {
        for slot in &self.slots {
            if let Some(path) = &slot.path {
                if slot.loaded {
                    self.persisted
                        .update_resume(path, slot.position_sec, slot.duration_sec);
                }
            }
        }
        self.persisted.save();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn split_audio_routing_multi_select() {
        let mut state = AppState::new(PersistedState::default());
        state.apply(PlayerCommand::LoadFile {
            slot: SlotId::Primary,
            path: PathBuf::from("a.mp4"),
            enter_split: false,
        });
        state.apply(PlayerCommand::LoadFile {
            slot: SlotId::Secondary,
            path: PathBuf::from("b.mp4"),
            enter_split: true,
        });

        assert!(state.is_split());
        // Default: FollowFocus, Secondary just loaded so focused = Secondary.
        assert_eq!(state.focused_slot, SlotId::Secondary);
        assert!(state.effective_muted(SlotId::Primary));
        assert!(!state.effective_muted(SlotId::Secondary));

        // Clicking mute/unmute on Primary promotes to BothMixed!
        state.apply(PlayerCommand::ToggleSlotMute(SlotId::Primary));
        assert_eq!(state.audio_routing, AudioRouting::BothMixed);
        assert!(!state.effective_muted(SlotId::Primary));
        assert!(!state.effective_muted(SlotId::Secondary));

        // Clicking mute on Secondary leaves PrimaryOnly!
        state.apply(PlayerCommand::ToggleSlotMute(SlotId::Secondary));
        assert_eq!(state.audio_routing, AudioRouting::PrimaryOnly);
        assert!(!state.effective_muted(SlotId::Primary));
        assert!(state.effective_muted(SlotId::Secondary));

        // Clicking mute on Primary -> MuteAll!
        state.apply(PlayerCommand::ToggleSlotMute(SlotId::Primary));
        assert_eq!(state.audio_routing, AudioRouting::MuteAll);
        assert!(state.effective_muted(SlotId::Primary));
        assert!(state.effective_muted(SlotId::Secondary));
    }

    #[test]
    fn sync_mode_controls_both_slots() {
        let mut state = AppState::new(PersistedState::default());
        state.apply(PlayerCommand::LoadFile {
            slot: SlotId::Primary,
            path: PathBuf::from("a.mp4"),
            enter_split: false,
        });
        state.apply(PlayerCommand::LoadFile {
            slot: SlotId::Secondary,
            path: PathBuf::from("b.mp4"),
            enter_split: true,
        });
        state.slots[0].duration_sec = 100.0;
        state.slots[1].duration_sec = 80.0;

        state.apply(PlayerCommand::SetPlaybackMode(PlaybackMode::Synchronized));
        let actions = state.apply(PlayerCommand::SeekAbsolute {
            slot: None,
            seconds: 90.0,
        });

        // Primary seeks to 90, Secondary clamps to 80.
        assert_eq!(state.slots[0].position_sec, 90.0);
        assert_eq!(state.slots[1].position_sec, 80.0);
        assert!(actions.len() >= 2);
    }

    #[test]
    fn history_and_privacy_toggle_work() {
        let mut state = AppState::new(PersistedState::default());
        state.persisted.record_played(
            std::path::Path::new("C:/fake/demo_a.mp4"),
            "demo_a.mp4",
            12.0,
            120.0,
        );
        state.persisted.record_played(
            std::path::Path::new("C:/fake/demo_b.mp4"),
            "demo_b.mp4",
            45.0,
            90.0,
        );
        assert_eq!(state.persisted.history.len(), 2);
        assert_eq!(state.persisted.history[0].title, "demo_b.mp4");

        // Privacy mode stops recording new entries
        state.persisted.record_history = false;
        state.persisted.record_played(
            std::path::Path::new("C:/fake/private.mp4"),
            "private.mp4",
            5.0,
            60.0,
        );
        assert_eq!(state.persisted.history.len(), 2);

        assert!(state.persisted.remove_history(0));
        assert_eq!(state.persisted.history.len(), 1);
        assert_eq!(state.persisted.history[0].title, "demo_a.mp4");

        state.persisted.clear_history();
        assert!(state.persisted.history.is_empty());
    }
}
