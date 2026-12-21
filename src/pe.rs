/// Info versi dari metadata file .exe / .dll (resource versi Windows).
#[derive(Clone, Debug, Default)]
pub struct PeInfo {
    pub product_name: Option<String>,
    pub product_version: Option<String>,
    #[allow(dead_code)]
    pub company_name: Option<String>,
}

#[cfg(windows)]
mod imp {
    use super::PeInfo;
    use std::ffi::c_void;
    use std::path::Path;
    use windows::Win32::Storage::FileSystem::{
        GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
    };
    use windows::core::{HSTRING, PCWSTR};

    const MAX_VERSION_RESOURCE: u32 = 8 * 1024 * 1024;

    pub fn read_version_info(path: &Path) -> Option<PeInfo> {
        let wide = HSTRING::from(path.as_os_str());
        let size = unsafe { GetFileVersionInfoSizeW(&wide, None) };
        if size == 0 || size > MAX_VERSION_RESOURCE {
            return None;
        }
        let mut buf = vec![0u8; size as usize];
        unsafe { GetFileVersionInfoW(&wide, None, size, buf.as_mut_ptr().cast::<c_void>()) }
            .ok()?;

        // Cari bahasa dan code page dari tabel Translation.
        let mut lang = 0x0409u16;
        let mut codepage = 0x04b0u16;
        let trans = HSTRING::from("\\VarFileInfo\\Translation");
        let mut ptr: *mut c_void = std::ptr::null_mut();
        let mut len: u32 = 0;
        let ok = unsafe {
            VerQueryValueW(
                buf.as_ptr().cast(),
                PCWSTR(trans.as_ptr()),
                &mut ptr,
                &mut len,
            )
        }
        .as_bool();
        if ok && !ptr.is_null() && len >= 4 {
            let bytes = unsafe { std::slice::from_raw_parts(ptr as *const u8, 4) };
            lang = u16::from_le_bytes([bytes[0], bytes[1]]);
            codepage = u16::from_le_bytes([bytes[2], bytes[3]]);
        }

        let get_string = |key: &str| -> Option<String> {
            let sub = HSTRING::from(format!(
                "\\StringFileInfo\\{:04x}{:04x}\\{}",
                lang, codepage, key
            ));
            let mut sp: *mut c_void = std::ptr::null_mut();
            let mut slen: u32 = 0;
            let found = unsafe {
                VerQueryValueW(
                    buf.as_ptr().cast(),
                    PCWSTR(sub.as_ptr()),
                    &mut sp,
                    &mut slen,
                )
            }
            .as_bool();
            if !found || sp.is_null() || slen == 0 {
                return None;
            }
            let units = unsafe { std::slice::from_raw_parts(sp as *const u16, slen as usize) };
            let end = units.iter().position(|&u| u == 0).unwrap_or(units.len());
            let text = String::from_utf16_lossy(&units[..end]).trim().to_string();
            if text.is_empty() { None } else { Some(text) }
        };

        let get_fixed_version = || -> Option<String> {
            let sub = HSTRING::from("\\");
            let mut vp: *mut c_void = std::ptr::null_mut();
            let mut vlen: u32 = 0;
            let found = unsafe {
                VerQueryValueW(
                    buf.as_ptr().cast(),
                    PCWSTR(sub.as_ptr()),
                    &mut vp,
                    &mut vlen,
                )
            }
            .as_bool();
            if !found || vp.is_null() || (vlen as usize) < 52 {
                return None;
            }
            let f = unsafe { std::slice::from_raw_parts(vp as *const u8, 52) };
            let sig = u32::from_le_bytes([f[0], f[1], f[2], f[3]]);
            if sig != 0xfeef_04bd {
                return None;
            }
            let ms = u32::from_le_bytes([f[8], f[9], f[10], f[11]]);
            let ls = u32::from_le_bytes([f[12], f[13], f[14], f[15]]);
            Some(format!(
                "{}.{}.{}.{}",
                ms >> 16,
                ms & 0xffff,
                ls >> 16,
                ls & 0xffff
            ))
        };

        let product_name = get_string("ProductName").or_else(|| get_string("FileDescription"));
        let product_version = get_string("ProductVersion").or_else(get_fixed_version);
        if product_name.is_none() && product_version.is_none() {
            return None;
        }
        Some(PeInfo {
            product_name,
            product_version,
            company_name: get_string("CompanyName"),
        })
    }
}

#[cfg(windows)]
pub use imp::read_version_info;

#[cfg(not(windows))]
use std::path::Path;

#[cfg(not(windows))]
pub fn read_version_info(_path: &Path) -> Option<PeInfo> {
    None
}
