// SPDX-FileCopyrightText: 2026 Maxim Muravev
//
// SPDX-License-Identifier: AGPL-3.0-only

// Copyright (C) 2026 PicoForge contributors

//! Keep macOS HID enumeration and its CoreFoundation run loop off the UI thread.

use std::{
    panic,
    sync::{OnceLock, mpsc},
    thread,
};

use crate::error::PFError;

type Job = Box<dyn FnOnce() + Send>;

// HIDAPI schedules its process-wide IOHIDManager on the first caller's run loop.
// Keep that thread alive and use it for every enumeration.
static WORKER: OnceLock<Result<mpsc::Sender<Job>, std::io::Error>> = OnceLock::new();

pub(super) fn run<T: Send + 'static>(
    read: impl FnOnce() -> Result<T, PFError> + Send + panic::UnwindSafe + 'static,
) -> Result<T, PFError> {
    let worker = WORKER
        .get_or_init(|| {
            let (sender, receiver) = mpsc::channel::<Job>();
            thread::Builder::new()
                .name("picoforge-hid".into())
                .spawn(move || {
                    for job in receiver {
                        job();
                    }
                })
                .map(|_| sender)
        })
        .as_ref()
        .map_err(|error| PFError::Io(format!("Cannot start HID worker: {error}")))?;
    let (sender, receiver) = mpsc::sync_channel(1);
    worker
        .send(Box::new(move || {
            let result = panic::catch_unwind(read);
            let _ = sender.send(result);
        }))
        .map_err(|error| PFError::Io(format!("HID worker unavailable: {error}")))?;
    match receiver
        .recv()
        .map_err(|error| PFError::Io(format!("HID worker did not answer: {error}")))?
    {
        Ok(result) => result,
        Err(payload) => panic::resume_unwind(payload),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enumeration_uses_one_persistent_thread_away_from_its_caller() {
        let caller = thread::current().id();
        let first = run(|| Ok(thread::current().id())).unwrap();
        let second = run(|| Ok(thread::current().id())).unwrap();
        assert_ne!(first, caller);
        assert_eq!(first, second);
    }
}
