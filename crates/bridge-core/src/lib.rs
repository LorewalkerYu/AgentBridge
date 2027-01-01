mod mailbox;
pub use mailbox::*;
use std::sync::Mutex;

#[derive(Default)]
pub struct Bridge(Mutex<Option<u16>>);

#[derive(serde::Serialize)]
pub struct Status {
    pub port: Option<u16>,
    pub version: &'static str,
}

impl Bridge {
    pub fn status(&self) -> Status {
        Status {
            port: *self.0.lock().unwrap(),
            version: env!("CARGO_PKG_VERSION"),
        }
    }
    pub fn set_port(&self, port: Option<u16>) {
        *self.0.lock().unwrap() = port;
    }
}

#[test]
fn stopped_on_launch() {
    assert_eq!(Bridge::default().status().port, None);
}
