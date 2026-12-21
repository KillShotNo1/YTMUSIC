//! DPAPI-protected JSON settings (`*.dat`), compatible with the C# SecureStore.
//! Legacy plain `*.json` files are migrated on first load and then removed.

use serde::{de::DeserializeOwned, Serialize};
use std::fs;
use std::io;
use std::path::PathBuf;

use windows_sys::Win32::Foundation::LocalFree;
use windows_sys::Win32::Security::Cryptography::{
    CryptProtectData, CryptUnprotectData, CRYPT_INTEGER_BLOB,
};

fn data_dir() -> PathBuf {
    crate::profile_dir()
}

fn take_blob(blob: CRYPT_INTEGER_BLOB) -> Vec<u8> {
    let bytes = unsafe { std::slice::from_raw_parts(blob.pbData, blob.cbData as usize).to_vec() };
    unsafe { LocalFree(blob.pbData as *mut _) };
    bytes
}

fn protect(plain: &[u8]) -> io::Result<Vec<u8>> {
    let input = CRYPT_INTEGER_BLOB {
        cbData: plain.len() as u32,
        pbData: plain.as_ptr() as *mut u8,
    };
    let mut output = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: std::ptr::null_mut(),
    };
    let ok = unsafe {
        CryptProtectData(
            &input,
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
            0,
            &mut output,
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(take_blob(output))
}

fn unprotect(encrypted: &[u8]) -> io::Result<Vec<u8>> {
    let input = CRYPT_INTEGER_BLOB {
        cbData: encrypted.len() as u32,
        pbData: encrypted.as_ptr() as *mut u8,
    };
    let mut output = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: std::ptr::null_mut(),
    };
    let ok = unsafe {
        CryptUnprotectData(
            &input,
            std::ptr::null_mut(),
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
            0,
            &mut output,
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(take_blob(output))
}

/// Load `<name>.dat`. Falls back to migrating `<name>.json` once.
pub fn load<T: DeserializeOwned + Serialize>(name: &str) -> Option<T> {
    let dir = data_dir();

    if let Ok(encrypted) = fs::read(dir.join(format!("{name}.dat"))) {
        if let Ok(plain) = unprotect(&encrypted) {
            if let Ok(value) = serde_json::from_slice::<T>(&plain) {
                return Some(value);
            }
        }
    }

    if let Ok(text) = fs::read_to_string(dir.join(format!("{name}.json"))) {
        if let Ok(value) = serde_json::from_str::<T>(&text) {
            let _ = save(name, &value);
            return Some(value);
        }
    }

    None
}

/// Write `<name>.dat` atomically (temp file + rename) and delete the legacy JSON.
pub fn save<T: Serialize>(name: &str, value: &T) -> io::Result<()> {
    let dir = data_dir();
    fs::create_dir_all(&dir)?;

    let json = serde_json::to_vec(value).map_err(io::Error::other)?;
    let encrypted = protect(&json)?;

    let tmp = dir.join(format!("{name}.dat.tmp"));
    fs::write(&tmp, &encrypted)?;
    fs::rename(&tmp, dir.join(format!("{name}.dat")))?;

    let _ = fs::remove_file(dir.join(format!("{name}.json")));
    Ok(())
}
