//! Handwriting's bridge (t-408, ADR-0057): `Pod.ink-*` drives an
//! `InkSession`, whose edits reach the focused field as window key events,
//! like `bind_keyboard`'s, once the current handler has returned. Clear,
//! Accept and Cancel bump `ink-cleared`, `ink-done` and `ink-cancelled`
//! after the keys before them. Nothing is logged: the text may be a password.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;
use std::time::Duration;

use slint::{ComponentHandle, Global, ModelRc, SharedString, Timer, TimerMode, VecModel};
use theo_ink::{Control, Edit, InkSession, Point, Raster, Scores};

use crate::Pod;
use crate::bind_keyboard::KeyEdit;

/// How often the session checks for the end of a character.
const POLL: Duration = Duration::from_millis(50);

/// Something done to the session, given where its edits go.
type Act<'a, C> = dyn Fn(&mut InkSession<C>, &mut dyn FnMut(Edit) -> bool) + 'a;

/// What reaches the window, in order.
enum Step {
    Key(KeyEdit),
    Clear,
    Done,
    Cancelled,
}

/// Binds `window`'s `Pod.ink-*` to a session classifying with `classify`
/// on the clock `now` (ms); keep the returned poll timer alive.
pub fn connect<W, C>(window: &W, classify: C, now: impl Fn() -> u64 + 'static) -> Timer
where
    W: ComponentHandle + 'static,
    for<'a> Pod<'a>: Global<'a, W>,
    C: Fn(&Raster) -> Scores + 'static,
{
    let session = Rc::new(RefCell::new(InkSession::new(classify)));
    let queue: Rc<RefCell<VecDeque<Step>>> = Rc::default();
    let drain = Rc::new(Timer::default());
    // Keys queued since `ink-room` last changed: not in the field yet.
    let typed = Rc::new(Cell::new((0, i32::MIN)));
    let weak = window.as_weak();

    // Applies the session's edits, then shows its state.
    let run = Rc::new(move |act: &Act<'_, C>| {
        let Some(window) = weak.upgrade() else { return };
        let pod = window.global::<Pod>();
        let mut out = |edit: Edit| {
            let step = match edit {
                Edit::Key(_) | Edit::Upper(_) => {
                    let (count, seen) = typed.get();
                    let room = pod.get_ink_room();
                    let count = if room == seen { count } else { 0 };
                    if room - count <= 0 {
                        return false;
                    }
                    typed.set((count + 1, room));
                    let text = match edit {
                        Edit::Upper(c) => c.to_uppercase().collect(),
                        Edit::Key(k) => k.to_owned(),
                        _ => String::new(),
                    };
                    Step::Key(KeyEdit::Type(text))
                }
                Edit::Erase => Step::Key(KeyEdit::Erase),
                Edit::Clear => Step::Clear,
                Edit::Accept => Step::Done,
                Edit::Cancel => Step::Cancelled,
            };
            queue.borrow_mut().push_back(step);
            true
        };
        let mut session = session.borrow_mut();
        act(&mut session, &mut out);
        pod.set_ink_path(SharedString::from(session.path()));
        let candidates: Vec<SharedString> = session
            .candidates()
            .iter()
            .map(|c| SharedString::from(*c))
            .collect();
        pod.set_ink_candidates(ModelRc::new(VecModel::from(candidates)));
        pod.set_ink_shift(session.shift().to_raw());
        pod.set_ink_mode(session.mode().to_raw());
        drop(session);
        if !queue.borrow().is_empty() {
            let (queue, weak) = (queue.clone(), window.as_weak());
            drain.start(TimerMode::SingleShot, Duration::ZERO, move || {
                flush(&queue, &weak)
            });
        }
    });

    let pod = window.global::<Pod>();
    let now = Rc::new(now);
    let r = run.clone();
    pod.on_ink_box(move |_, _, w, h| r(&|s, _| s.set_box(w, h)));
    let (r, t) = (run.clone(), now.clone());
    pod.on_ink_down(move |x, y| r(&|s, _| s.down(Point { x, y }, t())));
    let (r, t) = (run.clone(), now.clone());
    pod.on_ink_move(move |x, y| r(&|s, _| s.moved(Point { x, y }, t())));
    let (r, t) = (run.clone(), now.clone());
    pod.on_ink_up(move || r(&|s, _| s.up(t())));
    let (r, t) = (run.clone(), now.clone());
    pod.on_ink_control(move |kind, arg| {
        if let Some(c) = Control::from_raw(kind, arg) {
            r(&|s, out| s.control(c, t(), &mut |e| out(e)));
        }
    });
    let poll = Timer::default();
    poll.start(TimerMode::Repeated, POLL, move || {
        run(&|s, out| {
            s.poll(now(), &mut |e| out(e));
        });
    });
    poll
}

/// Sends the queued steps to the window, in order.
fn flush<W>(queue: &RefCell<VecDeque<Step>>, weak: &slint::Weak<W>)
where
    W: ComponentHandle,
    for<'a> Pod<'a>: Global<'a, W>,
{
    let Some(window) = weak.upgrade() else { return };
    let pod = window.global::<Pod>();
    loop {
        let Some(step) = queue.borrow_mut().pop_front() else {
            break;
        };
        match step {
            Step::Key(edit) => edit
                .events()
                .into_iter()
                .for_each(|e| window.window().dispatch_event(e)),
            Step::Clear => pod.set_ink_cleared(pod.get_ink_cleared().wrapping_add(1)),
            Step::Done => pod.set_ink_done(pod.get_ink_done().wrapping_add(1)),
            Step::Cancelled => pod.set_ink_cancelled(pod.get_ink_cancelled().wrapping_add(1)),
        }
    }
}
