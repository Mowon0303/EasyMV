#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod win32_style;

use glass_ui::{GlassRenderer, HitId, HudAction, HudState, LibraryTab, RenderTarget};
use glow::HasContext;
use glutin::config::ConfigTemplateBuilder;
use glutin::context::{ContextApi, ContextAttributesBuilder, PossiblyCurrentContext, Version};
use glutin::display::GetGlDisplay;
use glutin::prelude::*;
use glutin::surface::{Surface, SurfaceAttributesBuilder, SwapInterval, WindowSurface};
use glutin_winit::{DisplayBuilder, GlWindow};
use player_core::{
    is_subtitle_file, is_video_file, AppState, DropZone, EngineAction,
    PersistedState, PlayerCommand, SlotId, SplitLayout, VIDEO_EXTENSIONS,
};
use player_engine::{MpvApi, MpvEvent, MpvInstance};
use raw_window_handle::HasWindowHandle;
use std::ffi::CString;
use std::num::NonZeroU32;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;
use tracing::{error, info, warn};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::{Key, KeyCode, ModifiersState, NamedKey, PhysicalKey};
use winit::window::{CursorIcon, Fullscreen, ResizeDirection, Window, WindowAttributes, WindowId, WindowLevel};

#[derive(Debug)]
enum AppEvent {
    MpvWakeup(SlotId),
    MpvRenderUpdate(SlotId),
    FilesPicked {
        slot: SlotId,
        enter_split: bool,
        paths: Vec<PathBuf>,
    },
    DualFilesPicked(Vec<PathBuf>),
    PlaylistFilesPicked(Vec<PathBuf>),
}

struct SlotRuntime {
    engine: Option<MpvInstance>,
    video_rt: Option<RenderTarget>,
    frame_dirty: bool,
    has_frame: bool,
}

impl SlotRuntime {
    fn new() -> Self {
        Self {
            engine: None,
            video_rt: None,
            frame_dirty: false,
            has_frame: false,
        }
    }
}

struct GlState {
    window: Window,
    gl_surface: Surface<WindowSurface>,
    gl_context: PossiblyCurrentContext,
    gl: Arc<glow::Context>,
    renderer: GlassRenderer,
}

struct EasyMvApp {
    proxy: EventLoopProxy<AppEvent>,
    initial_files: Vec<PathBuf>,
    mpv_api: Option<Arc<MpvApi>>,
    mpv_load_error: Option<String>,

    gl_state: Option<GlState>,
    state: AppState,
    hud: HudState,
    slots: [SlotRuntime; 2],

    modifiers: ModifiersState,
    start_time: Instant,
    last_frame_time: Instant,
    cursor_hidden: bool,
    pending_resize_dir: Option<ResizeDirection>,
}

impl EasyMvApp {
    fn new(proxy: EventLoopProxy<AppEvent>, initial_files: Vec<PathBuf>) -> Self {
        let (mpv_api, mpv_load_error) = match MpvApi::load() {
            Ok(api) => {
                info!("Loaded libmpv from {}", api.loaded_path.display());
                (Some(Arc::new(api)), None)
            }
            Err(e) => {
                error!("{e}");
                (None, Some(e.to_string()))
            }
        };

        let persisted = PersistedState::load();
        let now = Instant::now();
        Self {
            proxy,
            initial_files,
            mpv_api,
            mpv_load_error,
            gl_state: None,
            state: AppState::new(persisted),
            hud: HudState::new(),
            slots: [SlotRuntime::new(), SlotRuntime::new()],
            modifiers: ModifiersState::empty(),
            start_time: now,
            last_frame_time: now,
            cursor_hidden: false,
            pending_resize_dir: None,
        }
    }

    fn ensure_engine(&mut self, slot: SlotId) {
        if self.slots[slot.index()].engine.is_some() {
            return;
        }
        let Some(api) = self.mpv_api.clone() else {
            if let Some(err) = &self.mpv_load_error {
                self.hud.show_toast(format!("缺少 libmpv-2.dll: {err}"));
            }
            return;
        };
        let Some(gls) = &self.gl_state else {
            return;
        };

        let wakeup_proxy = self.proxy.clone();
        let mut instance = match MpvInstance::new(api, move || {
            let _ = wakeup_proxy.send_event(AppEvent::MpvWakeup(slot));
        }) {
            Ok(inst) => inst,
            Err(e) => {
                error!("Failed to create mpv instance for {slot:?}: {e}");
                self.hud.show_toast(format!("引擎初始化失败: {e}"));
                return;
            }
        };

        // Ensure OpenGL context is current while binding mpv render context
        let _ = gls.gl_context.make_current(&gls.gl_surface);
        let display = gls.gl_context.display();
        let render_proxy = self.proxy.clone();

        let init_res = instance.init_opengl(
            move |name| display.get_proc_address(name),
            move || {
                let _ = render_proxy.send_event(AppEvent::MpvRenderUpdate(slot));
            },
        );
        if let Err(e) = init_res {
            error!("Failed to init mpv OpenGL render context: {e}");
            self.hud.show_toast(format!("OpenGL 渲染初始化失败: {e}"));
            return;
        }

        let rt = RenderTarget::new(&gls.gl, gls.renderer.width.max(640), gls.renderer.height.max(360))
            .ok();
        let rt_slot = &mut self.slots[slot.index()];
        rt_slot.engine = Some(instance);
        rt_slot.video_rt = rt;
        rt_slot.frame_dirty = false;
        rt_slot.has_frame = false;
    }

    fn destroy_engine(&mut self, slot: SlotId) {
        let rt_slot = &mut self.slots[slot.index()];
        if let Some(gls) = &self.gl_state {
            let _ = gls.gl_context.make_current(&gls.gl_surface);
            if let Some(eng) = &mut rt_slot.engine {
                eng.shutdown_gl();
            }
            if let Some(rt) = rt_slot.video_rt.take() {
                rt.destroy(&gls.gl);
            }
        }
        rt_slot.engine = None;
        rt_slot.frame_dirty = false;
        rt_slot.has_frame = false;
    }

    fn execute_command(&mut self, cmd: PlayerCommand) {
        let actions = self.state.apply(cmd);
        for action in actions {
            match action {
                EngineAction::EnsureEngine(slot) => self.ensure_engine(slot),
                EngineAction::DestroyEngine(slot) => self.destroy_engine(slot),
                EngineAction::LoadFile {
                    slot,
                    path,
                    start_sec,
                } => {
                    if !path.exists() {
                        self.hud.show_toast("文件不存在或已移动");
                        continue;
                    }
                    self.ensure_engine(slot);
                    if let Some(eng) = &self.slots[slot.index()].engine {
                        if let Err(e) = eng.load_file(&path, start_sec) {
                            error!("load_file failed: {e}");
                            self.hud.show_toast(format!("打开失败: {e}"));
                        }
                    }
                    self.update_window_title();
                }
                EngineAction::AddSubtitle { slot, path } => {
                    if let Some(eng) = &self.slots[slot.index()].engine {
                        let _ = eng.add_subtitle(&path);
                    }
                }
                EngineAction::SetPaused { slot, paused } => {
                    if let Some(eng) = &self.slots[slot.index()].engine {
                        let _ = eng.set_paused(paused);
                    }
                }
                EngineAction::SeekAbsolute { slot, seconds } => {
                    if let Some(eng) = &self.slots[slot.index()].engine {
                        let _ = eng.seek_absolute(seconds);
                    }
                }
                EngineAction::SeekRelative { slot, delta_sec } => {
                    if let Some(eng) = &self.slots[slot.index()].engine {
                        let _ = eng.seek_relative(delta_sec);
                    }
                }
                EngineAction::StepFrame { slot, forward } => {
                    if let Some(eng) = &self.slots[slot.index()].engine {
                        let _ = eng.step_frame(forward);
                    }
                }
                EngineAction::SetSpeed { slot, speed } => {
                    if let Some(eng) = &self.slots[slot.index()].engine {
                        let _ = eng.set_speed(speed);
                    }
                }
                EngineAction::SetAudio {
                    slot,
                    volume,
                    muted,
                } => {
                    if let Some(eng) = &self.slots[slot.index()].engine {
                        let _ = eng.set_audio(volume, muted);
                    }
                }
                EngineAction::SetAbLoop { slot, a, b } => {
                    if let Some(eng) = &self.slots[slot.index()].engine {
                        eng.set_ab_loop(a, b);
                    }
                }
                EngineAction::CycleAudioTrack(slot) => {
                    if let Some(eng) = &self.slots[slot.index()].engine {
                        eng.cycle_audio_track();
                    }
                }
                EngineAction::CycleSubTrack(slot) => {
                    if let Some(eng) = &self.slots[slot.index()].engine {
                        eng.cycle_sub_track();
                    }
                }
                EngineAction::Screenshot(slot) => {
                    if let Some(eng) = &self.slots[slot.index()].engine {
                        eng.screenshot();
                    }
                }
                EngineAction::SwapEngines => {
                    self.slots.swap(0, 1);
                    self.update_window_title();
                }
                EngineAction::ShowToast(msg) => {
                    self.hud.show_toast(msg);
                }
            }
        }
        self.request_redraw();
    }

    fn execute_hud_actions(&mut self, actions: Vec<HudAction>, event_loop: &ActiveEventLoop) {
        for act in actions {
            match act {
                HudAction::Command(cmd) => self.execute_command(cmd),
                HudAction::OpenFileDialog { slot, enter_split } => {
                    let proxy = self.proxy.clone();
                    std::thread::spawn(move || {
                        let files = rfd::FileDialog::new()
                            .set_title(if enter_split {
                                "选择视频（分屏播放）"
                            } else {
                                "打开视频"
                            })
                            .add_filter("视频文件", VIDEO_EXTENSIONS)
                            .add_filter("所有文件", &["*"])
                            .pick_files();
                        if let Some(paths) = files {
                            let _ = proxy.send_event(AppEvent::FilesPicked {
                                slot,
                                enter_split,
                                paths,
                            });
                        }
                    });
                }
                HudAction::OpenDualFileDialog => {
                    let proxy = self.proxy.clone();
                    std::thread::spawn(move || {
                        let files = rfd::FileDialog::new()
                            .set_title("选择两个视频进行双屏同时播放（按住 Ctrl 多选）")
                            .add_filter("视频文件", VIDEO_EXTENSIONS)
                            .add_filter("所有文件", &["*"])
                            .pick_files();
                        if let Some(paths) = files {
                            let _ = proxy.send_event(AppEvent::DualFilesPicked(paths));
                        }
                    });
                }
                HudAction::AddPlaylistFileDialog => {
                    let proxy = self.proxy.clone();
                    std::thread::spawn(move || {
                        let files = rfd::FileDialog::new()
                            .set_title("选择要加入播放列表的视频（可多选）")
                            .add_filter("视频文件", VIDEO_EXTENSIONS)
                            .add_filter("所有文件", &["*"])
                            .pick_files();
                        if let Some(paths) = files {
                            let _ = proxy.send_event(AppEvent::PlaylistFilesPicked(paths));
                        }
                    });
                }
                HudAction::Minimize => {
                    if let Some(gls) = &self.gl_state {
                        gls.window.set_minimized(true);
                    }
                }
                HudAction::ToggleMaximize => {
                    if let Some(gls) = &self.gl_state {
                        if self.state.fullscreen {
                            self.toggle_fullscreen();
                        } else {
                            let next = !gls.window.is_maximized();
                            gls.window.set_maximized(next);
                            win32_style::apply_win11_style(&gls.window, !next);
                        }
                    }
                }
                HudAction::CloseWindow => {
                    self.shutdown();
                    event_loop.exit();
                }
                HudAction::ToggleFullscreen => self.toggle_fullscreen(),
                HudAction::ToggleAlwaysOnTop => {
                    self.state.always_on_top = !self.state.always_on_top;
                    if let Some(gls) = &self.gl_state {
                        gls.window.set_window_level(if self.state.always_on_top {
                            WindowLevel::AlwaysOnTop
                        } else {
                            WindowLevel::Normal
                        });
                    }
                    self.hud.show_toast(if self.state.always_on_top {
                        "窗口已置顶"
                    } else {
                        "已取消置顶"
                    });
                    self.request_redraw();
                }
                HudAction::StartWindowDrag => {
                    if let Some(gls) = &self.gl_state {
                        if !self.state.fullscreen {
                            let _ = gls.window.drag_window();
                        }
                    }
                }
            }
        }
    }

    fn toggle_fullscreen(&mut self) {
        self.state.fullscreen = !self.state.fullscreen;
        if let Some(gls) = &self.gl_state {
            if self.state.fullscreen {
                win32_style::apply_win11_style(&gls.window, false);
                gls.window
                    .set_fullscreen(Some(Fullscreen::Borderless(None)));
            } else {
                gls.window.set_fullscreen(None);
                win32_style::apply_win11_style(&gls.window, !gls.window.is_maximized());
            }
        }
        self.request_redraw();
    }

    fn update_window_title(&self) {
        let Some(gls) = &self.gl_state else {
            return;
        };
        let title = if !self.state.has_any_video() {
            "EasyMV".to_string()
        } else if self.state.is_split() {
            format!(
                "EasyMV - {} | {}",
                self.state.slot(SlotId::Primary).display_name(),
                self.state.slot(SlotId::Secondary).display_name(),
            )
        } else {
            format!("EasyMV - {}", self.state.slot(SlotId::Primary).display_name())
        };
        gls.window.set_title(&title);
    }

    fn request_redraw(&self) {
        if let Some(gls) = &self.gl_state {
            gls.window.request_redraw();
        }
    }

    fn drain_mpv_events(&mut self, slot: SlotId) {
        let events = match &self.slots[slot.index()].engine {
            Some(eng) => eng.drain_events(),
            None => return,
        };
        let mut changed = false;
        let idx = slot.index();
        for ev in events {
            changed = true;
            let st = &mut self.state.slots[idx];
            match ev {
                MpvEvent::FileLoaded => {
                    st.loaded = true;
                    st.eof = false;
                }
                MpvEvent::EndFile => {}
                MpvEvent::Paused(p) => st.paused = p,
                MpvEvent::Position(pos) => st.position_sec = pos,
                MpvEvent::Duration(dur) => {
                    st.duration_sec = dur;
                    if let Some(path) = st.path.as_deref() {
                        let pos = st.position_sec;
                        self.state.persisted.update_resume(path, pos, dur);
                    }
                }
                MpvEvent::EofReached(eof) => {
                    st.eof = eof;
                    if eof {
                        st.paused = true;
                    }
                }
                MpvEvent::VideoWidth(w) => st.video_width = w,
                MpvEvent::VideoHeight(h) => st.video_height = h,
                MpvEvent::MediaTitle(t) => {
                    if !t.is_empty() && st.title.is_empty() {
                        st.title = t;
                    }
                }
                MpvEvent::Speed(sp) => st.speed = sp,
            }
        }
        if changed {
            self.request_redraw();
        }
    }

    fn desired_fbo_size(&self, slot: SlotId, win_w: i32, win_h: i32) -> (i32, i32) {
        let st = self.state.slot(slot);
        let vw = st.video_width as i32;
        let vh = st.video_height as i32;
        if vw > 0 && vh > 0 {
            // Keep crisp native resolution up to 3840x2160 so split dragging never needs FBO reallocation
            let max_dim = win_w.max(win_h).clamp(1920, 3840);
            if vw > max_dim || vh > max_dim {
                let scale = max_dim as f32 / vw.max(vh) as f32;
                (
                    ((vw as f32 * scale).round() as i32).max(16),
                    ((vh as f32 * scale).round() as i32).max(16),
                )
            } else {
                (vw, vh)
            }
        } else {
            (win_w.max(640), win_h.max(360))
        }
    }

    fn render_frame(&mut self) {
        let now = Instant::now();
        let dt = (now - self.last_frame_time).as_secs_f32().clamp(0.0005, 0.05);
        self.last_frame_time = now;
        let elapsed = (now - self.start_time).as_secs_f32();

        let (win_w, win_h, scale) = match &self.gl_state {
            Some(gls) => {
                // During Windows OLE drag-over, winit doesn't send CursorMoved, so poll real client cursor!
                if self.hud.dragging_file {
                    if let Some((cx, cy)) = win32_style::cursor_client_pos(&gls.window) {
                        self.hud.mouse_x = cx;
                        self.hud.mouse_y = cy;
                        if !matches!(self.hud.drop_zone, Some(DropZone::AddSubtitle(_))) {
                            self.hud.drop_zone = Some(self.hud.compute_drop_zone(
                                cx,
                                gls.renderer.width as f32,
                                &self.state,
                            ));
                        }
                    }
                }
                (
                    gls.renderer.width,
                    gls.renderer.height,
                    gls.window.scale_factor() as f32,
                )
            }
            None => return,
        };

        // 1. Advance all spring animations
        let keep_animating =
            self.hud
                .tick(dt, &self.state, win_w as f32, win_h as f32, scale);

        // Update auto-hide cursor state in cinema mode
        let want_hide = self.hud.should_hide_cursor(&self.state);
        if want_hide != self.cursor_hidden {
            self.cursor_hidden = want_hide;
            if let Some(gls) = &self.gl_state {
                gls.window.set_cursor_visible(!want_hide);
            }
        }

        // Compute desired FBO sizes before borrowing gl_state mutably
        let fbo_sizes = [
            self.desired_fbo_size(SlotId::Primary, win_w, win_h),
            self.desired_fbo_size(SlotId::Secondary, win_w, win_h),
        ];

        let Some(gls) = &mut self.gl_state else {
            return;
        };

        if let Err(e) = gls.gl_context.make_current(&gls.gl_surface) {
            warn!("make_current failed: {e}");
            return;
        }

        // 2. Render any updated libmpv video frames directly into their dedicated GPU FBOs
        let mut swapped_slots = [false; 2];
        for i in 0..2 {
            let slot_rt = &mut self.slots[i];
            if let Some(eng) = &slot_rt.engine {
                let need_render = slot_rt.frame_dirty || eng.has_new_frame();
                if need_render {
                    let (fw, fh) = fbo_sizes[i];
                    if let Some(rt) = &mut slot_rt.video_rt {
                        rt.resize(&gls.gl, fw, fh);
                        let fbo_id = rt.fbo.0.get() as i32;
                        eng.render_to_fbo(fbo_id, rt.width, rt.height);
                        slot_rt.frame_dirty = false;
                        slot_rt.has_frame = true;
                        swapped_slots[i] = true;
                    }
                }
            }
        }

        let tex0 = self.slots[0].video_rt.as_ref().and_then(|rt| {
            if self.slots[0].has_frame && self.state.slot(SlotId::Primary).loaded {
                let vw = self.state.slot(SlotId::Primary).video_width.max(rt.width as u32);
                let vh = self.state.slot(SlotId::Primary).video_height.max(rt.height as u32);
                Some((rt.tex, vw, vh))
            } else {
                None
            }
        });
        let tex1 = self.slots[1].video_rt.as_ref().and_then(|rt| {
            if self.slots[1].has_frame && self.state.slot(SlotId::Secondary).loaded {
                let vw = self.state.slot(SlotId::Secondary).video_width.max(rt.width as u32);
                let vh = self.state.slot(SlotId::Secondary).video_height.max(rt.height as u32);
                Some((rt.tex, vw, vh))
            } else {
                None
            }
        });

        // 3. Single-pipeline GPU composite + Dual Kawase Blur + Liquid Glass SDF + Crisp UI/Text
        gls.renderer.render(
            &gls.gl,
            &self.state,
            &self.hud,
            scale,
            elapsed,
            tex0,
            tex1,
        );

        // 4. Present tear-free frame and notify mpv render contexts
        let _ = gls.gl_surface.swap_buffers(&gls.gl_context);
        for i in 0..2 {
            if swapped_slots[i] {
                if let Some(eng) = &self.slots[i].engine {
                    eng.report_swap();
                }
            }
        }

        if keep_animating {
            gls.window.request_redraw();
        }
    }

    fn handle_key(&mut self, physical: PhysicalKey, logical: &Key, event_loop: &ActiveEventLoop) {
        self.hud.note_activity();
        let shift = self.modifiers.shift_key();
        let ctrl = self.modifiers.control_key();

        match logical {
            Key::Named(NamedKey::Space) => {
                self.execute_command(PlayerCommand::TogglePlay(None));
            }
            Key::Named(NamedKey::ArrowLeft) => {
                let delta = if ctrl { -30.0 } else if shift { -1.0 } else { -5.0 };
                self.execute_command(PlayerCommand::SeekRelative {
                    slot: None,
                    delta_sec: delta,
                });
            }
            Key::Named(NamedKey::ArrowRight) => {
                let delta = if ctrl { 30.0 } else if shift { 1.0 } else { 5.0 };
                self.execute_command(PlayerCommand::SeekRelative {
                    slot: None,
                    delta_sec: delta,
                });
            }
            Key::Named(NamedKey::ArrowUp) => {
                self.execute_command(PlayerCommand::AdjustVolume {
                    slot: None,
                    delta: 5.0,
                });
            }
            Key::Named(NamedKey::ArrowDown) => {
                self.execute_command(PlayerCommand::AdjustVolume {
                    slot: None,
                    delta: -5.0,
                });
            }
            Key::Named(NamedKey::Escape) => {
                if self.hud.drawer_open {
                    self.hud.drawer_open = false;
                    self.request_redraw();
                } else if self.state.fullscreen {
                    self.toggle_fullscreen();
                }
            }
            Key::Named(NamedKey::PageDown) => {
                self.execute_command(PlayerCommand::StepPlaylist { forward: true });
            }
            Key::Named(NamedKey::PageUp) => {
                self.execute_command(PlayerCommand::StepPlaylist { forward: false });
            }
            Key::Named(NamedKey::Enter) => {
                self.toggle_fullscreen();
            }
            Key::Named(NamedKey::Backspace) => {
                self.execute_command(PlayerCommand::SetSpeed {
                    slot: None,
                    speed: 1.0,
                });
            }
            Key::Named(NamedKey::F12) => {
                self.execute_command(PlayerCommand::Screenshot(None));
            }
            _ => match physical {
                PhysicalKey::Code(KeyCode::KeyK) => {
                    self.execute_command(PlayerCommand::TogglePlay(None));
                }
                PhysicalKey::Code(KeyCode::KeyF) => self.toggle_fullscreen(),
                PhysicalKey::Code(KeyCode::KeyM) => {
                    let target = self.state.focused_slot;
                    self.execute_command(PlayerCommand::ToggleSlotMute(target));
                }
                PhysicalKey::Code(KeyCode::KeyA) => {
                    if self.state.is_split() {
                        self.execute_command(PlayerCommand::CycleAudioRouting);
                    } else {
                        self.execute_command(PlayerCommand::CycleAudioTrack(SlotId::Primary));
                    }
                }
                PhysicalKey::Code(KeyCode::KeyS) => {
                    if self.state.is_split() {
                        self.execute_command(PlayerCommand::TogglePlaybackMode);
                    } else {
                        self.execute_command(PlayerCommand::CycleSubTrack(SlotId::Primary));
                    }
                }
                PhysicalKey::Code(KeyCode::KeyC) => {
                    if self.state.is_split() {
                        let next = match self.state.layout {
                            SplitLayout::SideBySide { ratio } => SplitLayout::Curtain { ratio },
                            _ => SplitLayout::SideBySide {
                                ratio: self.state.layout.ratio(),
                            },
                        };
                        self.execute_command(PlayerCommand::SetSplitLayout(next));
                    }
                }
                PhysicalKey::Code(KeyCode::KeyX) => {
                    self.execute_command(PlayerCommand::SwapSlots);
                }
                PhysicalKey::Code(KeyCode::Digit1) => {
                    if self.state.is_split() {
                        self.execute_command(PlayerCommand::FocusSlot(SlotId::Primary));
                        self.hud.show_toast("焦点 · 左屏");
                    }
                }
                PhysicalKey::Code(KeyCode::Digit2) => {
                    if self.state.is_split() {
                        self.execute_command(PlayerCommand::FocusSlot(SlotId::Secondary));
                        self.hud.show_toast("焦点 · 右屏");
                    }
                }
                PhysicalKey::Code(KeyCode::Comma) => {
                    self.execute_command(PlayerCommand::StepFrame {
                        slot: None,
                        forward: false,
                    });
                }
                PhysicalKey::Code(KeyCode::Period) => {
                    self.execute_command(PlayerCommand::StepFrame {
                        slot: None,
                        forward: true,
                    });
                }
                PhysicalKey::Code(KeyCode::BracketLeft) => {
                    let cur = self.state.slot(self.state.focused_slot).speed;
                    self.execute_command(PlayerCommand::SetSpeed {
                        slot: None,
                        speed: (cur - 0.25).max(0.25),
                    });
                }
                PhysicalKey::Code(KeyCode::BracketRight) => {
                    let cur = self.state.slot(self.state.focused_slot).speed;
                    self.execute_command(PlayerCommand::SetSpeed {
                        slot: None,
                        speed: (cur + 0.25).min(4.0),
                    });
                }
                PhysicalKey::Code(KeyCode::KeyL) => {
                    self.execute_command(PlayerCommand::CycleAbLoop(None));
                }
                PhysicalKey::Code(KeyCode::KeyH) => {
                    if self.state.has_any_video() {
                        self.hud.toggle_drawer();
                        self.request_redraw();
                    }
                }
                PhysicalKey::Code(KeyCode::KeyN) => {
                    self.execute_command(PlayerCommand::StepPlaylist { forward: true });
                }
                PhysicalKey::Code(KeyCode::KeyP) => {
                    self.execute_command(PlayerCommand::StepPlaylist { forward: false });
                }
                PhysicalKey::Code(KeyCode::KeyT) => {
                    self.execute_hud_actions(vec![HudAction::ToggleAlwaysOnTop], event_loop);
                }
                PhysicalKey::Code(KeyCode::KeyO) => {
                    let enter_split = ctrl || self.state.has_any_video();
                    let slot = if !self.state.has_any_video() {
                        SlotId::Primary
                    } else if ctrl || !self.state.is_split() {
                        SlotId::Secondary
                    } else {
                        self.state.focused_slot
                    };
                    self.execute_hud_actions(
                        vec![HudAction::OpenFileDialog { slot, enter_split }],
                        event_loop,
                    );
                }
                _ => {}
            },
        }
    }

    fn handle_dropped_file(&mut self, path: PathBuf) {
        let zone = self
            .hud
            .drop_zone
            .take()
            .unwrap_or(DropZone::ReplacePrimary);
        self.hud.dragging_file = false;

        if is_subtitle_file(&path) {
            let slot = match zone {
                DropZone::SplitRight | DropZone::ReplaceSecondary => SlotId::Secondary,
                _ => self.state.focused_slot,
            };
            self.execute_command(PlayerCommand::AddSubtitle { slot, path });
            return;
        }

        match zone {
            DropZone::ReplacePrimary => {
                self.execute_command(PlayerCommand::LoadFile {
                    slot: SlotId::Primary,
                    path,
                    enter_split: false,
                });
            }
            DropZone::SplitRight => {
                self.execute_command(PlayerCommand::LoadFile {
                    slot: SlotId::Secondary,
                    path,
                    enter_split: true,
                });
            }
            DropZone::SplitLeft => {
                // Load into Secondary, enter split, then swap so the dropped file lands on Left!
                self.execute_command(PlayerCommand::LoadFile {
                    slot: SlotId::Secondary,
                    path,
                    enter_split: true,
                });
                self.execute_command(PlayerCommand::SwapSlots);
            }
            DropZone::ReplaceSecondary => {
                self.execute_command(PlayerCommand::LoadFile {
                    slot: SlotId::Secondary,
                    path,
                    enter_split: true,
                });
            }
            DropZone::AddSubtitle(slot) => {
                self.execute_command(PlayerCommand::AddSubtitle { slot, path });
            }
        }
    }

    fn shutdown(&mut self) {
        self.state.flush_persistence();
        self.destroy_engine(SlotId::Primary);
        self.destroy_engine(SlotId::Secondary);
        if let Some(gls) = self.gl_state.take() {
            let _ = gls.gl_context.make_current(&gls.gl_surface);
            gls.renderer.destroy(&gls.gl);
        }
    }
}

impl ApplicationHandler<AppEvent> for EasyMvApp {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.gl_state.is_some() {
            return;
        }

        let win_attrs = WindowAttributes::default()
            .with_title("EasyMV")
            .with_inner_size(LogicalSize::new(1240.0, 720.0))
            .with_min_inner_size(LogicalSize::new(520.0, 340.0))
            .with_decorations(false)
            .with_resizable(true);

        let template = ConfigTemplateBuilder::new()
            .with_alpha_size(8)
            .with_depth_size(0);

        let display_builder = DisplayBuilder::new().with_window_attributes(Some(win_attrs));
        let (window, gl_config) = display_builder
            .build(event_loop, template, |configs| {
                configs
                    .reduce(|accum, config| {
                        if config.num_samples() < accum.num_samples() {
                            config
                        } else {
                            accum
                        }
                    })
                    .expect("No compatible OpenGL config")
            })
            .expect("Failed to create OpenGL display & window");

        let window = window.expect("Window creation returned None");
        win32_style::apply_win11_style(&window, true);

        let raw_window_handle = window
            .window_handle()
            .ok()
            .map(|h| h.as_raw());
        let gl_display = gl_config.display();

        let context_attrs = ContextAttributesBuilder::new()
            .with_context_api(ContextApi::OpenGl(Some(Version::new(3, 3))))
            .build(raw_window_handle);
        let fallback_attrs = ContextAttributesBuilder::new().build(raw_window_handle);

        let not_current = unsafe {
            gl_display
                .create_context(&gl_config, &context_attrs)
                .or_else(|_| gl_display.create_context(&gl_config, &fallback_attrs))
                .expect("Failed to create OpenGL 3.3 context")
        };

        let size = window.inner_size();
        let attrs = window
            .build_surface_attributes(SurfaceAttributesBuilder::<WindowSurface>::new())
            .expect("Failed to build GL surface attributes");
        let gl_surface = unsafe {
            gl_display
                .create_window_surface(&gl_config, &attrs)
                .expect("Failed to create GL window surface")
        };

        let gl_context = not_current
            .make_current(&gl_surface)
            .expect("Failed to make OpenGL context current");

        // Enable VSync for tear-free 120Hz/144Hz/240Hz display pacing
        let _ = gl_surface.set_swap_interval(&gl_context, SwapInterval::Wait(NonZeroU32::new(1).unwrap()));

        let gl = Arc::new(unsafe {
            glow::Context::from_loader_function(|s| {
                let cstr = CString::new(s).unwrap();
                gl_display.get_proc_address(&cstr)
            })
        });

        // Clear pure OLED black immediately before first swap so zero white flash ever happens
        unsafe {
            gl.clear_color(0.0, 0.0, 0.0, 1.0);
            gl.clear(glow::COLOR_BUFFER_BIT);
        }
        let _ = gl_surface.swap_buffers(&gl_context);

        let renderer = GlassRenderer::new(&gl, size.width as i32, size.height as i32)
            .expect("Failed to initialize Liquid Glass GPU renderer");

        self.gl_state = Some(GlState {
            window,
            gl_surface,
            gl_context,
            gl,
            renderer,
        });

        // Load CLI files immediately on launch (double-click -> instant playback, 2 args -> instant dual split!)
        let files = std::mem::take(&mut self.initial_files);
        if files.len() >= 2 {
            self.execute_command(PlayerCommand::LoadFile {
                slot: SlotId::Primary,
                path: files[0].clone(),
                enter_split: false,
            });
            self.execute_command(PlayerCommand::LoadFile {
                slot: SlotId::Secondary,
                path: files[1].clone(),
                enter_split: true,
            });
        } else if let Some(first) = files.into_iter().next() {
            self.execute_command(PlayerCommand::LoadFile {
                slot: SlotId::Primary,
                path: first,
                enter_split: false,
            });
        } else if let Some(err) = self.mpv_load_error.clone() {
            self.hud.show_toast(format!("未找到 libmpv-2.dll ({err})"));
        }

        self.request_redraw();
    }

    fn user_event(&mut self, _event_loop: &ActiveEventLoop, event: AppEvent) {
        match event {
            AppEvent::MpvWakeup(slot) => {
                self.drain_mpv_events(slot);
            }
            AppEvent::MpvRenderUpdate(slot) => {
                self.slots[slot.index()].frame_dirty = true;
                self.request_redraw();
            }
            AppEvent::FilesPicked {
                slot,
                enter_split,
                paths,
            } => {
                if paths.len() >= 2 {
                    self.execute_command(PlayerCommand::LoadFile {
                        slot: SlotId::Primary,
                        path: paths[0].clone(),
                        enter_split: false,
                    });
                    self.execute_command(PlayerCommand::LoadFile {
                        slot: SlotId::Secondary,
                        path: paths[1].clone(),
                        enter_split: true,
                    });
                } else if let Some(p) = paths.into_iter().next() {
                    self.execute_command(PlayerCommand::LoadFile {
                        slot,
                        path: p,
                        enter_split,
                    });
                }
            }
            AppEvent::DualFilesPicked(paths) => {
                if paths.len() >= 2 {
                    self.execute_command(PlayerCommand::LoadFile {
                        slot: SlotId::Primary,
                        path: paths[0].clone(),
                        enter_split: false,
                    });
                    self.execute_command(PlayerCommand::LoadFile {
                        slot: SlotId::Secondary,
                        path: paths[1].clone(),
                        enter_split: true,
                    });
                } else if let Some(p) = paths.into_iter().next() {
                    self.execute_command(PlayerCommand::LoadFile {
                        slot: SlotId::Primary,
                        path: p,
                        enter_split: false,
                    });
                    self.hud
                        .show_toast("已打开左屏，再拖入第二个视频到右侧即可分屏");
                }
            }
            AppEvent::PlaylistFilesPicked(paths) => {
                if !paths.is_empty() {
                    self.hud.library_tab = LibraryTab::Playlist;
                    self.execute_command(PlayerCommand::AddToPlaylist(paths));
                }
            }
        }
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _window_id: WindowId,
        event: WindowEvent,
    ) {
        match event {
            WindowEvent::CloseRequested => {
                self.shutdown();
                event_loop.exit();
            }
            WindowEvent::Resized(size) => {
                if size.width > 0 && size.height > 0 {
                    if let Some(gls) = &mut self.gl_state {
                        let _ = gls.gl_context.make_current(&gls.gl_surface);
                        gls.gl_surface.resize(
                            &gls.gl_context,
                            NonZeroU32::new(size.width).unwrap(),
                            NonZeroU32::new(size.height).unwrap(),
                        );
                        gls.renderer
                            .resize(&gls.gl, size.width as i32, size.height as i32);
                        gls.window.request_redraw();
                    }
                }
            }
            WindowEvent::RedrawRequested => {
                self.render_frame();
            }
            WindowEvent::ModifiersChanged(m) => {
                self.modifiers = m.state();
            }
            WindowEvent::CursorMoved { position, .. } => {
                let (w, h, scale, is_max) = match &self.gl_state {
                    Some(gls) => (
                        gls.renderer.width as f32,
                        gls.renderer.height as f32,
                        gls.window.scale_factor() as f32,
                        gls.window.is_maximized(),
                    ),
                    None => return,
                };
                let x = position.x as f32;
                let y = position.y as f32;

                // Borderless edge resize detection
                let resize_dir = if !self.state.fullscreen && !is_max && !self.hud.is_dragging() {
                    win32_style::border_resize_direction(x, y, w, h, 7.0 * scale)
                } else {
                    None
                };
                self.pending_resize_dir = resize_dir;

                let actions = self.hud.on_cursor_moved(x, y, &self.state, w, h, scale);
                self.execute_hud_actions(actions, event_loop);

                if let Some(gls) = &self.gl_state {
                    let icon = if let Some(dir) = resize_dir {
                        match dir {
                            ResizeDirection::East | ResizeDirection::West => CursorIcon::EwResize,
                            ResizeDirection::North | ResizeDirection::South => CursorIcon::NsResize,
                            ResizeDirection::NorthWest | ResizeDirection::SouthEast => {
                                CursorIcon::NwseResize
                            }
                            ResizeDirection::NorthEast | ResizeDirection::SouthWest => {
                                CursorIcon::NeswResize
                            }
                        }
                    } else if self.hud.hovered == Some(HitId::SplitDivider) {
                        CursorIcon::ColResize
                    } else if self.hud.hovered.is_some()
                        && self.hud.hovered != Some(HitId::TopDragBar)
                    {
                        CursorIcon::Pointer
                    } else {
                        CursorIcon::Default
                    };
                    gls.window.set_cursor(icon);
                    gls.window.request_redraw();
                }
            }
            WindowEvent::CursorLeft { .. } => {
                self.hud.mouse_inside = false;
                if !self.hud.is_dragging() {
                    self.hud.hovered = None;
                }
                self.request_redraw();
            }
            WindowEvent::MouseInput { state, button, .. } => {
                match state {
                    ElementState::Pressed => {
                        if button == MouseButton::Left {
                            if let Some(dir) = self.pending_resize_dir {
                                if let Some(gls) = &self.gl_state {
                                    let _ = gls.window.drag_resize_window(dir);
                                    return;
                                }
                            }
                        }
                        if matches!(button, MouseButton::Left | MouseButton::Right) {
                            let (w, h, scale) = match &self.gl_state {
                                Some(gls) => (
                                    gls.renderer.width as f32,
                                    gls.renderer.height as f32,
                                    gls.window.scale_factor() as f32,
                                ),
                                None => return,
                            };
                            let actions = self.hud.on_mouse_down(
                                button == MouseButton::Left,
                                &self.state,
                                w,
                                h,
                                scale,
                            );
                            self.execute_hud_actions(actions, event_loop);
                            self.request_redraw();
                        }
                    }
                    ElementState::Released => {
                        self.hud.on_mouse_up();
                        self.request_redraw();
                    }
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let dy = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    MouseScrollDelta::PixelDelta(p) => (p.y as f32) / 36.0,
                };
                if dy.abs() > 0.01 {
                    let (w, h, scale) = match &self.gl_state {
                        Some(gls) => (
                            gls.renderer.width as f32,
                            gls.renderer.height as f32,
                            gls.window.scale_factor() as f32,
                        ),
                        None => return,
                    };
                    if self.hud.on_wheel(dy, &self.state, w, h, scale) {
                        self.request_redraw();
                        return;
                    }
                    self.hud.note_activity();
                    if self.modifiers.control_key() {
                        let cur = self.state.slot(self.state.focused_slot).speed;
                        let step = if dy > 0.0 { 0.25 } else { -0.25 };
                        self.execute_command(PlayerCommand::SetSpeed {
                            slot: None,
                            speed: (cur + step).clamp(0.25, 4.0),
                        });
                    } else if self.state.has_any_video() {
                        self.execute_command(PlayerCommand::AdjustVolume {
                            slot: None,
                            delta: dy.signum() * 5.0,
                        });
                    }
                }
            }
            WindowEvent::KeyboardInput { event, .. } => {
                if event.state == ElementState::Pressed {
                    self.handle_key(event.physical_key, &event.logical_key, event_loop);
                }
            }
            WindowEvent::HoveredFile(path) => {
                self.hud.dragging_file = true;
                self.hud.note_activity();
                if let Some(gls) = &self.gl_state {
                    if let Some((cx, cy)) = win32_style::cursor_client_pos(&gls.window) {
                        self.hud.mouse_x = cx;
                        self.hud.mouse_y = cy;
                    }
                }
                let w = self
                    .gl_state
                    .as_ref()
                    .map(|g| g.renderer.width as f32)
                    .unwrap_or(1240.0);
                if is_subtitle_file(&path) {
                    self.hud.drop_zone = Some(DropZone::AddSubtitle(self.state.focused_slot));
                } else {
                    self.hud.drop_zone =
                        Some(self.hud.compute_drop_zone(self.hud.mouse_x, w, &self.state));
                }
                self.request_redraw();
            }
            WindowEvent::HoveredFileCancelled => {
                self.hud.dragging_file = false;
                self.hud.drop_zone = None;
                self.request_redraw();
            }
            WindowEvent::DroppedFile(path) => {
                if let Some(gls) = &self.gl_state {
                    if let Some((cx, cy)) = win32_style::cursor_client_pos(&gls.window) {
                        self.hud.mouse_x = cx;
                        self.hud.mouse_y = cy;
                        if !is_subtitle_file(&path) {
                            self.hud.drop_zone = Some(self.hud.compute_drop_zone(
                                cx,
                                gls.renderer.width as f32,
                                &self.state,
                            ));
                        }
                    }
                }
                if is_video_file(&path) || is_subtitle_file(&path) || path.is_file() {
                    self.handle_dropped_file(path);
                }
                self.request_redraw();
            }
            _ => {}
        }
    }
}

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "easymv=info,player_engine=info,glass_ui=info".into()),
        )
        .init();

    // Collect media paths passed via CLI (double-click / Open With / dragging onto exe)
    let initial_files: Vec<PathBuf> = std::env::args_os()
        .skip(1)
        .map(PathBuf::from)
        .filter(|p| p.exists())
        .collect();

    let event_loop = EventLoop::<AppEvent>::with_user_event()
        .build()
        .expect("Failed to create winit event loop");
    event_loop.set_control_flow(ControlFlow::Wait);

    let proxy = event_loop.create_proxy();
    let mut app = EasyMvApp::new(proxy, initial_files);
    if let Err(e) = event_loop.run_app(&mut app) {
        error!("Event loop error: {e}");
    }
}
