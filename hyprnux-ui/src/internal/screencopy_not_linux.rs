#![forbid(unsafe_code)]
//! Off Linux there is no screen capture to ask for: `capture_region` never has a capture to give, and
//! the liquid glass draws without a backdrop capture (the glass the app paints itself).

/// Captured screen region data — RGBA pixels ready for GPU upload.
pub(crate) struct ScreenCapture {
    pub pixels: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

/// No capture is available off Linux.
pub(crate) fn capture_region(_x: i32, _y: i32, _width: i32, _height: i32) -> Option<ScreenCapture> {
    None
}
