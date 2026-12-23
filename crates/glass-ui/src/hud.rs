use crate::shapes::IconKind;
use crate::spring::{Spring, SpringConfig};
use crate::text::{TextAlign, TextWeight};
use player_core::{
    format_time, AppState, AudioRouting, DropZone, PlaybackMode, PlayerCommand, SlotId, SplitLayout,
};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, Default)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub fn cx(self) -> f32 {
        self.x + self.w * 0.5
    }

    pub fn cy(self) -> f32 {
        self.y + self.h * 0.5
    }

    pub fn right(self) -> f32 {
        self.x + self.w
    }

    pub fn bottom(self) -> f32 {
        self.y + self.h
    }

    pub fn contains(self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }

    pub fn expanded(self, pad: f32) -> Self {
        Self {
            x: self.x - pad,
            y: self.y - pad,
            w: self.w + pad * 2.0,
            h: self.h + pad * 2.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LibraryTab {
    History,
    Playlist,
}

/// Clean architectural matte surface (panels, dividers, underlines, badges — zero fake glass).
#[derive(Debug, Clone)]
pub struct SurfaceDraw {
    pub rect: Rect,
    pub radius: f32,
    pub fill: [f32; 4],
    pub border: Option<[f32; 4]>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HitId {
    TopDragBar,
    DrawerToggleBtn,
    PinBtn,
    AddSplitBtn,
    SwapBtn,
    LayoutBtn,
    MinimizeBtn,
    MaximizeBtn,
    CloseWindowBtn,

    PlayPause(Option<SlotId>),
    SeekBar(Option<SlotId>),
    MuteBtn(SlotId),
    VolumeBar(SlotId),
    AudioRouteBtn,
    SyncToggleBtn,
    SpeedBtn(Option<SlotId>),
    FullscreenBtn,
    CloseSlotBtn(SlotId),

    SplitDivider,

    WelcomeOpenSingle,
    WelcomeOpenDual,
    LibraryTabHistory,
    LibraryTabPlaylist,
    LibraryAddPlaylist,
    LibraryPrivacyToggle,
    LibraryClearCurrent,
    LibraryBackHome,
    LibraryCloseDrawer,
    LibraryPlayRow(usize),
    LibrarySplitRow(usize),
    LibraryDeleteRow(usize),
}

#[derive(Debug, Clone)]
pub enum HudAction {
    Command(PlayerCommand),
    OpenFileDialog { slot: SlotId, enter_split: bool },
    OpenDualFileDialog,
    AddPlaylistFileDialog,
    Minimize,
    ToggleMaximize,
    CloseWindow,
    ToggleFullscreen,
    ToggleAlwaysOnTop,
    StartWindowDrag,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DragMode {
    None,
    Seeking(Option<SlotId>),
    Volume(SlotId),
    Divider,
}

/// Architectural monochrome button styles (crisp 8px radius, zero fat blue/glass pills).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonStyle {
    /// Clean transparent icon/text button; reveals subtle flat hover wash.
    Ghost,
    /// Muted ghost (secondary utility text like "无痕" / "清空").
    MutedGhost,
    /// Crisp matte dark surface `#16181D` + 1px hairline border `#292D36`.
    MatteOutlined,
    /// Primary solid pure white `#F4F5F7` fill + obsidian `#0A0B0D` foreground.
    SolidWhite,
    /// Clean underline tab (pure white active + 2px underline below, muted inactive).
    TabActive,
    TabInactive,
    /// Subtle destructive hover (close / clear).
    Danger,
}

#[derive(Debug, Clone)]
pub struct ButtonDraw {
    pub id: HitId,
    pub rect: Rect,
    pub radius: f32,
    pub icon: Option<(IconKind, f32)>,
    pub label: Option<String>,
    pub style: ButtonStyle,
    pub font_size: f32,
    pub weight: TextWeight,
    pub icon_scale: f32,
    pub alpha: f32,
    pub text_shadow: bool,
}

#[derive(Debug, Clone)]
pub struct SeekBarDraw {
    pub slot: Option<SlotId>,
    pub rect: Rect,
    pub progress: f32,
    pub hover_t: f32,
    pub hover_frac: Option<f32>,
    pub duration_sec: f64,
    pub ab_a: Option<f32>,
    pub ab_b: Option<f32>,
    pub alpha: f32,
    pub focused: bool,
}

#[derive(Debug, Clone)]
pub struct VolumeBarDraw {
    pub slot: SlotId,
    pub rect: Rect,
    pub value: f32,
    pub muted: bool,
    pub alpha: f32,
}

#[derive(Debug, Clone)]
pub struct TextDraw {
    pub text: String,
    pub x: f32,
    pub cy: f32,
    pub size: f32,
    pub weight: TextWeight,
    pub color: [f32; 4],
    pub align: TextAlign,
    pub max_w: Option<f32>,
    pub shadow: bool,
}

#[derive(Debug, Clone)]
pub struct ListRowDraw {
    pub index: usize,
    pub rect: Rect,
    pub title: String,
    pub time_label: String,
    pub progress: Option<f32>,
    pub is_playing: bool,
    pub split_btn: Rect,
    pub delete_btn: Rect,
    pub alpha: f32,
    pub compact: bool,
}

#[derive(Debug, Default)]
pub struct HudFrame {
    /// Background matte surfaces drawn before buttons/text (drawer backdrop, drop box, dividers, toasts).
    pub surfaces: Vec<SurfaceDraw>,
    pub buttons: Vec<ButtonDraw>,
    pub seek_bars: Vec<SeekBarDraw>,
    pub volume_bars: Vec<VolumeBarDraw>,
    pub texts: Vec<TextDraw>,
    pub overlay_surfaces: Vec<SurfaceDraw>,
    pub overlay_texts: Vec<TextDraw>,
    pub list_clip: Option<Rect>,
    pub list_rows: Vec<ListRowDraw>,
    pub list_scroll_thumb: Option<Rect>,
    pub list_max_scroll: f32,
    pub hit_regions: Vec<(HitId, Rect)>,
    pub divider_rect: Option<Rect>,
    pub top_drag_rect: Option<Rect>,
    pub hud_alpha: f32,
}

pub struct HudState {
    pub mouse_x: f32,
    pub mouse_y: f32,
    pub mouse_inside: bool,
    pub last_activity: Instant,

    pub hud_vis: Spring,
    pub split_blend: Spring,
    pub split_ratio: Spring,
    pub divider_hover: Spring,
    pub seek_hover: [Spring; 2],
    pub toast_vis: Spring,

    pub drawer_open: bool,
    pub drawer_vis: Spring,
    pub library_tab: LibraryTab,
    pub list_scroll: Spring,

    pub hover_pill_x: Spring,
    pub hover_pill_y: Spring,
    pub hover_pill_w: Spring,
    pub hover_pill_h: Spring,
    pub hover_pill_a: Spring,

    pub hovered: Option<HitId>,
    pub pressed: Option<HitId>,
    drag_mode: DragMode,
    pub hovered_seek_frac: [Option<f32>; 2],

    pub toast_text: String,
    toast_until: Instant,

    pub drop_zone: Option<DropZone>,
    pub dragging_file: bool,

    pub last_click_time: Instant,
    pub last_click_pos: (f32, f32),
}

impl HudState {
    pub fn new() -> Self {
        let now = Instant::now();
        Self {
            mouse_x: 0.0,
            mouse_y: 0.0,
            mouse_inside: false,
            last_activity: now,

            hud_vis: Spring::new(1.0, SpringConfig::LIQUID),
            split_blend: Spring::new(0.0, SpringConfig::LIQUID),
            split_ratio: Spring::new(0.5, SpringConfig::SNAPPY),
            divider_hover: Spring::new(0.0, SpringConfig::SNAPPY),
            seek_hover: [
                Spring::new(0.0, SpringConfig::SNAPPY),
                Spring::new(0.0, SpringConfig::SNAPPY),
            ],
            toast_vis: Spring::new(0.0, SpringConfig::SNAPPY),

            drawer_open: false,
            drawer_vis: Spring::new(0.0, SpringConfig::LIQUID),
            library_tab: LibraryTab::History,
            list_scroll: Spring::new(0.0, SpringConfig::SNAPPY),

            hover_pill_x: Spring::new(0.0, SpringConfig::SNAPPY),
            hover_pill_y: Spring::new(0.0, SpringConfig::SNAPPY),
            hover_pill_w: Spring::new(32.0, SpringConfig::SNAPPY),
            hover_pill_h: Spring::new(32.0, SpringConfig::SNAPPY),
            hover_pill_a: Spring::new(0.0, SpringConfig::SNAPPY),

            hovered: None,
            pressed: None,
            drag_mode: DragMode::None,
            hovered_seek_frac: [None, None],

            toast_text: String::new(),
            toast_until: now,

            drop_zone: None,
            dragging_file: false,

            last_click_time: now - Duration::from_secs(10),
            last_click_pos: (0.0, 0.0),
        }
    }

    pub fn toggle_drawer(&mut self) {
        self.drawer_open = !self.drawer_open;
        self.note_activity();
    }

    pub fn show_toast(&mut self, msg: impl Into<String>) {
        self.toast_text = msg.into();
        self.toast_until = Instant::now() + Duration::from_millis(1500);
        self.toast_vis.set_target(1.0);
    }

    pub fn note_activity(&mut self) {
        self.last_activity = Instant::now();
    }

    pub fn is_dragging(&self) -> bool {
        self.drag_mode != DragMode::None
    }

    pub fn on_wheel(
        &mut self,
        delta_lines: f32,
        state: &AppState,
        width: f32,
        height: f32,
        scale: f32,
    ) -> bool {
        let frame = self.build_frame(state, width, height, scale);
        if let Some(clip) = frame.list_clip {
            if clip.expanded(24.0 * scale).contains(self.mouse_x, self.mouse_y) {
                let step = -delta_lines * 56.0 * scale;
                let next = (self.list_scroll.target + step).clamp(0.0, frame.list_max_scroll);
                self.list_scroll.set_target(next);
                self.note_activity();
                return true;
            }
        }
        false
    }

    pub fn tick(&mut self, dt: f32, state: &AppState, width: f32, height: f32, scale: f32) -> bool {
        let now = Instant::now();
        let any_playing = state.has_any_video()
            && (!state.slot(SlotId::Primary).paused
                || (state.is_split() && !state.slot(SlotId::Secondary).paused));

        if !state.has_any_video() {
            self.drawer_open = false;
        }

        let pointer_on_hud =
            self.hovered.is_some() || self.is_dragging() || self.dragging_file || self.drawer_open;
        let recently_active = now.duration_since(self.last_activity) < Duration::from_millis(2000);
        let should_show_hud = !state.has_any_video()
            || !any_playing
            || pointer_on_hud
            || (self.mouse_inside && recently_active);

        self.hud_vis.set_target(if should_show_hud { 1.0 } else { 0.0 });
        self.drawer_vis
            .set_target(if self.drawer_open && state.has_any_video() {
                1.0
            } else {
                0.0
            });
        self.split_blend
            .set_target(if state.is_split() { 1.0 } else { 0.0 });
        if state.is_split() {
            self.split_ratio.set_target(state.layout.ratio());
        } else {
            self.split_ratio.set_target(0.5);
        }

        let div_active =
            self.hovered == Some(HitId::SplitDivider) || self.drag_mode == DragMode::Divider;
        self.divider_hover
            .set_target(if div_active { 1.0 } else { 0.0 });

        for i in 0..2 {
            let slot = if i == 0 {
                SlotId::Primary
            } else {
                SlotId::Secondary
            };
            let seeking_this = match self.drag_mode {
                DragMode::Seeking(None) => i == 0,
                DragMode::Seeking(Some(s)) => s == slot,
                _ => false,
            };
            let hovering_this = match self.hovered {
                Some(HitId::SeekBar(None)) => i == 0,
                Some(HitId::SeekBar(Some(s))) => s == slot,
                _ => false,
            };
            self.seek_hover[i].set_target(if seeking_this || hovering_this {
                1.0
            } else {
                0.0
            });
        }

        if now >= self.toast_until {
            self.toast_vis.set_target(0.0);
        }

        let frame = self.build_frame(state, width, height, scale);
        let clamped_scroll = self.list_scroll.target.clamp(0.0, frame.list_max_scroll);
        if (clamped_scroll - self.list_scroll.target).abs() > 0.5 {
            self.list_scroll.set_target(clamped_scroll);
        }

        if let Some(hid) = self.hovered {
            if let Some(btn) = frame.buttons.iter().find(|b| b.id == hid) {
                if self.hover_pill_a.value < 0.05 {
                    self.hover_pill_x.snap(btn.rect.x);
                    self.hover_pill_y.snap(btn.rect.y);
                    self.hover_pill_w.snap(btn.rect.w);
                    self.hover_pill_h.snap(btn.rect.h);
                } else {
                    self.hover_pill_x.set_target(btn.rect.x);
                    self.hover_pill_y.set_target(btn.rect.y);
                    self.hover_pill_w.set_target(btn.rect.w);
                    self.hover_pill_h.set_target(btn.rect.h);
                }
                self.hover_pill_a.set_target(1.0);
            } else {
                self.hover_pill_a.set_target(0.0);
            }
        } else {
            self.hover_pill_a.set_target(0.0);
        }

        let mut animating = false;
        animating |= self.hud_vis.step(dt);
        animating |= self.drawer_vis.step(dt);
        animating |= self.list_scroll.step(dt);
        animating |= self.split_blend.step(dt);
        animating |= self.split_ratio.step(dt);
        animating |= self.divider_hover.step(dt);
        animating |= self.seek_hover[0].step(dt);
        animating |= self.seek_hover[1].step(dt);
        animating |= self.toast_vis.step(dt);
        animating |= self.hover_pill_x.step(dt);
        animating |= self.hover_pill_y.step(dt);
        animating |= self.hover_pill_w.step(dt);
        animating |= self.hover_pill_h.step(dt);
        animating |= self.hover_pill_a.step(dt);

        animating || now < self.toast_until || self.is_dragging()
    }

    pub fn should_hide_cursor(&self, state: &AppState) -> bool {
        state.has_any_video()
            && !self.drawer_open
            && self.hud_vis.value < 0.05
            && !self.is_dragging()
            && self.mouse_inside
    }

    pub fn on_cursor_moved(
        &mut self,
        x: f32,
        y: f32,
        state: &AppState,
        width: f32,
        height: f32,
        scale: f32,
    ) -> Vec<HudAction> {
        self.mouse_x = x;
        self.mouse_y = y;
        self.mouse_inside = true;
        self.note_activity();

        let mut actions = Vec::new();
        let frame = self.build_frame(state, width, height, scale);

        match self.drag_mode {
            DragMode::Divider => {
                if width > 10.0 {
                    let ratio = (x / width).clamp(0.12, 0.88);
                    actions.push(HudAction::Command(PlayerCommand::SetSplitRatio(ratio)));
                }
                return actions;
            }
            DragMode::Seeking(slot) => {
                if let Some(sb) = frame.seek_bars.iter().find(|s| s.slot == slot) {
                    let frac = ((x - sb.rect.x) / sb.rect.w.max(1.0)).clamp(0.0, 1.0);
                    let idx = slot.map(|s| s.index()).unwrap_or(0);
                    self.hovered_seek_frac[idx] = Some(frac);
                    let sec = frac as f64 * sb.duration_sec;
                    actions.push(HudAction::Command(PlayerCommand::SeekAbsolute {
                        slot,
                        seconds: sec,
                    }));
                }
                return actions;
            }
            DragMode::Volume(slot) => {
                if let Some(vb) = frame.volume_bars.iter().find(|v| v.slot == slot) {
                    let frac = ((x - vb.rect.x) / vb.rect.w.max(1.0)).clamp(0.0, 1.0);
                    actions.push(HudAction::Command(PlayerCommand::SetVolume {
                        slot,
                        volume: frac * 100.0,
                    }));
                }
                return actions;
            }
            DragMode::None => {}
        }

        self.hovered = None;
        self.hovered_seek_frac = [None, None];

        for (id, rect) in frame.hit_regions.iter().rev() {
            if rect.contains(x, y) {
                self.hovered = Some(*id);
                if let HitId::SeekBar(slot) = *id {
                    let frac = ((x - rect.x) / rect.w.max(1.0)).clamp(0.0, 1.0);
                    let idx = slot.map(|s| s.index()).unwrap_or(0);
                    self.hovered_seek_frac[idx] = Some(frac);
                }
                break;
            }
        }

        if self.dragging_file {
            self.drop_zone = Some(self.compute_drop_zone(x, width, state));
        }

        actions
    }

    pub fn compute_drop_zone(&self, x: f32, width: f32, state: &AppState) -> DropZone {
        let frac = if width > 1.0 { x / width } else { 0.5 };
        if !state.has_any_video() {
            DropZone::ReplacePrimary
        } else if !state.is_split() {
            if frac < 0.34 {
                DropZone::SplitLeft
            } else if frac > 0.66 {
                DropZone::SplitRight
            } else {
                DropZone::ReplacePrimary
            }
        } else if frac < state.layout.ratio() {
            DropZone::ReplacePrimary
        } else {
            DropZone::ReplaceSecondary
        }
    }

    pub fn on_mouse_down(
        &mut self,
        left_button: bool,
        state: &AppState,
        width: f32,
        height: f32,
        scale: f32,
    ) -> Vec<HudAction> {
        self.note_activity();
        let mut actions = Vec::new();
        let frame = self.build_frame(state, width, height, scale);

        let mut hit = None;
        for (id, rect) in frame.hit_regions.iter().rev() {
            if rect.contains(self.mouse_x, self.mouse_y) {
                hit = Some((*id, *rect));
                break;
            }
        }

        if !left_button {
            if let Some((HitId::SpeedBtn(slot), _)) = hit {
                actions.push(HudAction::Command(PlayerCommand::SetSpeed {
                    slot,
                    speed: 1.0,
                }));
            } else if let Some((HitId::LayoutBtn, _)) = hit {
                if state.is_split() {
                    actions.push(HudAction::Command(PlayerCommand::SetSplitLayout(
                        SplitLayout::Single,
                    )));
                }
            }
            return actions;
        }

        self.pressed = hit.map(|(id, _)| id);

        match hit {
            Some((HitId::SplitDivider, _)) => {
                self.drag_mode = DragMode::Divider;
            }
            Some((HitId::SeekBar(slot), rect)) => {
                self.drag_mode = DragMode::Seeking(slot);
                if let Some(sb) = frame.seek_bars.iter().find(|s| s.slot == slot) {
                    let frac = ((self.mouse_x - rect.x) / rect.w.max(1.0)).clamp(0.0, 1.0);
                    let idx = slot.map(|s| s.index()).unwrap_or(0);
                    self.hovered_seek_frac[idx] = Some(frac);
                    actions.push(HudAction::Command(PlayerCommand::SeekAbsolute {
                        slot,
                        seconds: frac as f64 * sb.duration_sec,
                    }));
                }
            }
            Some((HitId::VolumeBar(slot), rect)) => {
                self.drag_mode = DragMode::Volume(slot);
                let frac = ((self.mouse_x - rect.x) / rect.w.max(1.0)).clamp(0.0, 1.0);
                actions.push(HudAction::Command(PlayerCommand::SetVolume {
                    slot,
                    volume: frac * 100.0,
                }));
            }
            Some((HitId::TopDragBar, _)) => {
                let now = Instant::now();
                let is_dbl = now.duration_since(self.last_click_time) < Duration::from_millis(320)
                    && (self.mouse_x - self.last_click_pos.0)
                        .hypot(self.mouse_y - self.last_click_pos.1)
                        < 8.0;
                self.last_click_time = now;
                self.last_click_pos = (self.mouse_x, self.mouse_y);
                if is_dbl {
                    actions.push(HudAction::ToggleMaximize);
                } else {
                    actions.push(HudAction::StartWindowDrag);
                }
            }
            Some((id, _)) => {
                self.dispatch_button(id, state, &mut actions);
            }
            None => {
                if self.drawer_open && state.has_any_video() {
                    self.drawer_open = false;
                    return actions;
                }

                let now = Instant::now();
                let is_dbl = now.duration_since(self.last_click_time) < Duration::from_millis(300)
                    && (self.mouse_x - self.last_click_pos.0)
                        .hypot(self.mouse_y - self.last_click_pos.1)
                        < 8.0;
                self.last_click_time = now;
                self.last_click_pos = (self.mouse_x, self.mouse_y);

                if is_dbl && state.has_any_video() {
                    actions.push(HudAction::ToggleFullscreen);
                } else if state.is_split() {
                    let split_x = width * self.split_ratio.value;
                    let clicked_slot = if self.mouse_x < split_x {
                        SlotId::Primary
                    } else {
                        SlotId::Secondary
                    };
                    if state.focused_slot != clicked_slot {
                        actions.push(HudAction::Command(PlayerCommand::FocusSlot(clicked_slot)));
                    } else {
                        actions.push(HudAction::Command(PlayerCommand::TogglePlay(
                            if state.playback_mode == PlaybackMode::Synchronized {
                                None
                            } else {
                                Some(clicked_slot)
                            },
                        )));
                    }
                } else if state.has_any_video() {
                    actions.push(HudAction::Command(PlayerCommand::TogglePlay(None)));
                } else {
                    actions.push(HudAction::StartWindowDrag);
                }
            }
        }

        actions
    }

    pub fn on_mouse_up(&mut self) {
        self.pressed = None;
        self.drag_mode = DragMode::None;
    }

    fn dispatch_button(&mut self, id: HitId, state: &AppState, actions: &mut Vec<HudAction>) {
        match id {
            HitId::DrawerToggleBtn => {
                self.drawer_open = !self.drawer_open;
            }
            HitId::LibraryCloseDrawer => {
                self.drawer_open = false;
            }
            HitId::LibraryTabHistory => {
                self.library_tab = LibraryTab::History;
                self.list_scroll.snap(0.0);
            }
            HitId::LibraryTabPlaylist => {
                self.library_tab = LibraryTab::Playlist;
                self.list_scroll.snap(0.0);
            }
            HitId::LibraryAddPlaylist => {
                actions.push(HudAction::AddPlaylistFileDialog);
            }
            HitId::LibraryPrivacyToggle => {
                actions.push(HudAction::Command(PlayerCommand::ToggleRecordHistory));
            }
            HitId::LibraryClearCurrent => match self.library_tab {
                LibraryTab::History => actions.push(HudAction::Command(PlayerCommand::ClearHistory)),
                LibraryTab::Playlist => {
                    actions.push(HudAction::Command(PlayerCommand::ClearPlaylist))
                }
            },
            HitId::LibraryBackHome => {
                self.drawer_open = false;
                if state.is_split() {
                    actions.push(HudAction::Command(PlayerCommand::CloseSlot(SlotId::Secondary)));
                }
                actions.push(HudAction::Command(PlayerCommand::CloseSlot(SlotId::Primary)));
            }
            HitId::LibraryPlayRow(idx) => {
                let target_slot = if state.has_any_video() {
                    state.focused_slot
                } else {
                    SlotId::Primary
                };
                let keep_split = state.is_split();
                match self.library_tab {
                    LibraryTab::History => {
                        if let Some(entry) = state.persisted.history.get(idx) {
                            actions.push(HudAction::Command(PlayerCommand::LoadFile {
                                slot: target_slot,
                                path: entry.path.clone(),
                                enter_split: keep_split,
                            }));
                            self.drawer_open = false;
                        }
                    }
                    LibraryTab::Playlist => {
                        actions.push(HudAction::Command(PlayerCommand::PlayPlaylistIndex {
                            index: idx,
                            slot: target_slot,
                            enter_split: keep_split,
                        }));
                        self.drawer_open = false;
                    }
                }
            }
            HitId::LibrarySplitRow(idx) => {
                let path = match self.library_tab {
                    LibraryTab::History => state.persisted.history.get(idx).map(|e| e.path.clone()),
                    LibraryTab::Playlist => state.playlist.get(idx).cloned(),
                };
                if let Some(p) = path {
                    if !state.has_any_video() {
                        actions.push(HudAction::Command(PlayerCommand::LoadFile {
                            slot: SlotId::Primary,
                            path: p,
                            enter_split: false,
                        }));
                        actions.push(HudAction::OpenFileDialog {
                            slot: SlotId::Secondary,
                            enter_split: true,
                        });
                    } else {
                        let other_slot = if !state.is_split() {
                            SlotId::Secondary
                        } else {
                            state.focused_slot.other()
                        };
                        actions.push(HudAction::Command(PlayerCommand::LoadFile {
                            slot: other_slot,
                            path: p,
                            enter_split: true,
                        }));
                        self.drawer_open = false;
                    }
                }
            }
            HitId::LibraryDeleteRow(idx) => match self.library_tab {
                LibraryTab::History => {
                    actions.push(HudAction::Command(PlayerCommand::RemoveHistory(idx)))
                }
                LibraryTab::Playlist => {
                    actions.push(HudAction::Command(PlayerCommand::RemovePlaylistItem(idx)))
                }
            },

            HitId::PinBtn => actions.push(HudAction::ToggleAlwaysOnTop),
            HitId::MinimizeBtn => actions.push(HudAction::Minimize),
            HitId::MaximizeBtn => actions.push(HudAction::ToggleMaximize),
            HitId::CloseWindowBtn => actions.push(HudAction::CloseWindow),
            HitId::FullscreenBtn => actions.push(HudAction::ToggleFullscreen),
            HitId::AddSplitBtn => {
                if !state.has_any_video() {
                    actions.push(HudAction::OpenFileDialog {
                        slot: SlotId::Primary,
                        enter_split: false,
                    });
                } else if !state.is_split() {
                    actions.push(HudAction::OpenFileDialog {
                        slot: SlotId::Secondary,
                        enter_split: true,
                    });
                } else {
                    actions.push(HudAction::OpenFileDialog {
                        slot: state.focused_slot,
                        enter_split: true,
                    });
                }
            }
            HitId::SwapBtn => actions.push(HudAction::Command(PlayerCommand::SwapSlots)),
            HitId::LayoutBtn => {
                if !state.is_split() {
                    if state.slot(SlotId::Secondary).loaded {
                        actions.push(HudAction::Command(PlayerCommand::SetSplitLayout(
                            SplitLayout::SideBySide { ratio: 0.5 },
                        )));
                    } else {
                        actions.push(HudAction::OpenFileDialog {
                            slot: SlotId::Secondary,
                            enter_split: true,
                        });
                    }
                } else {
                    let next = match state.layout {
                        SplitLayout::SideBySide { ratio } => SplitLayout::Curtain { ratio },
                        SplitLayout::Curtain { ratio } => SplitLayout::SideBySide { ratio },
                        SplitLayout::Single => SplitLayout::SideBySide { ratio: 0.5 },
                    };
                    actions.push(HudAction::Command(PlayerCommand::SetSplitLayout(next)));
                }
            }
            HitId::PlayPause(slot) => {
                actions.push(HudAction::Command(PlayerCommand::TogglePlay(slot)))
            }
            HitId::MuteBtn(slot) => {
                actions.push(HudAction::Command(PlayerCommand::ToggleSlotMute(slot)))
            }
            HitId::AudioRouteBtn => {
                actions.push(HudAction::Command(PlayerCommand::CycleAudioRouting))
            }
            HitId::SyncToggleBtn => {
                actions.push(HudAction::Command(PlayerCommand::TogglePlaybackMode))
            }
            HitId::SpeedBtn(slot) => {
                actions.push(HudAction::Command(PlayerCommand::CycleSpeed(slot)))
            }
            HitId::CloseSlotBtn(slot) => {
                actions.push(HudAction::Command(PlayerCommand::CloseSlot(slot)))
            }
            HitId::WelcomeOpenSingle => actions.push(HudAction::OpenFileDialog {
                slot: SlotId::Primary,
                enter_split: false,
            }),
            HitId::WelcomeOpenDual => actions.push(HudAction::OpenDualFileDialog),
            _ => {}
        }
    }

    /// Build Cinema Minimalist & Full-Canvas Monochrome Workspace layout.
    pub fn build_frame(&self, state: &AppState, width: f32, height: f32, scale: f32) -> HudFrame {
        let s = scale.clamp(1.0, 2.5);
        let mut frame = HudFrame {
            hud_alpha: self.hud_vis.value.clamp(0.0, 1.0),
            ..Default::default()
        };

        if !state.has_any_video() {
            self.build_full_canvas_home(&mut frame, state, width, height, s);
        } else {
            self.build_cinema_playback_hud(&mut frame, state, width, height, s);
            if self.drawer_vis.value > 0.01 {
                self.build_slide_over_drawer(&mut frame, state, height, s);
            }
        }

        // Minimalist Drop Hint Badge
        if let Some(dz) = self.drop_zone {
            let hint = match dz {
                DropZone::ReplacePrimary => "松开打开视频",
                DropZone::SplitLeft => "松开在左侧分屏播放",
                DropZone::SplitRight => "松开在右侧分屏播放",
                DropZone::ReplaceSecondary => "松开替换右侧视频",
                DropZone::AddSubtitle(_) => "松开加载外挂字幕",
            };
            let cx = match dz {
                DropZone::SplitLeft => width * 0.25,
                DropZone::SplitRight | DropZone::ReplaceSecondary => width * 0.75,
                _ => width * 0.5,
            };
            let pw = 196.0 * s;
            let ph = 40.0 * s;
            let pr = Rect::new(cx - pw * 0.5, height * 0.5 - ph * 0.5, pw, ph);
            frame.overlay_surfaces.push(SurfaceDraw {
                rect: pr,
                radius: 8.0 * s,
                fill: [0.06, 0.07, 0.09, 0.92],
                border: Some([1.0, 1.0, 1.0, 0.16]),
            });
            frame.overlay_texts.push(TextDraw {
                text: hint.into(),
                x: pr.cx(),
                cy: pr.cy(),
                size: 13.0 * s,
                weight: TextWeight::Medium,
                color: [0.96, 0.97, 0.99, 1.0],
                align: TextAlign::Center,
                max_w: None,
                shadow: false,
            });
        }

        // Minimalist Matte Toast
        if self.toast_vis.value > 0.01 && !self.toast_text.is_empty() {
            let tv = self.toast_vis.value.clamp(0.0, 1.0);
            let tw = (estimate_text_width(&self.toast_text, 12.5 * s) + 28.0 * s)
                .clamp(80.0 * s, 280.0 * s);
            let th = 30.0 * s;
            let ty = 64.0 * s - (1.0 - tv) * 8.0 * s;
            let tr = Rect::new((width - tw) * 0.5, ty, tw, th);
            frame.overlay_surfaces.push(SurfaceDraw {
                rect: tr,
                radius: 7.0 * s,
                fill: [0.07, 0.08, 0.10, 0.90 * tv],
                border: Some([1.0, 1.0, 1.0, 0.11 * tv]),
            });
            frame.overlay_texts.push(TextDraw {
                text: self.toast_text.clone(),
                x: tr.cx(),
                cy: tr.cy(),
                size: 12.0 * s,
                weight: TextWeight::Medium,
                color: [0.96, 0.97, 0.99, tv],
                align: TextAlign::Center,
                max_w: None,
                shadow: false,
            });
        }

        frame
    }

    /// Full-Canvas Editorial Monochrome Home Workspace (Linear / Apple Pro Apps aesthetic).
    /// Zero centered modal popups, zero blue fog, grand breathing margins, crisp 1px hairlines.
    fn build_full_canvas_home(
        &self,
        frame: &mut HudFrame,
        state: &AppState,
        width: f32,
        height: f32,
        s: f32,
    ) {
        // 1. Bare minimal top window control strip (zero boxes!)
        let top_h = 44.0 * s;
        let wb_w = 36.0 * s;
        let wb_h = 30.0 * s;
        let right_total = 4.0 * wb_w + 14.0 * s;
        let drag_rect = Rect::new(0.0, 0.0, width - right_total, top_h + 10.0 * s);
        frame.top_drag_rect = Some(drag_rect);
        frame.hit_regions.push((HitId::TopDragBar, drag_rect));

        let mut wx = width - 14.0 * s - 4.0 * wb_w;
        let wy = 8.0 * s;
        for (id, icon, style) in [
            (
                HitId::PinBtn,
                IconKind::Pin,
                if state.always_on_top {
                    ButtonStyle::SolidWhite
                } else {
                    ButtonStyle::MutedGhost
                },
            ),
            (HitId::MinimizeBtn, IconKind::Minimize, ButtonStyle::MutedGhost),
            (HitId::MaximizeBtn, IconKind::Maximize, ButtonStyle::MutedGhost),
            (HitId::CloseWindowBtn, IconKind::Close, ButtonStyle::Danger),
        ] {
            let r = Rect::new(wx, wy, wb_w, wb_h);
            frame.buttons.push(ButtonDraw {
                id,
                rect: r,
                radius: 6.0 * s,
                icon: Some((icon, 0.0)),
                label: None,
                style,
                font_size: 11.0 * s,
                weight: TextWeight::Regular,
                icon_scale: 0.25,
                alpha: 1.0,
                text_shadow: false,
            });
            frame.hit_regions.push((id, r));
            wx += wb_w;
        }

        // 2. Expansive full-canvas container (wide margins, grand typography)
        let pad_x = (56.0 * s).min(width * 0.07);
        let content_w = (width - pad_x * 2.0).min(1040.0 * s);
        let cx0 = (width - content_w) * 0.5;
        let cx1 = cx0 + content_w;

        // Hero Header Row
        let hero_y = 66.0 * s;
        frame.texts.push(TextDraw {
            text: "EasyMV".into(),
            x: cx0,
            cy: hero_y + 16.0 * s,
            size: 30.0 * s,
            weight: TextWeight::SemiBold,
            color: [0.96, 0.97, 0.98, 1.0],
            align: TextAlign::Left,
            max_w: None,
            shadow: false,
        });
        frame.texts.push(TextDraw {
            text: "极简本地与双屏对比播放器".into(),
            x: cx0,
            cy: hero_y + 46.0 * s,
            size: 12.5 * s,
            weight: TextWeight::Regular,
            color: [0.46, 0.49, 0.54, 1.0],
            align: TextAlign::Left,
            max_w: None,
            shadow: false,
        });

        // Clean architectural right-aligned CTA buttons (8px radius, no fat ovals!)
        let btn_h = 36.0 * s;
        let btn_y = hero_y + 10.0 * s;
        let mut bx = cx1;

        let add_pl_w = 78.0 * s;
        let add_pl_r = Rect::new(bx - add_pl_w, btn_y, add_pl_w, btn_h);
        frame.buttons.push(ButtonDraw {
            id: HitId::LibraryAddPlaylist,
            rect: add_pl_r,
            radius: 7.0 * s,
            icon: None,
            label: Some("+ 列表".into()),
            style: ButtonStyle::MutedGhost,
            font_size: 12.5 * s,
            weight: TextWeight::Medium,
            icon_scale: 0.25,
            alpha: 1.0,
            text_shadow: false,
        });
        frame.hit_regions.push((HitId::LibraryAddPlaylist, add_pl_r));
        bx = add_pl_r.x - 8.0 * s;

        let dual_w = 96.0 * s;
        let dual_r = Rect::new(bx - dual_w, btn_y, dual_w, btn_h);
        frame.buttons.push(ButtonDraw {
            id: HitId::WelcomeOpenDual,
            rect: dual_r,
            radius: 7.0 * s,
            icon: None,
            label: Some("双屏对比".into()),
            style: ButtonStyle::MatteOutlined,
            font_size: 12.5 * s,
            weight: TextWeight::Medium,
            icon_scale: 0.25,
            alpha: 1.0,
            text_shadow: false,
        });
        frame.hit_regions.push((HitId::WelcomeOpenDual, dual_r));
        bx = dual_r.x - 10.0 * s;

        let open_w = 98.0 * s;
        let open_r = Rect::new(bx - open_w, btn_y, open_w, btn_h);
        frame.buttons.push(ButtonDraw {
            id: HitId::WelcomeOpenSingle,
            rect: open_r,
            radius: 7.0 * s,
            icon: None,
            label: Some("打开视频".into()),
            style: ButtonStyle::SolidWhite,
            font_size: 12.5 * s,
            weight: TextWeight::Medium,
            icon_scale: 0.25,
            alpha: 1.0,
            text_shadow: false,
        });
        frame.hit_regions.push((HitId::WelcomeOpenSingle, open_r));

        // 3. Minimalist Underline Tab Bar + Full-Width 1px Hairline Divider
        let tab_y = hero_y + 82.0 * s;
        let tab_h = 34.0 * s;
        let rule_y = tab_y + tab_h;

        // Full-width crisp 1px architectural divider
        frame.surfaces.push(SurfaceDraw {
            rect: Rect::new(cx0, rule_y, content_w, 1.0),
            radius: 0.0,
            fill: [1.0, 1.0, 1.0, 0.09],
            border: None,
        });

        let hist_lbl = format!("最近播放  {}", state.persisted.history.len());
        let pl_lbl = format!("播放列表  {}", state.playlist.len());

        let th_w = 96.0 * s;
        let th_r = Rect::new(cx0, tab_y, th_w, tab_h);
        frame.buttons.push(ButtonDraw {
            id: HitId::LibraryTabHistory,
            rect: th_r,
            radius: 6.0 * s,
            icon: None,
            label: Some(hist_lbl),
            style: if self.library_tab == LibraryTab::History {
                ButtonStyle::TabActive
            } else {
                ButtonStyle::TabInactive
            },
            font_size: 13.0 * s,
            weight: if self.library_tab == LibraryTab::History {
                TextWeight::Medium
            } else {
                TextWeight::Regular
            },
            icon_scale: 0.25,
            alpha: 1.0,
            text_shadow: false,
        });
        frame.hit_regions.push((HitId::LibraryTabHistory, th_r));

        let tp_w = 96.0 * s;
        let tp_r = Rect::new(th_r.right() + 18.0 * s, tab_y, tp_w, tab_h);
        frame.buttons.push(ButtonDraw {
            id: HitId::LibraryTabPlaylist,
            rect: tp_r,
            radius: 6.0 * s,
            icon: None,
            label: Some(pl_lbl),
            style: if self.library_tab == LibraryTab::Playlist {
                ButtonStyle::TabActive
            } else {
                ButtonStyle::TabInactive
            },
            font_size: 13.0 * s,
            weight: if self.library_tab == LibraryTab::Playlist {
                TextWeight::Medium
            } else {
                TextWeight::Regular
            },
            icon_scale: 0.25,
            alpha: 1.0,
            text_shadow: false,
        });
        frame.hit_regions.push((HitId::LibraryTabPlaylist, tp_r));

        // Right-aligned quiet utilities: [无痕] [清空]
        let clr_r = Rect::new(cx1 - 48.0 * s, tab_y + 3.0 * s, 48.0 * s, 28.0 * s);
        frame.buttons.push(ButtonDraw {
            id: HitId::LibraryClearCurrent,
            rect: clr_r,
            radius: 6.0 * s,
            icon: None,
            label: Some("清空".into()),
            style: ButtonStyle::Danger,
            font_size: 12.0 * s,
            weight: TextWeight::Regular,
            icon_scale: 0.25,
            alpha: 1.0,
            text_shadow: false,
        });
        frame.hit_regions.push((HitId::LibraryClearCurrent, clr_r));

        let is_incognito = !state.persisted.record_history;
        let priv_w = if is_incognito { 68.0 * s } else { 54.0 * s };
        let priv_r = Rect::new(clr_r.x - 8.0 * s - priv_w, tab_y + 3.0 * s, priv_w, 28.0 * s);
        frame.buttons.push(ButtonDraw {
            id: HitId::LibraryPrivacyToggle,
            rect: priv_r,
            radius: 6.0 * s,
            icon: None,
            label: Some(if is_incognito { "无痕中" } else { "无痕" }.into()),
            style: if is_incognito {
                ButtonStyle::SolidWhite
            } else {
                ButtonStyle::MutedGhost
            },
            font_size: 12.0 * s,
            weight: if is_incognito {
                TextWeight::Medium
            } else {
                TextWeight::Regular
            },
            icon_scale: 0.25,
            alpha: 1.0,
            text_shadow: false,
        });
        frame.hit_regions.push((HitId::LibraryPrivacyToggle, priv_r));

        // 4. Workspace Content Area (Editorial Rows OR Calm Minimalist Drop Frame)
        let body_y = rule_y + 14.0 * s;
        let body_h = (height - body_y - 36.0 * s).max(120.0 * s);
        let list_rect = Rect::new(cx0, body_y, content_w, body_h);

        let item_count = match self.library_tab {
            LibraryTab::History => state.persisted.history.len(),
            LibraryTab::Playlist => state.playlist.len(),
        };

        if item_count == 0 {
            frame.list_clip = Some(list_rect);
            frame.list_max_scroll = 0.0;

            let drop_h = body_h.min(340.0 * s);
            let drop_box = Rect::new(cx0, body_y + 10.0 * s, content_w, drop_h);
            frame.surfaces.push(SurfaceDraw {
                rect: drop_box,
                radius: 12.0 * s,
                fill: [0.055, 0.060, 0.072, 1.0],
                border: Some([1.0, 1.0, 1.0, 0.07]),
            });

            let (title_msg, sub_msg) = match self.library_tab {
                LibraryTab::History => (
                    "拖入视频即可开始播放",
                    "将第二个视频拖到左右边缘直接进入双屏对比 · 绝不自动扫描磁盘",
                ),
                LibraryTab::Playlist => (
                    "播放列表为空",
                    "点击右上角「+ 列表」手动添加视频，支持快捷键 N / P 顺序切集",
                ),
            };
            frame.texts.push(TextDraw {
                text: title_msg.into(),
                x: drop_box.cx(),
                cy: drop_box.cy() - 12.0 * s,
                size: 15.5 * s,
                weight: TextWeight::Medium,
                color: [0.88, 0.90, 0.94, 1.0],
                align: TextAlign::Center,
                max_w: Some(content_w - 48.0 * s),
                shadow: false,
            });
            frame.texts.push(TextDraw {
                text: sub_msg.into(),
                x: drop_box.cx(),
                cy: drop_box.cy() + 18.0 * s,
                size: 12.5 * s,
                weight: TextWeight::Regular,
                color: [0.44, 0.47, 0.53, 1.0],
                align: TextAlign::Center,
                max_w: Some(content_w - 48.0 * s),
                shadow: false,
            });
        } else {
            self.populate_editorial_list(frame, state, list_rect, s, 1.0, false);
        }
    }

    /// Zero-Box Cinema Minimalist Playback HUD floating directly over filmic top/bottom scrims.
    fn build_cinema_playback_hud(
        &self,
        frame: &mut HudFrame,
        state: &AppState,
        width: f32,
        height: f32,
        s: f32,
    ) {
        let vis = frame.hud_alpha;
        let top_slide = (1.0 - vis) * -10.0 * s;
        let bot_slide = (1.0 - vis) * 14.0 * s;

        // 1. Minimalist Split Divider Handle (only appears cleanly when hovered/dragged)
        if state.is_split() && self.split_blend.value > 0.25 {
            let split_x = width * self.split_ratio.value;
            let dh = self.divider_hover.value;
            let hit_rect = Rect::new(split_x - 14.0 * s, 54.0 * s, 28.0 * s, height - 150.0 * s);
            frame.divider_rect = Some(hit_rect);
            frame.hit_regions.push((HitId::SplitDivider, hit_rect));

            let handle_a = ((vis * 0.45).max(dh)) * self.split_blend.value;
            if handle_a > 0.02 {
                let hw = (4.0 + 3.0 * dh) * s;
                let hh = (34.0 + 12.0 * dh) * s;
                frame.surfaces.push(SurfaceDraw {
                    rect: Rect::new(split_x - hw * 0.5, height * 0.5 - hh * 0.5, hw, hh),
                    radius: hw * 0.5,
                    fill: [0.96, 0.97, 0.99, (0.55 + 0.40 * dh) * handle_a],
                    border: None,
                });
            }
        }

        if vis <= 0.01 {
            return;
        }

        // 2. Top Bare Cinema Bar (zero pill frames — direct over smooth dark scrim!)
        let pad_x = 22.0 * s;
        let bar_y = 14.0 * s + top_slide;
        let bh = 30.0 * s;

        // Right window controls: [Pin] [+] [—] [□] [×]
        let wb = 32.0 * s;
        let right_total = 5.0 * wb + pad_x;
        let drag_rect = Rect::new(0.0, 0.0, width - right_total, 54.0 * s);
        frame.top_drag_rect = Some(drag_rect);
        frame.hit_regions.push((HitId::TopDragBar, drag_rect));

        // Left: [≡] Drawer toggle + Clean SemiBold Title
        let drawer_r = Rect::new(pad_x, bar_y, 30.0 * s, bh);
        frame.buttons.push(ButtonDraw {
            id: HitId::DrawerToggleBtn,
            rect: drawer_r,
            radius: 6.0 * s,
            icon: Some((IconKind::List, 0.0)),
            label: None,
            style: if self.drawer_open {
                ButtonStyle::SolidWhite
            } else {
                ButtonStyle::Ghost
            },
            font_size: 11.0 * s,
            weight: TextWeight::Regular,
            icon_scale: 0.28,
            alpha: vis,
            text_shadow: true,
        });
        frame.hit_regions.push((HitId::DrawerToggleBtn, drawer_r));

        let title_text = if state.is_split() {
            format!(
                "{}  /  {}",
                truncate_name(&state.slot(SlotId::Primary).display_name(), 18),
                truncate_name(&state.slot(SlotId::Secondary).display_name(), 18),
            )
        } else {
            truncate_name(&state.slot(SlotId::Primary).display_name(), 54)
        };

        let center_split_w = if state.is_split() { 266.0 * s } else { 0.0 };
        let title_x = drawer_r.right() + 10.0 * s;
        let title_max_w = if state.is_split() {
            ((width - center_split_w) * 0.5 - title_x - 16.0 * s).max(80.0 * s)
        } else {
            (width - right_total - title_x - 16.0 * s).max(120.0 * s)
        };
        frame.texts.push(TextDraw {
            text: title_text,
            x: title_x,
            cy: drawer_r.cy(),
            size: 13.5 * s,
            weight: TextWeight::Medium,
            color: [0.96, 0.97, 0.99, vis * 0.94],
            align: TextAlign::Left,
            max_w: Some(title_max_w),
            shadow: true,
        });

        // Top-Center Restrained Split Control Bar (only in split mode; sharp 8px matte dark bar)
        if state.is_split() {
            let ch = 32.0 * s;
            let cr = Rect::new((width - center_split_w) * 0.5, bar_y - 1.0 * s, center_split_w, ch);
            frame.surfaces.push(SurfaceDraw {
                rect: cr,
                radius: 8.0 * s,
                fill: [0.06, 0.07, 0.09, 0.80 * vis],
                border: Some([1.0, 1.0, 1.0, 0.11 * vis]),
            });

            let mut cx = cr.x + 5.0 * s;
            let cy = cr.y + 3.0 * s;
            let cbh = 26.0 * s;

            let is_sync = state.playback_mode == PlaybackMode::Synchronized;
            let sync_r = Rect::new(cx, cy, 48.0 * s, cbh);
            frame.buttons.push(ButtonDraw {
                id: HitId::SyncToggleBtn,
                rect: sync_r,
                radius: 5.5 * s,
                icon: None,
                label: Some(if is_sync { "同步" } else { "独立" }.into()),
                style: if is_sync {
                    ButtonStyle::SolidWhite
                } else {
                    ButtonStyle::Ghost
                },
                font_size: 11.5 * s,
                weight: TextWeight::Medium,
                icon_scale: 0.26,
                alpha: vis,
                text_shadow: false,
            });
            frame.hit_regions.push((HitId::SyncToggleBtn, sync_r));
            cx = sync_r.right() + 5.0 * s;

            // Hairline vertical separator
            frame.surfaces.push(SurfaceDraw {
                rect: Rect::new(cx, cy + 5.0 * s, 1.0, cbh - 10.0 * s),
                radius: 0.0,
                fill: [1.0, 1.0, 1.0, 0.12 * vis],
                border: None,
            });
            cx += 6.0 * s;

            // L / R direct audio multi-select buttons
            for (slot, lbl) in [(SlotId::Primary, "L"), (SlotId::Secondary, "R")] {
                let on = !state.effective_muted(slot);
                let r = Rect::new(cx, cy + 1.0 * s, 24.0 * s, 24.0 * s);
                frame.buttons.push(ButtonDraw {
                    id: HitId::MuteBtn(slot),
                    rect: r,
                    radius: 5.0 * s,
                    icon: None,
                    label: Some(lbl.into()),
                    style: if on {
                        ButtonStyle::SolidWhite
                    } else {
                        ButtonStyle::MutedGhost
                    },
                    font_size: 11.0 * s,
                    weight: TextWeight::Medium,
                    icon_scale: 0.25,
                    alpha: vis,
                    text_shadow: false,
                });
                frame.hit_regions.push((HitId::MuteBtn(slot), r));
                cx = r.right() + 3.0 * s;
            }
            cx += 2.0 * s;

            // Audio Routing cycle label
            let ar_r = Rect::new(cx, cy, 42.0 * s, cbh);
            frame.buttons.push(ButtonDraw {
                id: HitId::AudioRouteBtn,
                rect: ar_r,
                radius: 5.5 * s,
                icon: None,
                label: Some(state.audio_routing.short_label().into()),
                style: if state.audio_routing != AudioRouting::MuteAll {
                    ButtonStyle::Ghost
                } else {
                    ButtonStyle::MutedGhost
                },
                font_size: 11.5 * s,
                weight: TextWeight::Regular,
                icon_scale: 0.25,
                alpha: vis,
                text_shadow: false,
            });
            frame.hit_regions.push((HitId::AudioRouteBtn, ar_r));
            cx = ar_r.right() + 5.0 * s;

            // Separator
            frame.surfaces.push(SurfaceDraw {
                rect: Rect::new(cx, cy + 5.0 * s, 1.0, cbh - 10.0 * s),
                radius: 0.0,
                fill: [1.0, 1.0, 1.0, 0.12 * vis],
                border: None,
            });
            cx += 5.0 * s;

            // Side-by-Side <-> Curtain toggle
            let is_curtain = matches!(state.layout, SplitLayout::Curtain { .. });
            let lay_r = Rect::new(cx, cy, 28.0 * s, cbh);
            frame.buttons.push(ButtonDraw {
                id: HitId::LayoutBtn,
                rect: lay_r,
                radius: 5.5 * s,
                icon: Some((
                    if is_curtain {
                        IconKind::SplitCurtain
                    } else {
                        IconKind::SplitSideBySide
                    },
                    0.0,
                )),
                label: None,
                style: if is_curtain {
                    ButtonStyle::SolidWhite
                } else {
                    ButtonStyle::Ghost
                },
                font_size: 11.0 * s,
                weight: TextWeight::Regular,
                icon_scale: 0.29,
                alpha: vis,
                text_shadow: false,
            });
            frame.hit_regions.push((HitId::LayoutBtn, lay_r));
            cx = lay_r.right() + 3.0 * s;

            // Swap sides
            let sw_r = Rect::new(cx, cy, 28.0 * s, cbh);
            frame.buttons.push(ButtonDraw {
                id: HitId::SwapBtn,
                rect: sw_r,
                radius: 5.5 * s,
                icon: Some((IconKind::Swap, 0.0)),
                label: None,
                style: ButtonStyle::Ghost,
                font_size: 11.0 * s,
                weight: TextWeight::Regular,
                icon_scale: 0.28,
                alpha: vis,
                text_shadow: false,
            });
            frame.hit_regions.push((HitId::SwapBtn, sw_r));
        }

        // Right bare window icons
        let mut wx = width - pad_x - 5.0 * wb;
        for (id, icon, style) in [
            (
                HitId::PinBtn,
                IconKind::Pin,
                if state.always_on_top {
                    ButtonStyle::SolidWhite
                } else {
                    ButtonStyle::Ghost
                },
            ),
            (HitId::AddSplitBtn, IconKind::Plus, ButtonStyle::Ghost),
            (HitId::MinimizeBtn, IconKind::Minimize, ButtonStyle::Ghost),
            (HitId::MaximizeBtn, IconKind::Maximize, ButtonStyle::Ghost),
            (HitId::CloseWindowBtn, IconKind::Close, ButtonStyle::Danger),
        ] {
            let r = Rect::new(wx, bar_y, wb, bh);
            frame.buttons.push(ButtonDraw {
                id,
                rect: r,
                radius: 6.0 * s,
                icon: Some((icon, 0.0)),
                label: None,
                style,
                font_size: 11.0 * s,
                weight: TextWeight::Regular,
                icon_scale: 0.26,
                alpha: vis,
                text_shadow: true,
            });
            frame.hit_regions.push((id, r));
            wx += wb;
        }

        // 3. Bottom Bare Cinema Controls (Edge-to-Edge Scrubber + Airy Row — ZERO boxes!)
        if !state.is_split() || state.playback_mode == PlaybackMode::Synchronized {
            self.build_cinema_bottom_unified(frame, state, width, height, s, vis, bot_slide);
        } else {
            self.build_cinema_bottom_independent(frame, state, width, height, s, vis, bot_slide);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn build_cinema_bottom_unified(
        &self,
        frame: &mut HudFrame,
        state: &AppState,
        width: f32,
        height: f32,
        s: f32,
        vis: f32,
        bot_slide: f32,
    ) {
        let is_split = state.is_split();
        let ref_slot = if is_split {
            state.focused_slot
        } else {
            SlotId::Primary
        };
        let slot_st = state.slot(ref_slot);
        let target_slot = if is_split { None } else { Some(SlotId::Primary) };

        let pad_x = 28.0 * s;
        let seek_y = height - 68.0 * s + bot_slide;
        let seek_rect = Rect::new(pad_x, seek_y, (width - pad_x * 2.0).max(120.0 * s), 18.0 * s);

        let hover_t = self.seek_hover[0].value;
        if let Some(frac) = self.hovered_seek_frac[0] {
            if hover_t > 0.05 && slot_st.duration_sec > 0.0 {
                let bx = (seek_rect.x + seek_rect.w * frac)
                    .clamp(pad_x + 30.0 * s, width - pad_x - 30.0 * s);
                let bw = 58.0 * s;
                let bh = 24.0 * s;
                let by = seek_rect.y - bh - 6.0 * s + (1.0 - hover_t) * 6.0 * s;
                let bubble = Rect::new(bx - bw * 0.5, by, bw, bh);
                frame.overlay_surfaces.push(SurfaceDraw {
                    rect: bubble,
                    radius: 6.0 * s,
                    fill: [0.06, 0.07, 0.09, 0.92 * vis * hover_t],
                    border: Some([1.0, 1.0, 1.0, 0.14 * vis * hover_t]),
                });
                frame.overlay_texts.push(TextDraw {
                    text: format_time(frac as f64 * slot_st.duration_sec),
                    x: bubble.cx(),
                    cy: bubble.cy(),
                    size: 11.5 * s,
                    weight: TextWeight::Medium,
                    color: [1.0, 1.0, 1.0, vis * hover_t],
                    align: TextAlign::Center,
                    max_w: None,
                    shadow: false,
                });
            }
        }

        let (ab_a, ab_b) = match slot_st.ab_loop {
            Some(ab) if slot_st.duration_sec > 0.0 => (
                Some((ab.a_sec / slot_st.duration_sec) as f32),
                ab.b_sec.map(|b| (b / slot_st.duration_sec) as f32),
            ),
            _ => (None, None),
        };
        frame.seek_bars.push(SeekBarDraw {
            slot: target_slot,
            rect: seek_rect,
            progress: slot_st.progress(),
            hover_t,
            hover_frac: self.hovered_seek_frac[0],
            duration_sec: slot_st.duration_sec,
            ab_a,
            ab_b,
            alpha: vis,
            focused: true,
        });
        frame
            .hit_regions
            .push((HitId::SeekBar(target_slot), seek_rect.expanded(5.0 * s)));

        // Spacious single control row directly under full-width scrubber
        let row_y = height - 46.0 * s + bot_slide;
        let bh = 32.0 * s;

        let play_r = Rect::new(pad_x - 6.0 * s, row_y, 34.0 * s, bh);
        frame.buttons.push(ButtonDraw {
            id: HitId::PlayPause(target_slot),
            rect: play_r,
            radius: 6.0 * s,
            icon: Some((
                if slot_st.paused {
                    IconKind::Play
                } else {
                    IconKind::Pause
                },
                0.0,
            )),
            label: None,
            style: ButtonStyle::Ghost,
            font_size: 12.0 * s,
            weight: TextWeight::Regular,
            icon_scale: 0.31,
            alpha: vis,
            text_shadow: true,
        });
        frame.hit_regions.push((HitId::PlayPause(target_slot), play_r));

        // Volume cluster right next to play (clean YouTube / Apple TV rhythm!)
        let eff_muted = state.effective_muted(ref_slot);
        let spk_lvl = if eff_muted || slot_st.volume <= 0.5 {
            0.0
        } else if slot_st.volume < 50.0 {
            1.0
        } else {
            2.0
        };
        let spk_r = Rect::new(play_r.right() + 6.0 * s, row_y, 32.0 * s, bh);
        frame.buttons.push(ButtonDraw {
            id: HitId::MuteBtn(ref_slot),
            rect: spk_r,
            radius: 6.0 * s,
            icon: Some((IconKind::Speaker, spk_lvl)),
            label: None,
            style: ButtonStyle::Ghost,
            font_size: 11.5 * s,
            weight: TextWeight::Regular,
            icon_scale: 0.29,
            alpha: vis,
            text_shadow: true,
        });
        frame.hit_regions.push((HitId::MuteBtn(ref_slot), spk_r));

        let vol_r = Rect::new(spk_r.right() + 4.0 * s, row_y + 8.0 * s, 68.0 * s, 16.0 * s);
        frame.volume_bars.push(VolumeBarDraw {
            slot: ref_slot,
            rect: vol_r,
            value: (slot_st.volume / 100.0).clamp(0.0, 1.0),
            muted: eff_muted,
            alpha: vis,
        });
        frame
            .hit_regions
            .push((HitId::VolumeBar(ref_slot), vol_r.expanded(4.0 * s)));

        // Crisp tabular timestamp
        let pos_str = format_time(slot_st.position_sec);
        let dur_str = format!(" / {}", format_time(slot_st.duration_sec));
        let tx = vol_r.right() + 18.0 * s;
        frame.texts.push(TextDraw {
            text: pos_str.clone(),
            x: tx,
            cy: play_r.cy(),
            size: 12.5 * s,
            weight: TextWeight::Medium,
            color: [0.97, 0.98, 1.0, vis * 0.94],
            align: TextAlign::Left,
            max_w: None,
            shadow: true,
        });
        frame.texts.push(TextDraw {
            text: dur_str,
            x: tx + estimate_text_width(&pos_str, 12.5 * s) + 2.0 * s,
            cy: play_r.cy(),
            size: 12.5 * s,
            weight: TextWeight::Regular,
            color: [1.0, 1.0, 1.0, vis * 0.52],
            align: TextAlign::Left,
            max_w: None,
            shadow: true,
        });

        // Right-aligned utilities: [Speed] [Split (single only)] [Fullscreen]
        let mut rx = width - pad_x + 4.0 * s;

        let fs_r = Rect::new(rx - 34.0 * s, row_y, 34.0 * s, bh);
        frame.buttons.push(ButtonDraw {
            id: HitId::FullscreenBtn,
            rect: fs_r,
            radius: 6.0 * s,
            icon: Some((IconKind::Fullscreen, 0.0)),
            label: None,
            style: ButtonStyle::Ghost,
            font_size: 11.5 * s,
            weight: TextWeight::Regular,
            icon_scale: 0.28,
            alpha: vis,
            text_shadow: true,
        });
        frame.hit_regions.push((HitId::FullscreenBtn, fs_r));
        rx = fs_r.x - 6.0 * s;

        if !is_split {
            let lay_r = Rect::new(rx - 34.0 * s, row_y, 34.0 * s, bh);
            frame.buttons.push(ButtonDraw {
                id: HitId::LayoutBtn,
                rect: lay_r,
                radius: 6.0 * s,
                icon: Some((IconKind::SplitSideBySide, 0.0)),
                label: None,
                style: ButtonStyle::Ghost,
                font_size: 11.5 * s,
                weight: TextWeight::Regular,
                icon_scale: 0.29,
                alpha: vis,
                text_shadow: true,
            });
            frame.hit_regions.push((HitId::LayoutBtn, lay_r));
            rx = lay_r.x - 6.0 * s;
        }

        let spd_w = 46.0 * s;
        let spd_r = Rect::new(rx - spd_w, row_y, spd_w, bh);
        frame.buttons.push(ButtonDraw {
            id: HitId::SpeedBtn(target_slot),
            rect: spd_r,
            radius: 6.0 * s,
            icon: None,
            label: Some(format!("{:.2}x", slot_st.speed).replace(".00", ".0")),
            style: if (slot_st.speed - 1.0).abs() > 0.02 {
                ButtonStyle::SolidWhite
            } else {
                ButtonStyle::Ghost
            },
            font_size: 12.0 * s,
            weight: TextWeight::Medium,
            icon_scale: 0.26,
            alpha: vis,
            text_shadow: true,
        });
        frame.hit_regions.push((HitId::SpeedBtn(target_slot), spd_r));
    }

    #[allow(clippy::too_many_arguments)]
    fn build_cinema_bottom_independent(
        &self,
        frame: &mut HudFrame,
        state: &AppState,
        width: f32,
        height: f32,
        s: f32,
        vis: f32,
        bot_slide: f32,
    ) {
        let split_x = width * self.split_ratio.value;
        let seek_y = height - 66.0 * s + bot_slide;
        let row_y = height - 45.0 * s + bot_slide;
        let bh = 30.0 * s;

        let panes = [
            (22.0 * s, (split_x - 16.0 * s).max(160.0 * s)),
            ((split_x + 16.0 * s).min(width - 160.0 * s), width - 22.0 * s),
        ];

        for (idx, slot) in [SlotId::Primary, SlotId::Secondary].into_iter().enumerate() {
            let (pmin, pmax) = panes[idx];
            let pw = (pmax - pmin).max(120.0 * s);
            let slot_st = state.slot(slot);
            let focused = state.focused_slot == slot;
            let pa = vis * if focused { 1.0 } else { 0.72 };

            let seek_rect = Rect::new(pmin, seek_y, pw, 16.0 * s);
            let hover_t = self.seek_hover[idx].value;

            if let Some(frac) = self.hovered_seek_frac[idx] {
                if hover_t > 0.05 && slot_st.duration_sec > 0.0 {
                    let bx = (seek_rect.x + seek_rect.w * frac)
                        .clamp(pmin + 28.0 * s, pmax - 28.0 * s);
                    let bw = 54.0 * s;
                    let bbh = 22.0 * s;
                    let bubble = Rect::new(
                        bx - bw * 0.5,
                        seek_rect.y - bbh - 5.0 * s + (1.0 - hover_t) * 6.0 * s,
                        bw,
                        bbh,
                    );
                    frame.overlay_surfaces.push(SurfaceDraw {
                        rect: bubble,
                        radius: 5.0 * s,
                        fill: [0.06, 0.07, 0.09, 0.92 * vis * hover_t],
                        border: Some([1.0, 1.0, 1.0, 0.14 * vis * hover_t]),
                    });
                    frame.overlay_texts.push(TextDraw {
                        text: format_time(frac as f64 * slot_st.duration_sec),
                        x: bubble.cx(),
                        cy: bubble.cy(),
                        size: 11.0 * s,
                        weight: TextWeight::Medium,
                        color: [1.0, 1.0, 1.0, vis * hover_t],
                        align: TextAlign::Center,
                        max_w: None,
                        shadow: false,
                    });
                }
            }

            frame.seek_bars.push(SeekBarDraw {
                slot: Some(slot),
                rect: seek_rect,
                progress: slot_st.progress(),
                hover_t,
                hover_frac: self.hovered_seek_frac[idx],
                duration_sec: slot_st.duration_sec,
                ab_a: None,
                ab_b: None,
                alpha: pa,
                focused,
            });
            frame
                .hit_regions
                .push((HitId::SeekBar(Some(slot)), seek_rect.expanded(5.0 * s)));

            // Left: Play + Time
            let play_r = Rect::new(pmin - 4.0 * s, row_y, 30.0 * s, bh);
            frame.buttons.push(ButtonDraw {
                id: HitId::PlayPause(Some(slot)),
                rect: play_r,
                radius: 6.0 * s,
                icon: Some((
                    if slot_st.paused {
                        IconKind::Play
                    } else {
                        IconKind::Pause
                    },
                    0.0,
                )),
                label: None,
                style: ButtonStyle::Ghost,
                font_size: 11.5 * s,
                weight: TextWeight::Regular,
                icon_scale: 0.30,
                alpha: pa,
                text_shadow: true,
            });
            frame
                .hit_regions
                .push((HitId::PlayPause(Some(slot)), play_r));

            frame.texts.push(TextDraw {
                text: format!(
                    "{} / {}",
                    format_time(slot_st.position_sec),
                    format_time(slot_st.duration_sec)
                ),
                x: play_r.right() + 6.0 * s,
                cy: play_r.cy(),
                size: 11.5 * s,
                weight: TextWeight::Regular,
                color: [1.0, 1.0, 1.0, pa * 0.85],
                align: TextAlign::Left,
                max_w: Some((pw - 140.0 * s).max(50.0 * s)),
                shadow: true,
            });

            // Right: Speaker + Speed + Close pane
            let mut rx = pmax + 4.0 * s;
            let cls_r = Rect::new(rx - 28.0 * s, row_y, 28.0 * s, bh);
            frame.buttons.push(ButtonDraw {
                id: HitId::CloseSlotBtn(slot),
                rect: cls_r,
                radius: 6.0 * s,
                icon: Some((IconKind::Close, 0.0)),
                label: None,
                style: ButtonStyle::Danger,
                font_size: 11.0 * s,
                weight: TextWeight::Regular,
                icon_scale: 0.25,
                alpha: pa,
                text_shadow: true,
            });
            frame.hit_regions.push((HitId::CloseSlotBtn(slot), cls_r));
            rx = cls_r.x - 4.0 * s;

            let spd_r = Rect::new(rx - 42.0 * s, row_y, 42.0 * s, bh);
            frame.buttons.push(ButtonDraw {
                id: HitId::SpeedBtn(Some(slot)),
                rect: spd_r,
                radius: 6.0 * s,
                icon: None,
                label: Some(format!("{:.2}x", slot_st.speed).replace(".00", ".0")),
                style: if (slot_st.speed - 1.0).abs() > 0.02 {
                    ButtonStyle::SolidWhite
                } else {
                    ButtonStyle::Ghost
                },
                font_size: 11.5 * s,
                weight: TextWeight::Medium,
                icon_scale: 0.26,
                alpha: pa,
                text_shadow: true,
            });
            frame.hit_regions.push((HitId::SpeedBtn(Some(slot)), spd_r));
            rx = spd_r.x - 4.0 * s;

            let eff_muted = state.effective_muted(slot);
            let spk_r = Rect::new(rx - 28.0 * s, row_y, 28.0 * s, bh);
            frame.buttons.push(ButtonDraw {
                id: HitId::MuteBtn(slot),
                rect: spk_r,
                radius: 6.0 * s,
                icon: Some((IconKind::Speaker, if eff_muted { 0.0 } else { 2.0 })),
                label: None,
                style: if !eff_muted {
                    ButtonStyle::SolidWhite
                } else {
                    ButtonStyle::MutedGhost
                },
                font_size: 11.0 * s,
                weight: TextWeight::Regular,
                icon_scale: 0.27,
                alpha: pa,
                text_shadow: false,
            });
            frame.hit_regions.push((HitId::MuteBtn(slot), spk_r));
        }
    }

    /// Architectural Full-Height Matte Obsidian Slide-Over Drawer (key 'H' or Top-Left `≡`).
    fn build_slide_over_drawer(&self, frame: &mut HudFrame, state: &AppState, height: f32, s: f32) {
        let dv = self.drawer_vis.value.clamp(0.0, 1.0);
        let dw = 352.0 * s;
        let dx = -(1.0 - dv) * dw;
        let drawer = Rect::new(dx, 0.0, dw, height);

        // Full-height matte dark surface + crisp 1px right border
        frame.surfaces.push(SurfaceDraw {
            rect: drawer,
            radius: 0.0,
            fill: [0.047, 0.051, 0.062, 0.95 * dv],
            border: None,
        });
        frame.surfaces.push(SurfaceDraw {
            rect: Rect::new(drawer.right() - 1.0, 0.0, 1.0, height),
            radius: 0.0,
            fill: [1.0, 1.0, 1.0, 0.09 * dv],
            border: None,
        });

        let pad = 20.0 * s;
        let top_y = 18.0 * s;
        let bh = 30.0 * s;

        // Drawer header tabs + [+] + [×]
        let th_r = Rect::new(drawer.x + pad, top_y, 70.0 * s, bh);
        frame.buttons.push(ButtonDraw {
            id: HitId::LibraryTabHistory,
            rect: th_r,
            radius: 5.0 * s,
            icon: None,
            label: Some(format!("历史 {}", state.persisted.history.len())),
            style: if self.library_tab == LibraryTab::History {
                ButtonStyle::TabActive
            } else {
                ButtonStyle::TabInactive
            },
            font_size: 12.5 * s,
            weight: TextWeight::Medium,
            icon_scale: 0.25,
            alpha: dv,
            text_shadow: false,
        });
        frame.hit_regions.push((HitId::LibraryTabHistory, th_r));

        let tp_r = Rect::new(th_r.right() + 12.0 * s, top_y, 70.0 * s, bh);
        frame.buttons.push(ButtonDraw {
            id: HitId::LibraryTabPlaylist,
            rect: tp_r,
            radius: 5.0 * s,
            icon: None,
            label: Some(format!("列表 {}", state.playlist.len())),
            style: if self.library_tab == LibraryTab::Playlist {
                ButtonStyle::TabActive
            } else {
                ButtonStyle::TabInactive
            },
            font_size: 12.5 * s,
            weight: TextWeight::Medium,
            icon_scale: 0.25,
            alpha: dv,
            text_shadow: false,
        });
        frame.hit_regions.push((HitId::LibraryTabPlaylist, tp_r));

        let cls_r = Rect::new(drawer.right() - pad - 28.0 * s, top_y, 28.0 * s, bh);
        frame.buttons.push(ButtonDraw {
            id: HitId::LibraryCloseDrawer,
            rect: cls_r,
            radius: 6.0 * s,
            icon: Some((IconKind::Close, 0.0)),
            label: None,
            style: ButtonStyle::MutedGhost,
            font_size: 11.0 * s,
            weight: TextWeight::Regular,
            icon_scale: 0.26,
            alpha: dv,
            text_shadow: false,
        });
        frame.hit_regions.push((HitId::LibraryCloseDrawer, cls_r));

        let add_r = Rect::new(cls_r.x - 4.0 * s - 28.0 * s, top_y, 28.0 * s, bh);
        frame.buttons.push(ButtonDraw {
            id: HitId::LibraryAddPlaylist,
            rect: add_r,
            radius: 6.0 * s,
            icon: Some((IconKind::Plus, 0.0)),
            label: None,
            style: ButtonStyle::MutedGhost,
            font_size: 11.0 * s,
            weight: TextWeight::Regular,
            icon_scale: 0.26,
            alpha: dv,
            text_shadow: false,
        });
        frame.hit_regions.push((HitId::LibraryAddPlaylist, add_r));

        // Crisp 1px divider below header tabs
        let hdr_rule_y = top_y + bh + 4.0 * s;
        frame.surfaces.push(SurfaceDraw {
            rect: Rect::new(drawer.x + pad, hdr_rule_y, drawer.w - pad * 2.0, 1.0),
            radius: 0.0,
            fill: [1.0, 1.0, 1.0, 0.08 * dv],
            border: None,
        });

        // Footer bar with 1px top hairline: [回首页]  [无痕] [清空]
        let foot_h = 48.0 * s;
        let foot_top = drawer.bottom() - foot_h;
        frame.surfaces.push(SurfaceDraw {
            rect: Rect::new(drawer.x + pad, foot_top, drawer.w - pad * 2.0, 1.0),
            radius: 0.0,
            fill: [1.0, 1.0, 1.0, 0.08 * dv],
            border: None,
        });

        let fy = foot_top + 10.0 * s;
        let fbh = 28.0 * s;
        let home_r = Rect::new(drawer.x + pad, fy, 60.0 * s, fbh);
        frame.buttons.push(ButtonDraw {
            id: HitId::LibraryBackHome,
            rect: home_r,
            radius: 6.0 * s,
            icon: None,
            label: Some("回首页".into()),
            style: ButtonStyle::Ghost,
            font_size: 12.0 * s,
            weight: TextWeight::Medium,
            icon_scale: 0.25,
            alpha: dv,
            text_shadow: false,
        });
        frame.hit_regions.push((HitId::LibraryBackHome, home_r));

        let clr_r = Rect::new(drawer.right() - pad - 44.0 * s, fy, 44.0 * s, fbh);
        frame.buttons.push(ButtonDraw {
            id: HitId::LibraryClearCurrent,
            rect: clr_r,
            radius: 6.0 * s,
            icon: None,
            label: Some("清空".into()),
            style: ButtonStyle::Danger,
            font_size: 11.5 * s,
            weight: TextWeight::Regular,
            icon_scale: 0.25,
            alpha: dv,
            text_shadow: false,
        });
        frame.hit_regions.push((HitId::LibraryClearCurrent, clr_r));

        let is_incognito = !state.persisted.record_history;
        let priv_w = if is_incognito { 60.0 * s } else { 48.0 * s };
        let priv_r = Rect::new(clr_r.x - 6.0 * s - priv_w, fy, priv_w, fbh);
        frame.buttons.push(ButtonDraw {
            id: HitId::LibraryPrivacyToggle,
            rect: priv_r,
            radius: 6.0 * s,
            icon: None,
            label: Some(if is_incognito { "无痕中" } else { "无痕" }.into()),
            style: if is_incognito {
                ButtonStyle::SolidWhite
            } else {
                ButtonStyle::MutedGhost
            },
            font_size: 11.5 * s,
            weight: TextWeight::Regular,
            icon_scale: 0.25,
            alpha: dv,
            text_shadow: false,
        });
        frame.hit_regions.push((HitId::LibraryPrivacyToggle, priv_r));

        // Scrollable editorial list inside drawer
        let list_y = hdr_rule_y + 8.0 * s;
        let list_rect = Rect::new(
            drawer.x + 12.0 * s,
            list_y,
            drawer.w - 24.0 * s,
            (foot_top - list_y - 8.0 * s).max(40.0 * s),
        );
        self.populate_editorial_list(frame, state, list_rect, s, dv, true);

        if frame.list_rows.is_empty() {
            let msg = match self.library_tab {
                LibraryTab::History => "暂无播放历史",
                LibraryTab::Playlist => "点击右上角 + 添加视频",
            };
            frame.texts.push(TextDraw {
                text: msg.into(),
                x: list_rect.cx(),
                cy: list_rect.cy(),
                size: 12.5 * s,
                weight: TextWeight::Regular,
                color: [1.0, 1.0, 1.0, 0.38 * dv],
                align: TextAlign::Center,
                max_w: Some(list_rect.w - 16.0 * s),
                shadow: false,
            });
        }
    }

    fn populate_editorial_list(
        &self,
        frame: &mut HudFrame,
        state: &AppState,
        list_rect: Rect,
        s: f32,
        alpha: f32,
        compact: bool,
    ) {
        let row_h = if compact { 52.0 * s } else { 56.0 * s };
        let stride = row_h;

        let item_count = match self.library_tab {
            LibraryTab::History => state.persisted.history.len(),
            LibraryTab::Playlist => state.playlist.len(),
        };

        frame.list_clip = Some(list_rect);
        if item_count == 0 {
            frame.list_max_scroll = 0.0;
            return;
        }

        let content_h = item_count as f32 * stride;
        let max_scroll = (content_h - list_rect.h).max(0.0);
        frame.list_max_scroll = max_scroll;
        let scroll_y = self.list_scroll.value.clamp(0.0, max_scroll);

        if max_scroll > 1.0 {
            let thumb_h =
                ((list_rect.h / content_h) * list_rect.h).clamp(28.0 * s, list_rect.h * 0.7);
            let frac = scroll_y / max_scroll;
            let thumb_y = list_rect.y + frac * (list_rect.h - thumb_h);
            frame.list_scroll_thumb = Some(Rect::new(
                list_rect.right() - 3.0 * s,
                thumb_y,
                2.5 * s,
                thumb_h,
            ));
        }

        let cur_p0 = state.slot(SlotId::Primary).path.as_deref();
        let cur_p1 = state.slot(SlotId::Secondary).path.as_deref();
        let row_w = list_rect.w - if max_scroll > 1.0 { 10.0 * s } else { 0.0 };

        for i in 0..item_count {
            let ry = list_rect.y + i as f32 * stride - scroll_y;
            if ry + row_h < list_rect.y - 2.0 || ry > list_rect.bottom() + 2.0 {
                continue;
            }
            let row_rect = Rect::new(list_rect.x, ry, row_w, row_h);

            let (title, time_label, progress, is_playing) = match self.library_tab {
                LibraryTab::History => {
                    let e = &state.persisted.history[i];
                    let playing =
                        cur_p0 == Some(e.path.as_path()) || cur_p1 == Some(e.path.as_path());
                    let label = if e.duration_sec > 1.0 {
                        if e.position_sec > 3.0 && (e.duration_sec - e.position_sec) >= 5.0 {
                            format!(
                                "{} / {}",
                                format_time(e.position_sec),
                                format_time(e.duration_sec)
                            )
                        } else if (e.duration_sec - e.position_sec) < 5.0 && e.position_sec > 3.0 {
                            format!("已播完 · {}", format_time(e.duration_sec))
                        } else {
                            format_time(e.duration_sec)
                        }
                    } else {
                        String::new()
                    };
                    let prog = if e.duration_sec > 1.0 && e.position_sec > 1.0 {
                        Some(e.progress())
                    } else {
                        None
                    };
                    (e.display_name(), label, prog, playing)
                }
                LibraryTab::Playlist => {
                    let p = &state.playlist[i];
                    let name = p
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("未命名视频")
                        .to_string();
                    let playing = cur_p0 == Some(p.as_path()) || cur_p1 == Some(p.as_path());
                    let label = if playing {
                        "正在播放".into()
                    } else {
                        format!("#{:02}", i + 1)
                    };
                    (name, label, None, playing)
                }
            };

            let act_h = 28.0 * s;
            let act_y = row_rect.cy() - act_h * 0.5;
            let del_r = Rect::new(row_rect.right() - 6.0 * s - 28.0 * s, act_y, 28.0 * s, act_h);
            let split_r = Rect::new(del_r.x - 4.0 * s - 28.0 * s, act_y, 28.0 * s, act_h);

            let hit_row = intersect_rect(row_rect, list_rect);
            if hit_row.h > 4.0 {
                frame.hit_regions.push((HitId::LibraryPlayRow(i), hit_row));
                let hit_split = intersect_rect(split_r, list_rect);
                if hit_split.h > 4.0 {
                    frame.hit_regions.push((HitId::LibrarySplitRow(i), hit_split));
                }
                let hit_del = intersect_rect(del_r, list_rect);
                if hit_del.h > 4.0 {
                    frame.hit_regions.push((HitId::LibraryDeleteRow(i), hit_del));
                }
            }

            frame.list_rows.push(ListRowDraw {
                index: i,
                rect: row_rect,
                title,
                time_label,
                progress,
                is_playing,
                split_btn: split_r,
                delete_btn: del_r,
                alpha,
                compact,
            });
        }
    }
}

fn intersect_rect(a: Rect, b: Rect) -> Rect {
    let x0 = a.x.max(b.x);
    let y0 = a.y.max(b.y);
    let x1 = a.right().min(b.right());
    let y1 = a.bottom().min(b.bottom());
    Rect::new(x0, y0, (x1 - x0).max(0.0), (y1 - y0).max(0.0))
}

fn estimate_text_width(s: &str, font_size: f32) -> f32 {
    s.chars()
        .map(|c| {
            if c.is_ascii() {
                font_size * 0.56
            } else {
                font_size * 1.02
            }
        })
        .sum()
}

fn truncate_name(s: &str, max_chars: usize) -> String {
    let count = s.chars().count();
    if count <= max_chars {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max_chars.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}
