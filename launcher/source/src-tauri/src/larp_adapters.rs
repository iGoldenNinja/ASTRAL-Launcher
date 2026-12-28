//! The package follows the rendering vendor, not the largest adapter memory
//! figure. A hybrid machine needs an explicit choice if both variants exist.
use serde::Serialize;

#[derive(Clone, Debug, Serialize, Eq, PartialEq)]
pub(crate) struct LarpAdapter {
    gpu: &'static str,
    name: String,
}

fn classified(vendor: u32, name: &str) -> Option<&'static str> {
    match vendor {
        0x10de => Some("nvidia"),
        0x1002 => Some("amd"),
        0x8086 if name.split(|c: char| !c.is_ascii_alphanumeric())
            .any(|word| word.eq_ignore_ascii_case("arc")) => Some("arc"),
        _ => None,
    }
}

pub(crate) fn detected() -> Vec<LarpAdapter> {
    static ADAPTERS: std::sync::OnceLock<Vec<LarpAdapter>> = std::sync::OnceLock::new();
    ADAPTERS.get_or_init(enumerate).clone()
}

#[cfg(windows)]
fn enumerate() -> Vec<LarpAdapter> {
    use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE};
    let mut out = Vec::new();
    // SAFETY: all output buffers are owned by the generated bindings. DXGI
    // reports DXGI_ERROR_NOT_FOUND for the first index past the final adapter.
    unsafe {
        let Ok(factory) = CreateDXGIFactory1::<IDXGIFactory1>() else { return out };
        for i in 0..32 {
            let Ok(adapter) = factory.EnumAdapters1(i) else { break };
            let Ok(info) = adapter.GetDesc1() else { continue };
            if info.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 { continue }
            let len = info.Description.iter().position(|&v| v==0).unwrap_or(info.Description.len());
            let name = String::from_utf16_lossy(&info.Description[..len]).trim().to_owned();
            if let Some(gpu) = classified(info.VendorId,&name) {
                let entry = LarpAdapter { gpu, name };
                if !out.contains(&entry) { out.push(entry) }
            }
        }
    }
    out
}

#[cfg(not(windows))]
fn enumerate() -> Vec<LarpAdapter> { Vec::new() }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn vendors_and_arc_are_distinct_from_integrated_intel() {
        assert_eq!(classified(0x1002, "AMD Radeon RX 9070 XT"),Some("amd"));
        assert_eq!(classified(0x10de, "NVIDIA GeForce RTX 5080"),Some("nvidia"));
        assert_eq!(classified(0x8086, "Intel(R) Arc(TM) A770 Graphics"),Some("arc"));
        assert_eq!(classified(0x8086, "Intel(R) UHD Graphics"),None);
        assert_eq!(classified(0x8086, "Intel Architecture"),None);
        assert_eq!(classified(0, "Arc"),None);
    }
}
