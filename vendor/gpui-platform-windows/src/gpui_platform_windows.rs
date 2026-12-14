#![cfg(target_os = "windows")]

mod clipboard;
mod destination_list;
mod dialog;
mod direct_manipulation;
mod direct_write;
mod dispatcher;
mod display;
mod events;
mod graphics;
mod keyboard;
mod platform;
mod system_notifications;
mod system_settings;
mod util;
mod vsync;
mod window;
mod wrapper;

pub(crate) use clipboard::*;
pub(crate) use destination_list::*;
pub(crate) use direct_write::*;
pub(crate) use dispatcher::*;
pub(crate) use display::*;
pub(crate) use events::*;
pub(crate) use keyboard::*;
pub(crate) use platform::*;
pub(crate) use system_notifications::*;
pub(crate) use system_settings::*;
pub(crate) use util::*;
pub(crate) use vsync::*;
pub(crate) use window::*;
pub(crate) use wrapper::*;

pub use platform::WindowsPlatform;
// mdoc patch: concealed clipboard text (see clipboard.rs).
pub use clipboard::CONCEALED_CLIPBOARD_METADATA;

// Backported from upstream #282 (gpui_renderer_d3d11's headless renderer).
#[cfg(all(feature = "d3d11", feature = "test-support"))]
pub use gpui_renderer_d3d11::D3D11HeadlessRenderer;

/// mdoc patch: the DirectWrite text system on its own, for headless renders.
/// It needs no Direct3D device, window or event loop; 0.3.0's headless
/// platform on Windows has no text system that draws (`NoopTextSystem`).
#[cfg(feature = "test-support")]
pub fn headless_text_system() -> anyhow::Result<std::sync::Arc<dyn gpui::PlatformTextSystem>> {
    Ok(std::sync::Arc::new(DirectWriteTextSystem::new()?))
}

pub(crate) use windows::Win32::Foundation::HWND;
