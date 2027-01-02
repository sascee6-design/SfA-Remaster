//! Window loop. Same title, borderless fullscreen, Escape-hold exit as the archive.

use std::sync::Arc;
use std::time::{Duration, Instant};

use winit::application::ApplicationHandler;
use winit::event::{ElementState, KeyEvent, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{Fullscreen, Window, WindowAttributes, WindowId};

use crate::entry::Sprite;
use crate::gpu::Gpu;
use crate::halt;

const TITLE: &str = "Linux-Subsystem-for-Arxumbra";
const EXIT_HOLD: Duration = Duration::from_secs(7);
const HOLD_TICK: Duration = Duration::from_millis(250);

struct App {
    entries: Vec<Sprite>,
    window: Option<Arc<Window>>,
    gpu: Option<Gpu>,
    esc_since: Option<Instant>,
}

impl ApplicationHandler for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attrs = WindowAttributes::default()
            .with_title(TITLE)
            .with_decorations(false)
            .with_fullscreen(Some(Fullscreen::Borderless(el.primary_monitor())));
        let window = match el.create_window(attrs) {
            Ok(window) => Arc::new(window),
            Err(_) => halt(),
        };
        let mut gpu = match Gpu::new(Arc::clone(&window), &self.entries) {
            Some(gpu) => gpu,
            None => halt(),
        };
        gpu.render();
        window.request_redraw();
        self.window = Some(window);
        self.gpu = Some(gpu);
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _: WindowId, ev: WindowEvent) {
        match ev {
            WindowEvent::Resized(sz) => {
                if let Some(gpu) = &mut self.gpu {
                    gpu.resize(sz.width, sz.height);
                    gpu.render();
                }
            }
            WindowEvent::RedrawRequested => {
                if let Some(gpu) = &mut self.gpu {
                    gpu.render();
                }
            }
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        physical_key: PhysicalKey::Code(KeyCode::Escape),
                        state,
                        ..
                    },
                ..
            } => {
                let now = Instant::now();
                match state {
                    ElementState::Pressed => {
                        let since = *self.esc_since.get_or_insert(now);
                        if now.saturating_duration_since(since) >= EXIT_HOLD {
                            std::process::exit(0);
                        }
                        el.set_control_flow(ControlFlow::WaitUntil(now + HOLD_TICK));
                    }
                    ElementState::Released => {
                        self.esc_since = None;
                        el.set_control_flow(ControlFlow::Wait);
                    }
                }
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        match self.esc_since {
            Some(since) => {
                let now = Instant::now();
                if now.saturating_duration_since(since) >= EXIT_HOLD {
                    std::process::exit(0);
                }
                el.set_control_flow(ControlFlow::WaitUntil(now + HOLD_TICK));
            }
            None => el.set_control_flow(ControlFlow::Wait),
        }
    }
}

pub fn run_window(entries: &[Sprite]) {
    let el = match EventLoop::new() {
        Ok(el) => el,
        Err(_) => halt(),
    };
    el.set_control_flow(ControlFlow::Wait);
    let mut app = App {
        entries: entries.to_vec(),
        window: None,
        gpu: None,
        esc_since: None,
    };
    match el.run_app(&mut app) {
        Ok(()) | Err(_) => {}
    }
}
