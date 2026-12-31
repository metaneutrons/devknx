// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Fabian Schmieder

//! Native macOS application entry. The CLI and daemon still start in Rust.
#![allow(unsafe_code)]
use crate::apple::request;

#[path = "../apple/ffi.rs"]
mod ffi;

unsafe extern "C" {
    fn monitor_run(options: *const std::ffi::c_char);
}

pub fn launch(options: &serde_json::Value) {
    let json = std::ffi::CString::new(options.to_string()).expect("JSON escapes NUL");
    // SAFETY: the CLI calls this on its main thread. Swift copies the string
    // before entering App.main(), and json stays alive throughout the call.
    unsafe {
        monitor_run(json.as_ptr());
    }
}
