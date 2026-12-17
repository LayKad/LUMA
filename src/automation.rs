//! Test-only UI automation (cargo feature `automation`, never in release builds).
//! Reads commands appended to the file named by `LUMA_AUTOMATION` and replays them as
//! egui input, one step per frame. Coordinates are logical points in the window.
//!
//!   click X Y | dbl X Y | rclick X Y | move X Y | scroll X Y DY | key NAME | text STRING

use eframe::egui::{self, Event, Modifiers, PointerButton, Pos2, RawInput, pos2, vec2};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

pub struct Automation {
    steps: Arc<Mutex<VecDeque<Vec<Event>>>>,
    pos: Pos2,
}

impl Automation {
    pub fn start(ctx: egui::Context) -> Option<Self> {
        let path = std::env::var("LUMA_AUTOMATION").ok()?;
        let steps: Arc<Mutex<VecDeque<Vec<Event>>>> = Arc::default();
        let queue = steps.clone();
        std::thread::spawn(move || {
            let mut read = 0usize;
            loop {
                std::thread::sleep(std::time::Duration::from_millis(100));
                let Ok(s) = std::fs::read_to_string(&path) else { continue };
                if s.len() <= read {
                    continue;
                }
                let new = &s[read..];
                let Some(end) = new.rfind('\n') else { continue };
                read += end + 1;
                let mut q = queue.lock().unwrap();
                for line in new[..end].lines() {
                    parse(line.trim(), &mut q);
                }
                drop(q);
                ctx.request_repaint();
            }
        });
        Some(Self { steps, pos: pos2(0.0, 0.0) })
    }

    pub fn inject(&mut self, ctx: &egui::Context, raw: &mut RawInput) {
        let mut q = self.steps.lock().unwrap();
        if let Some(events) = q.pop_front() {
            for e in &events {
                if let Event::PointerMoved(p) = e {
                    self.pos = *p;
                }
            }
            raw.events.extend(events);
        }
        if !q.is_empty() {
            ctx.request_repaint();
        }
    }
}

fn btn(pos: Pos2, button: PointerButton, pressed: bool) -> Event {
    Event::PointerButton { pos, button, pressed, modifiers: Modifiers::NONE }
}

fn parse(line: &str, q: &mut VecDeque<Vec<Event>>) {
    let mut it = line.split_whitespace();
    let cmd = it.next().unwrap_or("");
    let mut num = || it.next().and_then(|v| v.parse::<f32>().ok()).unwrap_or(0.0);
    match cmd {
        "move" | "click" | "dbl" | "rclick" | "scroll" => {
            let p = pos2(num(), num());
            q.push_back(vec![Event::PointerMoved(p)]);
            match cmd {
                "click" => {
                    q.push_back(vec![btn(p, PointerButton::Primary, true)]);
                    q.push_back(vec![btn(p, PointerButton::Primary, false)]);
                }
                "dbl" => {
                    for _ in 0..2 {
                        q.push_back(vec![btn(p, PointerButton::Primary, true)]);
                        q.push_back(vec![btn(p, PointerButton::Primary, false)]);
                    }
                }
                "rclick" => {
                    q.push_back(vec![btn(p, PointerButton::Secondary, true)]);
                    q.push_back(vec![btn(p, PointerButton::Secondary, false)]);
                }
                "scroll" => {
                    let dy = num();
                    q.push_back(vec![Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point,
                        delta: vec2(0.0, dy),
                        phase: egui::TouchPhase::Move,
                        source: egui::MouseWheelSource::Unknown,
                        modifiers: Modifiers::NONE,
                    }]);
                }
                _ => {}
            }
        }
        "key" => {
            if let Some(key) = it.next().and_then(egui::Key::from_name) {
                let k = |pressed| Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE };
                q.push_back(vec![k(true)]);
                q.push_back(vec![k(false)]);
            }
        }
        "text" => {
            let rest = line.splitn(2, ' ').nth(1).unwrap_or("").to_string();
            q.push_back(vec![Event::Text(rest)]);
        }
        "wait" => {
            for _ in 0..(num() as usize) {
                q.push_back(Vec::new());
            }
        }
        _ => {}
    }
}
