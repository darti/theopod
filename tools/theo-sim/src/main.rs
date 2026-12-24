//! Opens the firmware UI (`ui/main.slint`) in a host window.

mod bind;
mod bind_alarm;
mod bind_ink;
mod bind_keyboard;
mod bind_search;
mod bind_wifi;
mod keys;
mod zoom;

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::time::{Duration, Instant};

use i_slint_backend_winit::{EventResult, WinitWindowAccessor, winit};
use slint::platform::{Key, WindowEvent};
use slint::{ComponentHandle, PhysicalSize};
use theo_sim::snapshot;
use theo_sim::{Backend, Boot, BootAction, Clock, LONG_PRESS_MS, Orientation, Rotation, Scenario};

use bind::PodModels;
use bind_alarm::AlarmModels;
use keys::{Action, ButtonTarget};

slint::include_modules!();

/// Update period: 4 Hz, the contract's update cap. Only the tick pushes to
/// the windows, so input never exceeds it.
const TICK: Duration = Duration::from_millis(250);

/// Resizes `window` to `size` unless it already has it.
fn fit(window: &slint::Window, size: PhysicalSize) {
    if let Some(size) = zoom::resize_to(window.size(), size) {
        window.set_size(size);
    }
}

/// Where snapshots go: `<workspace>/target/sim`.
fn snapshot_dir() -> PathBuf {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    // tools/theo-sim -> workspace root.
    manifest
        .ancestors()
        .nth(2)
        .unwrap_or(manifest)
        .join("target")
        .join("sim")
}

/// Everything the simulator mutates, shared by timer, callbacks and hooks.
struct Sim {
    backend: Rc<RefCell<Backend>>,
    models: Rc<PodModels>,
    alarm_models: AlarmModels,
    search: Rc<bind_search::Search>,
    clock: RefCell<Clock>,
    rotation: RefCell<Rotation>,
    boot: RefCell<Boot>,
    /// Where the BOOT press went, for its release.
    boot_router: RefCell<keys::BootRouter>,
    started: Instant,
    /// Error shown in the summary until the next user action.
    notice: RefCell<Option<String>>,
    /// The device window has the OS keyboard focus.
    device_focused: Cell<bool>,
    device: slint::Weak<MainWindow>,
    control: slint::Weak<ControlWindow>,
    gallery: slint::Weak<GalleryWindow>,
}

impl Sim {
    /// Writes the backend into both windows; only the tick calls it (4 Hz).
    fn refresh(&self) {
        let mut backend = self.backend.borrow_mut();
        if let Some(device) = self.device.upgrade() {
            self.search.push(&mut backend, &device.global::<Pod>());
            bind::push(&backend, &self.models, &device.global::<Pod>());
            bind_alarm::push(&backend, &self.alarm_models, &device.global::<Pod>());
            let wifi = backend.wifi();
            bind_wifi::push(wifi.on(), &wifi.view(), &device.global::<Pod>());
        }
        if let Some(control) = self.control.upgrade() {
            let speed = self.clock.borrow().speed();
            control.set_scenario_name(backend.scenario().name().into());
            control.set_speed(i32::try_from(speed).unwrap_or(1));
            let mut summary = format!(
                "{}\n{}",
                bind::summary(&backend, speed),
                bind_alarm::summary(&backend)
            );
            if let Some(notice) = self.notice.borrow().as_deref() {
                summary = format!("{notice}\n{summary}");
            }
            control.set_summary(summary.into());
        }
    }

    fn tick(&self) {
        let now = Instant::now();
        // The clock keeps advancing while asleep: only the alarm runs then.
        let elapsed = self.clock.borrow_mut().advance(now);
        self.backend.borrow_mut().tick(elapsed);
        self.wake_on_ring();
        let stop = self.boot.borrow_mut().poll(self.now_ms(now));
        self.boot_action(stop);
        self.refresh();
        self.fit_windows();
    }

    /// Restores the window sizes and the control-window zoom.
    ///
    /// With `SLINT_SCALE_FACTOR=1` on a Retina display, a live reload resized
    /// the windows from their physical size taken as logical (the height
    /// doubled at every reload). The native scale factor is only known once
    /// winit has created the window, after the event loop starts. This also
    /// undoes any manual resize of the windows: their size is fixed.
    fn fit_windows(&self) {
        let (width, height) = self.rotation.borrow().orientation().size();
        let board = PhysicalSize::new(width, height);
        if let Some(device) = self.device.upgrade() {
            fit(device.window(), board);
        }
        if let Some(gallery) = self.gallery.upgrade()
            && gallery.window().is_visible()
        {
            fit(gallery.window(), board);
        }
        if let Some(control) = self.control.upgrade() {
            let scale = control.global::<SimScale>();
            let native = control
                .window()
                .with_winit_window(|window| window.scale_factor());
            let slint = control.window().scale_factor();
            let base = (scale.get_base_width(), scale.get_base_height());
            let wanted = zoom::control_fit(native, slint, scale.get_zoom(), base);
            if let Some(z) = wanted.zoom {
                scale.set_zoom(z);
            }
            fit(control.window(), wanted.size);
        }
    }

    /// Milliseconds since start, the BOOT button's time base.
    fn now_ms(&self, now: Instant) -> u64 {
        u64::try_from(now.saturating_duration_since(self.started).as_millis()).unwrap_or(u64::MAX)
    }

    fn boot_action(&self, action: Option<BootAction>) {
        match action {
            Some(BootAction::Forward(event)) => self.forward(event),
            Some(BootAction::Stop) => self.sleep(),
            Some(BootAction::Wake) => self.wake(),
            None => {}
        }
    }

    /// Delivers a BOOT change as the firmware's Return key.
    fn forward(&self, event: theo_drivers::ButtonEvent) {
        self.dispatch_key(Key::Return, &[event]);
    }

    /// Delivers a short PWR press to the UI as Escape ("back").
    fn pwr(&self) {
        self.dispatch_key(
            Key::Escape,
            &[
                theo_drivers::ButtonEvent::Pressed,
                theo_drivers::ButtonEvent::Released,
            ],
        );
    }

    /// Sends `events` of `key` to the device window.
    fn dispatch_key(&self, key: Key, events: &[theo_drivers::ButtonEvent]) {
        let Some(device) = self.device.upgrade() else {
            return;
        };
        let window = device.window();
        let text: slint::SharedString = key.into();
        // The window may be inactive (Return typed in the control window), and
        // an inactive window may drop key events: activate it for the event
        // only, then give the activation back to the OS state (R4).
        let focused = self.device_focused.get();
        if !focused {
            window.dispatch_event(WindowEvent::WindowActiveChanged(true));
        }
        for event in events {
            let text = text.clone();
            window.dispatch_event(match event {
                theo_drivers::ButtonEvent::Pressed => WindowEvent::KeyPressed { text },
                theo_drivers::ButtonEvent::Released => WindowEvent::KeyReleased { text },
            });
        }
        if !focused {
            window.dispatch_event(WindowEvent::WindowActiveChanged(false));
        }
    }

    fn sleep(&self) {
        self.boot.borrow_mut().sleep();
        self.backend.borrow_mut().sleep();
        if let Some(device) = self.device.upgrade() {
            let _ = device.hide();
        }
        if let Some(control) = self.control.upgrade() {
            control.set_device_awake(false);
        }
    }

    fn wake(&self) {
        self.boot.borrow_mut().wake();
        self.backend.borrow_mut().wake();
        if let Some(device) = self.device.upgrade() {
            let _ = device.show();
        }
        self.resize(self.rotation.borrow().orientation());
        if let Some(control) = self.control.upgrade() {
            control.set_device_awake(true);
        }
    }

    /// Shows the device again when a ring woke the backend.
    fn wake_on_ring(&self) {
        let rang = !self.boot.borrow().is_awake() && !self.backend.borrow().asleep();
        if rang {
            self.wake();
        }
    }

    /// Focus left a window: the BOOT key-up will never arrive.
    fn boot_focus_lost(&self) {
        self.boot_router.borrow_mut().clear();
        let action = self.boot.borrow_mut().reset();
        self.boot_action(action);
    }

    /// Saves the device window, and the gallery when it is shown.
    fn snapshot(&self) {
        if let Some(device) = self.device.upgrade() {
            self.save("device", device.window());
        }
        if let Some(gallery) = self.gallery.upgrade()
            && gallery.window().is_visible()
        {
            self.save("gallery", gallery.window());
        }
    }

    /// Saves `window` as a `label` snapshot; a failure becomes the notice.
    fn save(&self, label: &str, window: &slint::Window) {
        match snapshot::save(window, label, &snapshot_dir()) {
            Ok(path) => println!("snapshot ({label}): {}", path.display()),
            Err(error) => {
                let message = format!(
                    "snapshot ({label}) failed: {}",
                    snafu::Report::from_error(&error)
                );
                eprintln!("{message}");
                *self.notice.borrow_mut() = Some(message);
            }
        }
    }

    /// Whether BOOT and PWR go to the device or to the gallery's keyboard.
    fn button_target(&self) -> ButtonTarget {
        self.gallery
            .upgrade()
            .map_or(ButtonTarget::Device, |gallery| {
                keys::button_target(
                    self.boot.borrow().is_awake(),
                    gallery.window().is_visible(),
                    gallery.get_page(),
                )
            })
    }

    /// BOOT (on release) and PWR on the gallery's Clavier and Écriture pages.
    fn gallery_button(&self, action: Action) {
        let Some(gallery) = self.gallery.upgrade() else {
            return;
        };
        match action {
            Action::BootRelease => gallery.invoke_boot(),
            Action::Pwr => gallery.invoke_pwr(),
            _ => {}
        }
    }

    /// Shows or hides the design-system gallery.
    fn toggle_gallery(&self) {
        let Some(gallery) = self.gallery.upgrade() else {
            return;
        };
        // Read from the window: its own close button hides it too.
        let shown = !gallery.window().is_visible();
        let result = if shown {
            // Sized first, so it never appears at a stale orientation.
            self.resize(self.rotation.borrow().orientation());
            gallery
                .show()
                .map_err(|error| format!("gallery show: {error}"))
        } else {
            gallery
                .hide()
                .map_err(|error| format!("gallery hide: {error}"))
        };
        if let Err(message) = result {
            *self.notice.borrow_mut() = Some(message);
        }
    }

    fn resize(&self, orientation: Orientation) {
        let (width, height) = orientation.size();
        if let Some(device) = self.device.upgrade() {
            device.window().set_size(PhysicalSize::new(width, height));
        }
        // The gallery follows the device orientation.
        if let Some(gallery) = self.gallery.upgrade() {
            gallery.window().set_size(PhysicalSize::new(width, height));
        }
    }

    /// Applies a simulator action; the next tick shows the result.
    fn act(&self, action: Action) {
        // Asleep, the device ignores everything but BOOT (and snapshots).
        if !self.boot.borrow().is_awake() && !keys::allowed_while_asleep(action) {
            return;
        }
        // A new user action dismisses the previous notice.
        self.notice.borrow_mut().take();
        match action {
            Action::Scenario(index) => {
                if let Some(scenario) = Scenario::from_index(index) {
                    self.backend.borrow_mut().set_scenario(scenario);
                }
            }
            Action::ToggleSpeed => self.clock.borrow_mut().toggle_speed(),
            Action::Rotate => {
                let flipped = self.rotation.borrow_mut().request();
                if let Some(orientation) = flipped {
                    self.resize(orientation);
                }
            }
            Action::VolumeUp => bind::apply(&mut self.backend.borrow_mut(), bind::Intent::VolumeUp),
            Action::VolumeDown => {
                bind::apply(&mut self.backend.borrow_mut(), bind::Intent::VolumeDown);
            }
            Action::Wifi => {
                let mut backend = self.backend.borrow_mut();
                let on = backend.wifi_available();
                backend.set_wifi(!on);
            }
            Action::Charge => {
                let mut backend = self.backend.borrow_mut();
                let charging = backend.charging();
                backend.set_charging(!charging);
            }
            // The gallery acts on the release; its press only latches.
            Action::BootPress => {
                let target = self.boot_router.borrow_mut().press(self.button_target());
                if target == ButtonTarget::Device {
                    let boot = self.boot.borrow_mut().pressed(self.now_ms(Instant::now()));
                    self.boot_action(boot);
                }
            }
            Action::BootRelease => {
                let target = self.boot_router.borrow_mut().release(self.button_target());
                if target == ButtonTarget::Gallery {
                    self.gallery_button(action);
                } else {
                    let boot = self.boot.borrow_mut().released(self.now_ms(Instant::now()));
                    self.boot_action(boot);
                }
            }
            Action::Pwr if self.button_target() == ButtonTarget::Gallery => {
                self.gallery_button(action);
            }
            Action::Snapshot => self.snapshot(),
            Action::JumpToAlarm => {
                self.backend.borrow_mut().jump_to_next_alarm();
                self.wake_on_ring();
            }
            Action::RingNow => {
                self.backend.borrow_mut().ring_now();
                self.wake_on_ring();
            }
            Action::Gallery => self.toggle_gallery(),
            Action::Pwr => self.pwr(),
        }
    }

    fn pointer(&self, down: bool) {
        let flipped = self.rotation.borrow_mut().pointer(down);
        if let Some(orientation) = flipped {
            self.resize(orientation);
        }
    }

    /// Routes a winit event of the device window.
    fn device_event(&self, event: &winit::event::WindowEvent) -> EventResult {
        use winit::event::{ElementState, WindowEvent};
        use winit::keyboard::{Key, NamedKey};
        match event {
            WindowEvent::KeyboardInput { event, .. } => {
                let text = match &event.logical_key {
                    Key::Character(text) => text.as_str(),
                    Key::Named(NamedKey::Enter) => keys::RETURN,
                    Key::Named(NamedKey::Escape) => keys::ESCAPE,
                    _ => return EventResult::Propagate,
                };
                // Mapped keys never reach the firmware UI directly: Return goes through
                // BOOT and Escape through PWR, which re-inject them.
                let Some(pressed) = keys::action_for(text) else {
                    return EventResult::Propagate;
                };
                let action = match event.state {
                    ElementState::Pressed => Some(pressed),
                    ElementState::Released => keys::release_for(text),
                };
                if let Some(action) = action
                    && !event.repeat
                {
                    self.act(action);
                }
                EventResult::PreventDefault
            }
            WindowEvent::Focused(true) => {
                self.device_focused.set(true);
                EventResult::Propagate
            }
            WindowEvent::Focused(false) => {
                self.device_focused.set(false);
                self.boot_focus_lost();
                // The button-up will never arrive either: release the pointer
                // so a deferred rotation applies instead of waiting forever.
                self.pointer(false);
                EventResult::Propagate
            }
            WindowEvent::MouseInput { state, .. } => {
                self.pointer(*state == ElementState::Pressed);
                EventResult::Propagate
            }
            _ => EventResult::Propagate,
        }
    }
}

fn main() -> Result<(), slint::PlatformError> {
    slint::BackendSelector::new()
        .backend_name("winit".into())
        .renderer_name("software".into())
        .select()?;

    let device = MainWindow::new()?;
    let control = ControlWindow::new()?;
    let gallery = GalleryWindow::new()?;
    bind_keyboard::connect_keys(&gallery.global::<Pod>(), &gallery);
    let started_ink = Instant::now();
    let _ink_poll = bind_ink::connect(&gallery, theo_ink::classify, move || {
        u64::try_from(started_ink.elapsed().as_millis()).unwrap_or(u64::MAX)
    });
    bind_wifi::gallery_sample(&gallery.global::<Pod>());

    let (width, height) = Orientation::Portrait.size();
    device.window().set_size(PhysicalSize::new(width, height));
    gallery.window().set_size(PhysicalSize::new(width, height));

    let backend = Rc::new(RefCell::new(Backend::new(Scenario::Normal)));
    let models = Rc::new(PodModels::install(&device.global::<Pod>()));
    bind::connect(&backend, &device.global::<Pod>());
    bind_wifi::connect(&backend, &device.global::<Pod>());
    // THEO_SIM_WELCOME=1: a pod whose language was never chosen, so the UI
    // starts on the welcome (t-415).
    if std::env::var_os("THEO_SIM_WELCOME").is_some_and(|value| value == "1") {
        device.global::<Pod>().set_language_chosen(false);
    }
    // Réinitialiser l'appareil (t-445): the firmware restarts into a blank
    // pod; the simulator resets its backend and shows the welcome again.
    device.global::<Pod>().on_factory_reset({
        let backend = backend.clone();
        let device = device.as_weak();
        move || {
            eprintln!("factory-reset");
            backend.borrow_mut().factory_reset();
            if let Some(device) = device.upgrade() {
                device.global::<Pod>().set_language_chosen(false);
            }
        }
    });
    let search = bind_search::Search::install(&device.global::<Pod>());
    bind_search::Search::connect(&search, &backend, &device);
    bind_keyboard::connect_edit(&device.global::<TextEdit>());
    bind_keyboard::connect_keys(&device.global::<Pod>(), &device);
    let alarm_models = AlarmModels::install(&device.global::<Pod>());
    bind_alarm::connect(&backend, &device.global::<Pod>());

    let started = Instant::now();
    let sim = Rc::new(Sim {
        backend,
        models,
        alarm_models,
        search,
        clock: RefCell::new(Clock::new(started)),
        rotation: RefCell::new(Rotation::new()),
        boot: RefCell::new(Boot::new(LONG_PRESS_MS)),
        boot_router: RefCell::new(keys::BootRouter::default()),
        started,
        notice: RefCell::new(None),
        device_focused: Cell::new(false),
        device: device.as_weak(),
        control: control.as_weak(),
        gallery: gallery.as_weak(),
    });

    // Weak handles: windows and callbacks must not keep `Sim` alive in a cycle.
    let weak: Weak<Sim> = Rc::downgrade(&sim);
    // Éteindre (t-495): the firmware's BOOT-held stop.
    device.global::<Pod>().on_power_off({
        let weak = weak.clone();
        move || {
            if let Some(sim) = weak.upgrade() {
                sim.sleep();
            }
        }
    });
    let forward = |f: fn(&Sim, Action), action: Action| {
        let weak = weak.clone();
        move || {
            if let Some(sim) = weak.upgrade() {
                f(&sim, action);
            }
        }
    };
    let act = |sim: &Sim, action: Action| sim.act(action);
    control.on_scenario({
        let weak = weak.clone();
        move |index| {
            if let Some(sim) = weak.upgrade() {
                sim.act(Action::Scenario(index));
            }
        }
    });
    control.on_toggle_speed(forward(act, Action::ToggleSpeed));
    control.on_rotate(forward(act, Action::Rotate));
    control.on_volume_up(forward(act, Action::VolumeUp));
    control.on_volume_down(forward(act, Action::VolumeDown));
    control.on_wifi(forward(act, Action::Wifi));
    control.on_charge(forward(act, Action::Charge));
    control.on_key_pressed({
        let weak = weak.clone();
        move |text| {
            if let Some(sim) = weak.upgrade()
                && let Some(action) = keys::action_for(text.as_str())
            {
                sim.act(action);
            }
        }
    });
    control.on_key_released({
        let weak = weak.clone();
        move |text| {
            if let Some(sim) = weak.upgrade()
                && let Some(action) = keys::release_for(text.as_str())
            {
                sim.act(action);
            }
        }
    });
    control.on_snapshot(forward(act, Action::Snapshot));
    control.on_jump_to_alarm(forward(act, Action::JumpToAlarm));
    control.on_ring_now(forward(act, Action::RingNow));
    control.on_gallery(forward(act, Action::Gallery));
    control.on_pwr(forward(act, Action::Pwr));
    control.on_boot_pressed(forward(act, Action::BootPress));
    control.on_boot_released(forward(act, Action::BootRelease));
    control.on_boot_focus_lost({
        let weak = weak.clone();
        move || {
            if let Some(sim) = weak.upgrade() {
                sim.boot_focus_lost();
            }
        }
    });
    control.on_wake({
        let weak = weak.clone();
        move || {
            if let Some(sim) = weak.upgrade() {
                sim.wake();
            }
        }
    });
    device.window().on_winit_window_event({
        let weak = weak.clone();
        move |_window, event| match weak.upgrade() {
            Some(sim) => sim.device_event(event),
            None => EventResult::Propagate,
        }
    });

    sim.refresh();
    let timer = slint::Timer::default();
    timer.start(slint::TimerMode::Repeated, TICK, {
        let weak = weak.clone();
        move || {
            if let Some(sim) = weak.upgrade() {
                sim.tick();
            }
        }
    });

    // Closing the device window ends the simulator (sleep only hides it).
    device.window().on_close_requested(|| {
        let _ = slint::quit_event_loop();
        slint::CloseRequestResponse::HideWindow
    });

    device.show()?;
    control.show()?;
    // The scale factor is only known once the window exists.
    let scale = device.window().scale_factor();
    if (scale - 1.0).abs() > f32::EPSILON {
        eprintln!("warning: scale factor is {scale}, expected 1 (SLINT_SCALE_FACTOR=1)");
    }
    let result = slint::run_event_loop();
    drop(timer);
    drop(sim);
    result
}

#[cfg(test)]
#[path = "ui_tests.rs"]
mod ui_tests;
