//! Taking turns to draw, for computers without a graphics card.
//!
//! Windows then draws with WARP, which can crash when two devices draw at the
//! same moment. The window has one device and the [`Renderer`] another. They
//! can't share one: resizing the window needs its device to be idle.
//!
//! [`Renderer`]: crate::render::Renderer

use eframe::{egui, egui_wgpu, wgpu};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::{self, ThreadId};

#[derive(Default)]
pub struct Turns {
    state: Mutex<State>,
    changed: Condvar,
}

#[derive(Default)]
struct State {
    /// Who is drawing, and how many turns they hold.
    current: Option<(ThreadId, usize)>,
    window_waits: bool,
}

/// Ends when dropped, which must happen on the thread that took it.
pub struct Turn(Arc<Turns>);

impl Turns {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Waits until nobody else is drawing. A thread can take several turns at
    /// once. The window goes first, so that long exports don't freeze it.
    fn take(self: &Arc<Self>, window: bool) -> Turn {
        let me = thread::current().id();
        let mut state = self.state();
        loop {
            match state.current {
                Some((owner, count)) if owner == me => {
                    state.current = Some((me, count + 1));
                    break;
                }
                None if window || !state.window_waits => {
                    state.current = Some((me, 1));
                    break;
                }
                _ => {
                    state.window_waits |= window;
                    state = self.changed.wait(state).unwrap_or_else(PoisonError::into_inner);
                }
            }
        }
        if window {
            state.window_waits = false;
        }
        Turn(self.clone())
    }

    pub fn photo(self: &Arc<Self>) -> Turn {
        self.take(false)
    }

    /// Takes a turn that lasts until the frame being built is on the screen:
    /// it is part of the frame's shapes, which are dropped after drawing.
    pub fn window(self: &Arc<Self>, ui: &egui::Ui) {
        let turn = self.take(true);
        let shape = egui_wgpu::Callback::new_paint_callback(ui.ctx().content_rect(), turn);
        ui.painter().add(shape);
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        let mut state = self.0.state();
        state.current = match state.current {
            Some((owner, count)) if count > 1 => Some((owner, count - 1)),
            _ => None,
        };
        self.0.changed.notify_all();
    }
}

impl egui_wgpu::CallbackTrait for Turn {
    fn paint(
        &self,
        _: egui::PaintCallbackInfo,
        _: &mut wgpu::RenderPass<'static>,
        _: &egui_wgpu::CallbackResources,
    ) {
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
    use std::time::Duration;

    #[test]
    fn only_one_thread_draws_at_a_time() {
        let turns = Arc::new(Turns::default());
        let drawing = AtomicUsize::new(0);
        thread::scope(|scope| {
            for window in [true, false, false] {
                let (turns, drawing) = (&turns, &drawing);
                scope.spawn(move || {
                    for _ in 0..200 {
                        let _turn = turns.take(window);
                        let _again = turns.take(window);
                        assert_eq!(drawing.fetch_add(1, SeqCst), 0);
                        thread::yield_now();
                        drawing.fetch_sub(1, SeqCst);
                    }
                });
            }
        });
        assert!(turns.state().current.is_none());
    }

    #[test]
    fn the_window_goes_before_waiting_photos() {
        let turns = Arc::new(Turns::default());
        let window_done = AtomicBool::new(false);
        let first = turns.photo();
        thread::scope(|scope| {
            scope.spawn(|| {
                let _turn = turns.take(true);
                window_done.store(true, SeqCst);
            });
            while !turns.state().window_waits {
                thread::sleep(Duration::from_millis(1));
            }
            scope.spawn(|| {
                let _turn = turns.photo();
                assert!(window_done.load(SeqCst));
            });
            thread::sleep(Duration::from_millis(20));
            drop(first);
        });
    }
}
