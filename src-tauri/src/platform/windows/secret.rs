use std::path::Path;

use windows_sys::Win32::Foundation::LocalFree;
use windows_sys::Win32::Security::Cryptography::{
    CRYPT_INTEGER_BLOB, CryptProtectData, CryptUnprotectData,
};

// The key is encrypted for the current Windows user with DPAPI and never written in plain text.
const FILE: &str = "apikey.bin";

fn transform(data: &[u8], protect: bool) -> Option<Vec<u8>> {
    let input = CRYPT_INTEGER_BLOB {
        cbData: data.len() as u32,
        pbData: data.as_ptr().cast_mut(),
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    use std::ptr::{null, null_mut};
    let done = unsafe {
        if protect {
            CryptProtectData(&input, null(), null(), null(), null(), 0, &mut output)
        } else {
            CryptUnprotectData(&input, null_mut(), null(), null(), null(), 0, &mut output)
        }
    };
    if done == 0 {
        return None;
    }
    unsafe {
        let bytes = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        LocalFree(output.pbData.cast());
        Some(bytes)
    }
}

/// The stored API key, empty when there is none.
pub fn load_api_key(directory: &Path) -> String {
    std::fs::read(directory.join(FILE))
        .ok()
        .and_then(|data| transform(&data, false))
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .unwrap_or_default()
}

/// Stores the API key; an empty key deletes it.
pub fn save_api_key(directory: &Path, key: &str) -> std::io::Result<()> {
    let path = directory.join(FILE);
    if key.is_empty() {
        return match std::fs::remove_file(path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
    }
    let data = transform(key.as_bytes(), true).ok_or_else(std::io::Error::last_os_error)?;
    std::fs::create_dir_all(directory)?;
    std::fs::write(path, data)
}
