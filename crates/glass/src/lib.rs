// Copyright (C) 2026 the Smooth Glass project. Made for a modified version of Arke, 2026-12-28.
// SPDX-License-Identifier: AGPL-3.0-only

//! The black glass of Smooth Glass inside Arke's own windows: live, and bent at the edge.
//!
//! The glass is drawn on a thread of its own, from live pictures of the windows behind. What comes out is a layer that
//! goes right under Arke's own in the same window (`gpui_windows::put_glass`). So it moves, grows and is animated with
//! the window, as part of it. Until the first picture is there the window is solid black, and an old one stays until the
//! next is there.
#[cfg(windows)]
mod behind;
#[cfg(windows)]
mod screens;
#[cfg(windows)]
mod windows_glass;
#[cfg(windows)]
pub use windows_glass::{prepare, want};

/// There is none on this system.
#[cfg(not(windows))]
pub fn want(_window: isize, _on: bool) {}
#[cfg(not(windows))]
pub fn prepare() {}
