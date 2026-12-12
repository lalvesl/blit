#[cfg(not(target_os = "ios"))]
use std::time::Duration;
use std::{sync::Arc, time::Instant};

use blit::{
    ColorScheme, FrameInfo, LogicalPoint, Preferences, Size, Tree,
    input::{Input, Key, KeyInput, Modifiers, MouseButton, ScrollPhase},
};
use blit_executor::LocalExecutor;
use blit_gui::scale::Scales;
use blit_profile::StageId;
#[cfg(not(target_os = "ios"))]
use winit::event_loop::EventLoopBuilder;
#[cfg(not(target_os = "ios"))]
use winit::platform::pump_events::{EventLoopExtPumpEvents, PumpStatus};
use winit::{
    application::ApplicationHandler,
    dpi::{PhysicalPosition, PhysicalSize},
    event::{ElementState, Ime, MouseButton as WinitMouseButton, MouseScrollDelta, TouchPhase, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy as WinitEventLoopProxy},
    keyboard::{Key as WindowKey, NamedKey},
    window::{ImePurpose, Theme, Window, WindowAttributes, WindowId},
};

#[cfg(feature = "accesskit")]
use crate::access::{self, Access};
use crate::{Application, EventLoopProxy, GraphicsBackend, GraphicsError, RunError, TaskScope};

pub enum Event<T> {
    Input(T),
    TasksReady,
    #[cfg_attr(any(target_os = "android", target_os = "ios"), allow(dead_code))]
    Paste(String),
    #[cfg(feature = "accesskit")]
    Access(accesskit_winit::Event),
}

#[cfg(feature = "accesskit")]
impl<T> From<accesskit_winit::Event> for Event<T> {
    fn from(event: accesskit_winit::Event) -> Self {
        Self::Access(event)
    }
}

/// runs the desktop event loop, see [`Session::new`] for initialization
#[cfg(not(target_os = "ios"))]
pub fn run<A: Application>(
    window: WindowAttributes,
    init: impl FnOnce(EventLoopProxy<A::Input>, TaskScope<A>, Arc<Window>) -> Result<(A, A::Context), GraphicsError>,
) -> Result<(), RunError> {
    let Session {
        event_loop,
        mut runner,
        active,
    } = Session::new(window, init)?;
    if active {
        event_loop.run_app(&mut runner)?;
    }
    runner.error.map_or(Ok(()), Err)
}

/// runs the desktop event loop
///
/// ios has no pumped event loop, so the window is created and `init` runs once the event loop starts
#[cfg(target_os = "ios")]
pub fn run<A: Application>(
    window: WindowAttributes,
    init: impl FnOnce(EventLoopProxy<A::Input>, TaskScope<A>, Arc<Window>) -> Result<(A, A::Context), GraphicsError>,
) -> Result<(), RunError> {
    let event_loop = EventLoop::<Event<A::Input>>::with_user_event().build()?;
    let input = EventLoopProxy {
        inner: event_loop.create_proxy(),
    };
    // bootstrap is the whole handler here, so every `ApplicationHandler` method `Runner` implements must be
    // forwarded by it too, or ios silently drops those events
    let mut bootstrap = Bootstrap {
        pending: Some((window, input, init)),
        runner: None,
        error: None,
    };
    event_loop.run_app(&mut bootstrap)?;
    if let Some(error) = bootstrap.error.take() {
        return Err(error);
    }
    bootstrap.runner.and_then(|runner| runner.error).map_or(Ok(()), Err)
}

/// runs the event loop of an android app, see [`run`]
///
/// `app` is the handle passed to `android_main`
#[cfg(target_os = "android")]
pub fn run_android<A: Application>(
    app: winit::platform::android::activity::AndroidApp,
    window: WindowAttributes,
    init: impl FnOnce(EventLoopProxy<A::Input>, TaskScope<A>, Arc<Window>) -> Result<(A, A::Context), GraphicsError>,
) -> Result<(), RunError> {
    use winit::platform::android::EventLoopBuilderExtAndroid;

    let Session {
        event_loop,
        mut runner,
        active,
    } = Session::with_builder(window, init, |builder| {
        builder.with_android_app(app);
    })?;
    if active {
        event_loop.run_app(&mut runner)?;
    }
    runner.error.map_or(Ok(()), Err)
}

struct Bootstrap<A: Application, F> {
    pending: Option<(WindowAttributes, EventLoopProxy<A::Input>, F)>,
    runner: Option<Runner<A>>,
    error: Option<RunError>,
}

impl<A, F> ApplicationHandler<Event<A::Input>> for Bootstrap<A, F>
where
    A: Application,
    F: FnOnce(EventLoopProxy<A::Input>, TaskScope<A>, Arc<Window>) -> Result<(A, A::Context), GraphicsError>,
{
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        let Some((window, input, init)) = self.pending.take() else {
            if let Some(runner) = &mut self.runner {
                runner.resumed(event_loop);
            }
            return;
        };
        let setup = || -> Result<Runner<A>, RunError> {
            // the adapter has to exist before the window is first shown
            #[cfg(feature = "accesskit")]
            let (window, visible) = (window.clone().with_visible(false), window.visible);
            let window = Arc::new(event_loop.create_window(window)?);
            let proxy = input.inner.clone();
            #[cfg(feature = "accesskit")]
            let access = Access::new(event_loop, &window, proxy.clone());
            #[cfg(feature = "accesskit")]
            window.set_visible(visible);
            let size = window.inner_size();
            let wake = proxy.clone();
            let executor = LocalExecutor::new(move || {
                let _ = wake.send_event(Event::TasksReady);
            });
            let (app, mut context) = init(input, executor.root(), window.clone())?;
            let desktop = context.as_mut();
            let scales = desktop.scales.sanitized(SCALE_MIN, SCALE_MAX);
            desktop.scales = scales;
            apply_scales(&mut desktop.graphics, window.scale_factor() as f32, scales);
            let stages = Stages {
                build: desktop.profiler.register("build"),
                layout: desktop.profiler.register("layout"),
                paint: desktop.profiler.register("paint"),
            };
            desktop.graphics.register_profiler(&mut desktop.profiler);
            #[cfg(feature = "frame-stats")]
            blit::stats::set_clock(crate::stats_clock::clock);
            let mut runner = Runner {
                app,
                executor,
                context,
                stages,
                tree: Tree::default(),
                proxy,
                #[cfg(feature = "accesskit")]
                access,
                window,
                applied: scales,
                render_deferred: false,
                occluded: false,
                suspended: false,
                inputs: Vec::new(),
                cursor: None,
                ime: None,
                modifiers: Modifiers::NONE,
                started_at: Instant::now(),
                error: None,
            };
            runner.resize(size)?;
            runner.update_preferences();
            Ok(runner)
        };
        match setup() {
            Ok(runner) => self.runner = Some(runner),
            Err(error) => {
                self.error = Some(error);
                event_loop.exit();
            }
        }
    }

    fn suspended(&mut self, event_loop: &ActiveEventLoop) {
        if let Some(runner) = &mut self.runner {
            runner.suspended(event_loop);
        }
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: Event<A::Input>) {
        if let Some(runner) = &mut self.runner {
            runner.user_event(event_loop, event);
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, window_id: WindowId, event: WindowEvent) {
        if let Some(runner) = &mut self.runner {
            runner.window_event(event_loop, window_id, event);
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if let Some(runner) = &mut self.runner {
            runner.about_to_wait(event_loop);
        }
    }
}

/// owns the desktop event loop and application
#[cfg(not(target_os = "ios"))]
pub struct Session<A: Application> {
    // drop runner before event_loop so the window and graphics surface tear down first
    runner: Runner<A>,
    event_loop: EventLoop<Event<A::Input>>,
    active: bool,
}

#[cfg(not(target_os = "ios"))]
impl<A: Application> Session<A> {
    /// creates a session, opens the window, and runs `init` to construct the app and its context
    pub fn new(
        window: WindowAttributes,
        init: impl FnOnce(EventLoopProxy<A::Input>, TaskScope<A>, Arc<Window>) -> Result<(A, A::Context), GraphicsError>,
    ) -> Result<Self, RunError> {
        Self::with_builder(window, init, |_| {})
    }

    fn with_builder(
        window: WindowAttributes,
        init: impl FnOnce(EventLoopProxy<A::Input>, TaskScope<A>, Arc<Window>) -> Result<(A, A::Context), GraphicsError>,
        configure: impl FnOnce(&mut EventLoopBuilder<Event<A::Input>>),
    ) -> Result<Self, RunError> {
        let mut builder = EventLoop::<Event<A::Input>>::with_user_event();
        configure(&mut builder);
        let mut event_loop = builder.build()?;
        let input = EventLoopProxy {
            inner: event_loop.create_proxy(),
        };
        let mut bootstrap = Bootstrap {
            pending: Some((window, input, init)),
            runner: None,
            error: None,
        };
        let status = event_loop.pump_app_events(Some(Duration::ZERO), &mut bootstrap);
        // android delivers the first resume once the native window exists, which is after the first pump, so wait
        // for it for as long as the app is alive, like the platform does for any activity
        #[cfg(target_os = "android")]
        let status = {
            let mut status = status;
            while bootstrap.runner.is_none() && bootstrap.error.is_none() && matches!(status, PumpStatus::Continue) {
                status = event_loop.pump_app_events(Some(Duration::from_millis(50)), &mut bootstrap);
            }
            status
        };
        if let Some(error) = bootstrap.error.take() {
            return Err(error);
        }
        let mut runner = bootstrap.runner.expect("event loop did not resume");
        if let Some(error) = runner.error.take() {
            return Err(error);
        }
        Ok(Self {
            runner,
            event_loop,
            active: matches!(status, PumpStatus::Continue),
        })
    }

    /// waits for and handles one event loop iteration
    /// returns false when the application exits
    pub fn pump(&mut self, timeout: Option<Duration>) -> Result<bool, RunError> {
        if !self.active {
            return Ok(false);
        }
        let status = self.event_loop.pump_app_events(timeout, &mut self.runner);
        if let Some(error) = self.runner.error.take() {
            self.active = false;
            return Err(error);
        }
        self.active = matches!(status, PumpStatus::Continue);
        Ok(self.active)
    }
}

struct Runner<A: Application> {
    app: A,
    executor: LocalExecutor<A>,
    context: A::Context,
    stages: Stages,
    tree: Tree<A::Context>,
    proxy: WinitEventLoopProxy<Event<A::Input>>,
    #[cfg(feature = "accesskit")]
    access: Access,
    window: Arc<Window>,
    applied: Scales,
    render_deferred: bool,
    occluded: bool,
    suspended: bool,
    inputs: Vec<Input<f32>>,
    cursor: Option<PhysicalPosition<f64>>,
    ime: Option<ImeState>,
    modifiers: Modifiers,
    started_at: Instant,
    error: Option<RunError>,
}

/// what the window's input method was last told
#[derive(Clone, Copy, PartialEq)]
struct ImeState {
    id: blit::Id,
    password: bool,
    position: PhysicalPosition<f64>,
    size: PhysicalSize<f64>,
}

#[derive(Clone, Copy)]
struct Stages {
    build: StageId,
    layout: StageId,
    paint: StageId,
}

impl<A: Application> Runner<A> {
    fn scale(&self) -> f32 {
        self.applied.physical(self.window.scale_factor() as f32)
    }

    /// applies scales set on the context and requests a frame when they changed
    fn sync_scales(&mut self) {
        let desktop = self.context.as_mut();
        let scales = desktop.scales.sanitized(SCALE_MIN, SCALE_MAX);
        desktop.scales = scales;
        if scales != self.applied {
            self.applied = scales;
            #[cfg(feature = "accesskit")]
            self.access.reset();
            apply_scales(&mut desktop.graphics, self.window.scale_factor() as f32, scales);
            self.tree.request_frame();
            self.window.request_redraw();
        }
    }

    fn resize(&mut self, size: PhysicalSize<u32>) -> Result<(), RunError> {
        self.context.as_mut().graphics.resize(size)?;
        self.render_deferred = self.occluded || self.suspended || size.width == 0 || size.height == 0;
        if !self.render_deferred {
            self.tree.request_frame();
            self.window.request_redraw();
        }
        Ok(())
    }

    fn fail(&mut self, event_loop: &ActiveEventLoop, error: impl Into<RunError>) {
        self.error = Some(error.into());
        event_loop.exit();
    }

    /// sends the app's preferences, built from what the system reports, with the next frame
    fn update_preferences(&mut self) {
        let system = Preferences {
            color_scheme: match self.window.theme() {
                Some(Theme::Light) => ColorScheme::Light,
                Some(Theme::Dark) => ColorScheme::Dark,
                None => ColorScheme::NoPreference,
            },
            ..Preferences::default()
        };
        let preferences = self.app.preferences(system);
        self.inputs.push(Input::Preferences(preferences));
        self.tree.request_frame();
        self.window.request_redraw();
    }

    fn push_text(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        if let Some(Input::Text(pending)) = self.inputs.last_mut() {
            pending.push_str(text);
        } else {
            self.inputs.push(Input::Text(text.into()));
        }
    }

    fn push_input(&mut self, input: Input<f32>) {
        if let Input::MouseMove { position, modifiers } = input
            && let Some(Input::MouseMove {
                position: pending,
                modifiers: pending_modifiers,
            }) = self.inputs.last_mut()
        {
            *pending = position;
            *pending_modifiers = modifiers;
        } else if let Input::Scroll {
            position,
            delta,
            modifiers,
            continuous,
            phase,
        } = input
            && let Some(Input::Scroll {
                position: pending_position,
                delta: pending_delta,
                modifiers: pending_modifiers,
                continuous: pending_continuous,
                phase: pending_phase,
            }) = self.inputs.last_mut()
            && *pending_modifiers == modifiers
            && *pending_continuous == continuous
            && *pending_phase == phase
        {
            *pending_position = position;
            *pending_delta = LogicalPoint::new(pending_delta.x + delta.x, pending_delta.y + delta.y);
        } else {
            self.inputs.push(input);
        }
    }

    /// enables the input method while a text input is focused and keeps its candidate window at the caret
    fn sync_ime(&mut self) {
        let scale = self.scale() as f64;
        let state = self.tree.text_input().map(|request| ImeState {
            id: request.id,
            password: request.password,
            position: PhysicalPosition::new(request.caret.x as f64 * scale, request.caret.y as f64 * scale),
            size: PhysicalSize::new(request.caret.width as f64 * scale, request.caret.height as f64 * scale),
        });
        if state == self.ime {
            return;
        }
        // another input starts afresh, so a composition left in the input method is dropped
        let restart = self
            .ime
            .zip(state)
            .is_some_and(|(previous, state)| previous.id != state.id);
        if restart {
            self.window.set_ime_allowed(false);
        }
        if restart || self.ime.is_none() != state.is_none() {
            self.window.set_ime_allowed(state.is_some());
        }
        if let Some(state) = state {
            if restart || self.ime.is_none_or(|previous| previous.password != state.password) {
                self.window.set_ime_purpose(if state.password {
                    ImePurpose::Password
                } else {
                    ImePurpose::Normal
                });
            }
            self.window.set_ime_cursor_area(state.position, state.size);
        }
        self.ime = state;
    }

    fn cancel_inputs(&mut self) {
        self.modifiers = Modifiers::NONE;
        self.inputs.push(Input::Cancel);
    }

    fn redraw(&mut self, event_loop: &ActiveEventLoop) {
        let size = self.window.inner_size();
        let can_render = !self.occluded && !self.suspended && size.width > 0 && size.height > 0;
        if !can_render && !self.context.as_mut().quit {
            self.render_deferred = true;
            return;
        }
        let time = self.started_at.elapsed();
        let timer_due = self.tree.next_timer_deadline().is_some_and(|deadline| time >= deadline);
        if self.inputs.is_empty()
            && !self.tree.has_pending_redraw()
            && !timer_due
            && self.context.as_mut().pending_paste.is_none()
            && !self.context.as_mut().quit
        {
            return;
        }
        self.sync_scales();
        let scale = self.scale();
        let info = FrameInfo::new(Size::new(size.width as f32 / scale, size.height as f32 / scale));
        let no_input = self.inputs.is_empty().then_some(Input::None);
        let stages = self.stages;
        {
            let desktop = self.context.as_mut();
            desktop.profiler.begin_frame(time);
            desktop.graphics.reset_frame();
        }
        // builds and lays out one input, and leaves the frame when the app asked to quit
        macro_rules! step {
            ($input:expr) => {{
                self.tree.build(
                    &mut self.context,
                    info,
                    time,
                    $input,
                    |ui: blit::Ui<'_, A::Context>| self.app.build(ui),
                );
                let desktop = self.context.as_mut();
                desktop.pending_paste = None;
                desktop.profiler.mark(stages.build, || self.started_at.elapsed());
                if desktop.quit {
                    desktop.profiler.cancel_frame();
                    event_loop.exit();
                    return;
                }
                self.tree.layout(&mut self.context);
                #[cfg(feature = "accesskit")]
                if let Some(semantics) = self.tree.semantics() {
                    self.access.update(&semantics, scale);
                }
                self.context
                    .as_mut()
                    .profiler
                    .mark(stages.layout, || self.started_at.elapsed());
            }};
        }
        for input in self.inputs.drain(..).chain(no_input) {
            step!(input);
        }
        // a lazy subtree that left its content out and shows now is built before anything is drawn
        for _ in 0..2 {
            if !self.tree.lazy_stale() {
                break;
            }
            step!(blit::input::Input::None);
        }
        if std::mem::take(&mut self.context.as_mut().preferences_dirty) {
            self.update_preferences();
        }
        {
            let desktop = self.context.as_mut();
            if std::mem::take(&mut desktop.paste_requested)
                && let Some(clipboard) = &desktop.clipboard
            {
                clipboard.request_paste(self.proxy.clone());
            }
        }
        self.sync_ime();
        if !can_render {
            self.context.as_mut().profiler.cancel_frame();
            self.tree.request_frame();
            self.render_deferred = true;
            return;
        }
        self.tree.paint(
            &mut self.context,
            |cx, area, radius| cx.as_mut().graphics.push_clip(area, radius),
            |cx| cx.as_mut().graphics.pop_clip(),
        );
        let desktop = self.context.as_mut();
        desktop.profiler.mark(stages.paint, || self.started_at.elapsed());
        #[cfg(feature = "frame-stats")]
        let render_start = blit::stats::now();
        let presented = match desktop.graphics.render(&mut desktop.profiler, self.started_at) {
            Ok(presented) => presented,
            Err(error) => {
                desktop.profiler.cancel_frame();
                return self.fail(event_loop, error);
            }
        };
        #[cfg(feature = "frame-stats")]
        {
            let stats = self.tree.last_frame_stats_mut();
            stats.raster_ns = blit::stats::now().saturating_sub(render_start);
            desktop.frame_stats = *stats;
        }
        if presented {
            desktop.profiler.finish_frame();
        } else {
            desktop.profiler.cancel_frame();
        }
        self.render_deferred = !presented;
        // scales changed by the app during build apply after this frame is painted
        self.sync_scales();
        if !presented {
            self.tree.request_frame();
        }
    }
}

impl<A: Application> ApplicationHandler<Event<A::Input>> for Runner<A> {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if !self.suspended {
            return;
        }
        self.suspended = false;
        // a new window knows nothing of what the input method was told
        self.ime = None;
        let scale = self.scale();
        let graphics = &mut self.context.as_mut().graphics;
        graphics.set_scale(scale);
        let result = graphics.resume();
        match result
            .map_err(RunError::from)
            .and_then(|()| self.resize(self.window.inner_size()))
        {
            Ok(()) => {}
            Err(error) => self.fail(event_loop, error),
        }
    }

    fn suspended(&mut self, _: &ActiveEventLoop) {
        self.suspended = true;
        self.render_deferred = true;
        self.cancel_inputs();
        self.context.as_mut().graphics.suspend();
    }

    fn user_event(&mut self, _: &ActiveEventLoop, event: Event<A::Input>) {
        let request_frame = match event {
            Event::Input(input) => {
                self.app.input(input);
                if std::mem::take(&mut self.context.as_mut().preferences_dirty) {
                    self.update_preferences();
                }
                true
            }
            Event::TasksReady => self.executor.run_ready(&mut self.app),
            Event::Paste(text) => {
                self.context.as_mut().pending_paste = Some(text);
                true
            }
            #[cfg(feature = "accesskit")]
            Event::Access(event) => match event.window_event {
                accesskit_winit::WindowEvent::InitialTreeRequested => {
                    self.access.reset();
                    self.tree.set_semantics(true);
                    true
                }
                accesskit_winit::WindowEvent::ActionRequested(request) => match access::input(&request) {
                    Some(input) => {
                        self.push_input(input);
                        true
                    }
                    None => false,
                },
                accesskit_winit::WindowEvent::AccessibilityDeactivated => {
                    self.access.reset();
                    self.tree.set_semantics(false);
                    false
                }
            },
        };
        if request_frame {
            self.tree.request_frame();
            self.window.request_redraw();
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, window_id: WindowId, event: WindowEvent) {
        if self.window.id() != window_id {
            return;
        }
        #[cfg(feature = "accesskit")]
        self.access.process_event(&self.window, &event);
        match event {
            WindowEvent::CloseRequested => {
                self.context.as_mut().quit = true;
                self.tree.request_frame();
                self.redraw(event_loop);
            }
            WindowEvent::Resized(size) => {
                if let Err(error) = self.resize(size) {
                    self.fail(event_loop, error);
                }
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                #[cfg(feature = "accesskit")]
                self.access.reset();
                apply_scales(&mut self.context.as_mut().graphics, scale_factor as f32, self.applied);
                let size = self.window.inner_size();
                if let Err(error) = self.resize(size) {
                    self.fail(event_loop, error);
                }
            }
            WindowEvent::Occluded(false) => {
                self.occluded = false;
                let size = self.window.inner_size();
                if let Err(error) = self.resize(size) {
                    self.fail(event_loop, error);
                }
            }
            WindowEvent::Occluded(true) => {
                self.occluded = true;
                self.render_deferred = true;
                self.cancel_inputs();
            }
            WindowEvent::ThemeChanged(_) => self.update_preferences(),
            WindowEvent::RedrawRequested => self.redraw(event_loop),
            WindowEvent::ModifiersChanged(state) => {
                let state = state.state();
                self.modifiers = Modifiers::new(
                    state.shift_key(),
                    state.control_key(),
                    state.alt_key(),
                    state.super_key(),
                );
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor = Some(position);
                let position = logical_position(position, self.scale());
                // a move that changes nothing a widget can tell only updates the position the next frame reads. with
                // input waiting a frame is coming and the move joins it
                if self.inputs.is_empty() && !self.tree.pointer_move_needs_frame(position) {
                    return;
                }
                self.window.request_redraw();
                self.push_input(Input::MouseMove {
                    position,
                    modifiers: self.modifiers,
                });
            }
            WindowEvent::CursorLeft { .. } => {
                self.window.request_redraw();
                self.inputs.push(Input::MouseLeave);
            }
            WindowEvent::Focused(true) => {
                self.tree.request_frame();
                self.window.request_redraw();
            }
            WindowEvent::Focused(false) => {
                self.window.request_redraw();
                self.cancel_inputs();
            }
            WindowEvent::MouseInput { state, button, .. } => {
                if let Some(position) = self.cursor {
                    let position = logical_position(position, self.scale());
                    let button = match button {
                        WinitMouseButton::Left => MouseButton::Primary,
                        WinitMouseButton::Right => MouseButton::Secondary,
                        WinitMouseButton::Middle => MouseButton::Middle,
                        WinitMouseButton::Back => MouseButton::Back,
                        WinitMouseButton::Forward => MouseButton::Forward,
                        WinitMouseButton::Other(button) => MouseButton::Other(button),
                    };
                    self.window.request_redraw();
                    self.push_input(if state == ElementState::Pressed {
                        Input::MouseDown {
                            position,
                            button,
                            modifiers: self.modifiers,
                        }
                    } else {
                        Input::MouseUp {
                            position,
                            button,
                            modifiers: self.modifiers,
                            leave: false,
                        }
                    });
                }
            }
            WindowEvent::MouseWheel { delta, phase, .. } => {
                let scale = self.scale();
                let position = self.cursor.map_or_else(
                    || {
                        let size = self.window.inner_size();
                        LogicalPoint {
                            x: size.width as f32 / scale / 2.0,
                            y: size.height as f32 / scale / 2.0,
                        }
                    },
                    |position| logical_position(position, scale),
                );
                let (delta, continuous) = match delta {
                    MouseScrollDelta::LineDelta(x, y) => (LogicalPoint::new(-x * 40.0, -y * 40.0), false),
                    MouseScrollDelta::PixelDelta(delta) => (
                        LogicalPoint::new((-delta.x / scale as f64) as f32, (-delta.y / scale as f64) as f32),
                        true,
                    ),
                };
                let phase = match phase {
                    TouchPhase::Started => ScrollPhase::Started,
                    TouchPhase::Moved => ScrollPhase::Moved,
                    TouchPhase::Ended => ScrollPhase::Ended,
                    TouchPhase::Cancelled => ScrollPhase::Cancelled,
                };
                self.window.request_redraw();
                self.push_input(Input::Scroll {
                    position,
                    delta,
                    modifiers: self.modifiers,
                    continuous,
                    phase,
                });
            }
            // a touchpad pinch is a ctrl wheel, which is how browsers report it too
            WindowEvent::PinchGesture { delta, phase, .. } => {
                let scale = self.scale();
                let position = self.cursor.map_or_else(
                    || {
                        let size = self.window.inner_size();
                        LogicalPoint {
                            x: size.width as f32 / scale / 2.0,
                            y: size.height as f32 / scale / 2.0,
                        }
                    },
                    |position| logical_position(position, scale),
                );
                let phase = match phase {
                    TouchPhase::Started => ScrollPhase::Started,
                    TouchPhase::Moved => ScrollPhase::Moved,
                    TouchPhase::Ended => ScrollPhase::Ended,
                    TouchPhase::Cancelled => ScrollPhase::Cancelled,
                };
                self.window.request_redraw();
                self.push_input(Input::Scroll {
                    position,
                    // magnification is a fraction of the size, the ctrl wheel scales by exp(-delta * 0.005)
                    delta: LogicalPoint::new(0.0, -(delta as f32) * 200.0),
                    modifiers: Modifiers::new(
                        self.modifiers.shift(),
                        true,
                        self.modifiers.alt(),
                        self.modifiers.super_key(),
                    ),
                    continuous: true,
                    phase,
                });
            }
            WindowEvent::KeyboardInput { event, .. } => {
                self.window.request_redraw();
                let key = match event.logical_key {
                    WindowKey::Character(character) => character.chars().next().map(Key::Character),
                    WindowKey::Named(NamedKey::Space) => Some(Key::Character(' ')),
                    WindowKey::Named(NamedKey::Backspace) => Some(Key::Backspace),
                    WindowKey::Named(NamedKey::Delete) => Some(Key::Delete),
                    WindowKey::Named(NamedKey::ArrowLeft) => Some(Key::ArrowLeft),
                    WindowKey::Named(NamedKey::ArrowRight) => Some(Key::ArrowRight),
                    WindowKey::Named(NamedKey::ArrowUp) => Some(Key::ArrowUp),
                    WindowKey::Named(NamedKey::ArrowDown) => Some(Key::ArrowDown),
                    WindowKey::Named(NamedKey::Enter) => Some(Key::Enter),
                    WindowKey::Named(NamedKey::Tab) => Some(Key::Tab),
                    WindowKey::Named(NamedKey::Escape) => Some(Key::Escape),
                    WindowKey::Named(NamedKey::Home) => Some(Key::Home),
                    WindowKey::Named(NamedKey::End) => Some(Key::End),
                    WindowKey::Named(NamedKey::PageUp) => Some(Key::PageUp),
                    WindowKey::Named(NamedKey::PageDown) => Some(Key::PageDown),
                    WindowKey::Named(NamedKey::Insert) => Some(Key::Insert),
                    WindowKey::Named(key) => match key {
                        NamedKey::F1 => Some(Key::Function(1)),
                        NamedKey::F2 => Some(Key::Function(2)),
                        NamedKey::F3 => Some(Key::Function(3)),
                        NamedKey::F4 => Some(Key::Function(4)),
                        NamedKey::F5 => Some(Key::Function(5)),
                        NamedKey::F6 => Some(Key::Function(6)),
                        NamedKey::F7 => Some(Key::Function(7)),
                        NamedKey::F8 => Some(Key::Function(8)),
                        NamedKey::F9 => Some(Key::Function(9)),
                        NamedKey::F10 => Some(Key::Function(10)),
                        NamedKey::F11 => Some(Key::Function(11)),
                        NamedKey::F12 => Some(Key::Function(12)),
                        _ => None,
                    },
                    _ => None,
                };
                if let Some(key) = key {
                    if event.state == ElementState::Pressed {
                        let desktop = self.context.as_mut();
                        if let Some(scales) = desktop.zoom_controls.apply(desktop.scales, key, self.modifiers) {
                            desktop.scales = scales;
                            self.sync_scales();
                        }
                    }
                    self.push_input(Input::Key(KeyInput {
                        key,
                        modifiers: self.modifiers,
                        pressed: event.state == ElementState::Pressed,
                        repeat: event.repeat,
                    }));
                }
                if event.state == ElementState::Pressed
                    && !self.modifiers.control()
                    && (cfg!(target_os = "macos") || !self.modifiers.alt())
                    && !self.modifiers.super_key()
                    && let Some(text) = event.text
                    && !text.chars().any(char::is_control)
                {
                    self.push_text(&text);
                }
            }
            WindowEvent::Ime(Ime::Commit(text)) => {
                self.window.request_redraw();
                self.push_text(&text);
            }
            WindowEvent::Ime(ime) => {
                if let Some(input) = composition(ime) {
                    self.window.request_redraw();
                    self.push_input(input);
                }
            }
            WindowEvent::Touch(touch) => {
                let position = logical_position(touch.location, self.scale());
                self.window.request_redraw();
                self.push_input(Input::Touch {
                    id: touch.id,
                    position,
                    phase: match touch.phase {
                        TouchPhase::Started => blit::input::TouchPhase::Down,
                        TouchPhase::Moved => blit::input::TouchPhase::Move,
                        TouchPhase::Ended => blit::input::TouchPhase::Up,
                        TouchPhase::Cancelled => blit::input::TouchPhase::Cancel,
                    },
                });
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if self.render_deferred {
            event_loop.set_control_flow(ControlFlow::Wait);
            return;
        }
        let now = self.started_at.elapsed();
        if self.tree.has_pending_redraw()
            || self.tree.next_timer_deadline().is_some_and(|deadline| deadline <= now)
            || !self.inputs.is_empty()
        {
            self.window.request_redraw();
            event_loop.set_control_flow(ControlFlow::Wait);
        } else if let Some(deadline) = self.tree.next_timer_deadline() {
            event_loop.set_control_flow(ControlFlow::WaitUntil(self.started_at + deadline));
        } else {
            event_loop.set_control_flow(ControlFlow::Wait);
        }
    }
}

const SCALE_MIN: f32 = 0.25;
const SCALE_MAX: f32 = 8.0;

fn apply_scales<G: GraphicsBackend>(graphics: &mut G, os_scale: f32, scales: Scales) {
    graphics.set_scale(scales.physical(os_scale));
    graphics.text().set_text_scale(scales.text);
}

fn logical_position(position: PhysicalPosition<f64>, scale_factor: f32) -> LogicalPoint {
    LogicalPoint {
        x: (position.x / scale_factor as f64) as f32,
        y: (position.y / scale_factor as f64) as f32,
    }
}

/// the composition an input method event updates, an ended one clears it
fn composition(ime: Ime) -> Option<Input<f32>> {
    match ime {
        Ime::Preedit(text, cursor) => Some(Input::Composition { text, cursor }),
        Ime::Disabled => Some(Input::Composition {
            text: String::new(),
            cursor: None,
        }),
        Ime::Enabled | Ime::Commit(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preedit_becomes_a_composition() {
        assert_eq!(
            composition(Ime::Preedit("ni".into(), Some((1, 2)))),
            Some(Input::Composition {
                text: "ni".into(),
                cursor: Some((1, 2)),
            })
        );
        assert_eq!(
            composition(Ime::Preedit(String::new(), None)),
            composition(Ime::Disabled)
        );
        assert_eq!(composition(Ime::Enabled), None);
        assert_eq!(composition(Ime::Commit("x".into())), None);
    }

    #[test]
    fn pointer_positions_divide_by_the_os_scale_times_zoom() {
        let physical = PhysicalPosition::new(300.0, 150.0);
        for (os, zoom, expected) in [
            (1.0, 1.0, (300.0, 150.0)),
            (2.0, 1.5, (100.0, 50.0)),
            (1.5, 0.5, (400.0, 200.0)),
        ] {
            let scale = Scales::new(zoom, 3.0).physical(os);
            let logical = logical_position(physical, scale);
            assert_eq!((logical.x, logical.y), expected, "{os} {zoom}");
            // the text scale never changes pointer coordinates
            assert_eq!(logical_position(physical, Scales::new(zoom, 1.0).physical(os)), logical);
            // painting multiplies by the same scale so a click lands on the pixel it hit
            assert_eq!((logical.x * scale, logical.y * scale), (300.0, 150.0));
        }
    }
}
