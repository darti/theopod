//! The Épisodes list renders only the rows near the viewport (t-462).

use std::time::{Duration, Instant};

use slint::platform::software_renderer::{
    MinimalSoftwareWindow, RenderingRotation, RepaintBufferType, Rgb565Pixel,
};

use super::*;

fn month(count: i32) -> Vec<Episode> {
    (0..count)
        .map(|i| episode(100 + i, DownloadState::Downloaded))
        .collect()
}

/// The fastest frame of the Épisodes list, scrolled a little between
/// frames: the cost of a scroll frame without the noise.
fn scroll_frame(ui: &Ui) -> Duration {
    let window = ui.window.window();
    window.take_snapshot().expect("render the list");
    (0..60)
        .map(|i| {
            ui.scroll(if i % 20 < 10 { 7.0 } else { -7.0 });
            let start = Instant::now();
            window.take_snapshot().expect("render the list");
            start.elapsed()
        })
        .min()
        .unwrap_or_default()
}

// Regression (t-462): the renderer walked every row of the month each
// frame, off-screen ones included: about 110 ms a frame on the board while
// scrolling 50 episodes, against 30 ms for the months. A frame must cost
// the same whatever the length of the list.
#[test]
fn ui_episodes_scroll_frame_cost_does_not_grow_with_the_list() {
    let ui = Ui::new(month(4), &[]);
    ui.boot(); // The show's month: its episodes.
    let short = scroll_frame(&ui);
    let pod = ui.window.global::<Pod>();
    pod.set_episodes(ModelRc::from(Rc::new(VecModel::from(month(400)))));
    let long = scroll_frame(&ui);

    assert_that!(long.as_secs_f64()).is_less_than(2.0 * short.as_secs_f64());
}

// Regression (t-462): only the rows near the viewport exist; the end of a
// long list still scrolls in and its rows still play.
#[test]
fn ui_episodes_scrolled_to_the_end_plays_a_last_row() {
    let ui = Ui::new(month(50), &[]);
    ui.boot();
    ui.scroll(100_000.0);
    ui.tap(184.0, 300.0); // Expand a row near the end.
    ui.boot(); // Lire.

    let played = ui
        .calls()
        .iter()
        .find_map(|call| call.strip_prefix("play ").map(str::to_owned))
        .and_then(|id| id.parse::<i32>().ok());
    assert_that!(played).is_some().is_greater_than(140);
}

/// The device's platform: one software window redrawing only what changed
/// into a framebuffer kept between frames (`RepaintBufferType::ReusedBuffer`).
struct Device {
    window: Rc<MinimalSoftwareWindow>,
}

impl slint::platform::Platform for Device {
    fn create_window_adapter(
        &self,
    ) -> Result<Rc<dyn slint::platform::WindowAdapter>, slint::PlatformError> {
        Ok(self.window.clone())
    }
}

/// Redraws what changed into `frame`, as the device does; panics when a
/// pixel changed outside the dirty region (the board flushes only that).
fn redraw(window: &MinimalSoftwareWindow, frame: &mut [Rgb565Pixel], width: usize) {
    let before = frame.to_vec();
    window.draw_if_needed(|renderer| {
        let region = renderer.render(frame, width);
        let dirty = |i: usize| {
            let (x, y) = ((i % width) as i32, (i / width) as i32);
            region.iter().any(|(at, size)| {
                x >= at.x
                    && y >= at.y
                    && x < at.x + size.width as i32
                    && y < at.y + size.height as i32
            })
        };
        let outside = (0..frame.len())
            .filter(|&i| frame[i] != before[i] && !dirty(i))
            .count();
        assert_that!(outside).is_equal_to(0);
    });
}

/// The whole frame drawn afresh.
fn fresh(window: &MinimalSoftwareWindow, width: usize, height: usize) -> Vec<Rgb565Pixel> {
    let mut frame = vec![Rgb565Pixel::default(); width * height];
    window.request_redraw();
    window.draw_if_needed(|renderer| {
        renderer.set_repaint_buffer_type(RepaintBufferType::NewBuffer);
        renderer.render(&mut frame, width);
        renderer.set_repaint_buffer_type(RepaintBufferType::ReusedBuffer);
    });
    frame
}

/// The steps of a frame where the kept frame differs from a fresh one,
/// dragging a list of 50 rows in a `size` view rendered `rotation`.
fn stale_frames(size: PhysicalSize, rotation: RenderingRotation) -> Vec<(usize, usize)> {
    let window = MinimalSoftwareWindow::new(RepaintBufferType::ReusedBuffer);
    slint::platform::set_platform(Box::new(Device {
        window: window.clone(),
    }))
    .expect("install the device platform");
    super::OWN_PLATFORM.set(true);
    // The panel is portrait; a landscape view is drawn turned.
    let (width, height) = (PORTRAIT.width as usize, PORTRAIT.height as usize);
    let ui = Ui::with(month(50), &[], &[SHOW], size);
    window.draw_if_needed(|renderer| renderer.set_rendering_rotation(rotation));
    ui.window.show().expect("show the window");
    ui.boot(); // The show's month: its episodes.
    let mut frame = vec![Rgb565Pixel::default(); width * height];
    window.request_redraw();
    redraw(&window, &mut frame, width);

    let win = ui.window.window();
    let x = size.width as f32 / 2.0;
    let mut stale = Vec::new();
    let mut step = 0;
    let mut check = |frame: &mut Vec<Rgb565Pixel>| {
        redraw(&window, frame, width);
        let full = fresh(&window, width, height);
        let wrong = frame.iter().zip(&full).filter(|(a, b)| a != b).count();
        if wrong > 0 {
            stale.push((step, wrong));
        }
        step += 1;
    };
    // Flicks up then down: moves every 30 ms, then the fling animates.
    for (from, by) in [
        (300.0, -24.0),
        (300.0, -24.0),
        (300.0, -24.0),
        (120.0, 24.0),
    ] {
        let mut y: f32 = from;
        win.dispatch_event(WindowEvent::PointerPressed {
            position: LogicalPosition::new(x, y),
            button: PointerEventButton::Left,
        });
        for _ in 0..7 {
            i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(30));
            slint::platform::update_timers_and_animations();
            y += by;
            win.dispatch_event(WindowEvent::PointerMoved {
                position: LogicalPosition::new(x, y),
            });
            check(&mut frame);
        }
        win.dispatch_event(WindowEvent::PointerReleased {
            position: LogicalPosition::new(x, y),
            button: PointerEventButton::Left,
        });
        for _ in 0..40 {
            i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(30));
            slint::platform::update_timers_and_animations();
            check(&mut frame);
        }
    }
    stale
}

// Regression (t-462): rows created and destroyed by the scroll must not
// leave stale pixels on the board, which redraws only the dirty region of
// the frame it keeps: after each frame of a drag and its fling, the kept
// frame must match a fresh one.
#[test]
fn ui_episodes_drag_partial_redraw_matches_a_full_one_in_portrait() {
    assert_that!(stale_frames(PORTRAIT, RenderingRotation::NoRotation)).is_empty();
}

#[test]
fn ui_episodes_drag_partial_redraw_matches_a_full_one_in_landscape() {
    assert_that!(stale_frames(LANDSCAPE, RenderingRotation::Rotate90)).is_empty();
}
