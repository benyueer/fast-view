use std::sync::{Arc, Mutex, mpsc::Sender};
use std::thread;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::POINT;
use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;

use crate::app_events::AppEvent;

const EDGE_THRESHOLD: i32 = 2;
const ACTIVATION_DELAY: Duration = Duration::from_millis(200);
const CLEAR_DELAY: Duration = Duration::from_millis(150);
const POLL_INTERVAL: Duration = Duration::from_millis(16);

pub struct EdgeTrigger {
    stop_flag: Arc<Mutex<bool>>,
}

impl EdgeTrigger {
    pub fn start(sender: Sender<AppEvent>) -> Self {
        let stop_flag = Arc::new(Mutex::new(false));
        let thread_flag = Arc::clone(&stop_flag);
        thread::spawn(move || {
            let mut inside_since: Option<Instant> = None;
            let mut outside_since: Option<Instant> = Some(Instant::now());
            let mut active_sent = false;
            loop {
                if *thread_flag.lock().unwrap() {
                    break;
                }
                let mut cursor = POINT::default();
                unsafe {
                    if GetCursorPos(&mut cursor).is_err() {
                        thread::sleep(POLL_INTERVAL);
                        continue;
                    }
                }
                if cursor.y <= EDGE_THRESHOLD {
                    if inside_since.is_none() {
                        inside_since = Some(Instant::now());
                    }
                    outside_since = None;
                    if let Some(start) = inside_since {
                        if start.elapsed() >= ACTIVATION_DELAY && !active_sent {
                            let _ = sender.send(AppEvent::EdgeActivated);
                            active_sent = true;
                        }
                    }
                } else {
                    inside_since = None;
                    if outside_since.is_none() {
                        outside_since = Some(Instant::now());
                    }
                    if let Some(start) = outside_since {
                        if start.elapsed() >= CLEAR_DELAY {
                            active_sent = false;
                        }
                    }
                }
                thread::sleep(POLL_INTERVAL);
            }
        });
        Self { stop_flag }
    }

    pub fn stop(self) {
        if let Ok(mut flag) = self.stop_flag.lock() {
            *flag = true;
        }
    }
}
