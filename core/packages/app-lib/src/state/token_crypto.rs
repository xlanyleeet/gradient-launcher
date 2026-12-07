use base64::{Engine, engine::general_purpose::STANDARD};

fn is_sentinel(value: &str) -> bool {
    value.is_empty() || value == "0" || value == "offline"
}

fn zeroize_bytes(bytes: &mut [u8]) {
    for byte in bytes.iter_mut() {
        // SAFETY: `byte` is a valid mutable reference to an initialized u8.
        unsafe { std::ptr::write_volatile(byte, 0) };
    }
    std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
}

fn crypto_error(message: impl Into<String>) -> crate::Error {
    crate::ErrorKind::OtherError(message.into()).into()
}

/// Encrypts a sensitive token for at-rest storage in SQLite.
///
/// Sentinels (`""`, `"0"`, `"offline"`) are returned untouched.
pub(crate) fn protect_token(plaintext: &str) -> crate::Result<String> {
    if is_sentinel(plaintext) {
        return Ok(plaintext.to_owned());
    }
    protect_platform(plaintext)
}

/// Decrypts a token previously encrypted by [`protect_token`].
///
/// Legacy plaintext values without a recognized prefix and sentinels are
/// returned as-is for backwards compatibility.
pub(crate) fn unprotect_token(stored: &str) -> crate::Result<String> {
    if is_sentinel(stored) {
        return Ok(stored.to_owned());
    }
    unprotect_platform(stored)
}

#[cfg(windows)]
fn protect_platform(plaintext: &str) -> crate::Result<String> {
    use windows::Win32::Foundation::{HLOCAL, LocalFree};
    use windows::Win32::Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData,
    };

    let mut input_bytes = plaintext.as_bytes().to_vec();
    let len = match u32::try_from(input_bytes.len()) {
        Ok(len) => len,
        Err(_) => {
            zeroize_bytes(&mut input_bytes);
            return Err(crypto_error("Token exceeds maximum DPAPI input length"));
        }
    };
    let in_blob = CRYPT_INTEGER_BLOB {
        cbData: len,
        pbData: input_bytes.as_mut_ptr(),
    };
    let mut out_blob = CRYPT_INTEGER_BLOB::default();

    // SAFETY: `in_blob` points to valid bytes for the duration of the call and
    // `out_blob` is initialized by `CryptProtectData` and freed with `LocalFree`.
    let result = unsafe {
        CryptProtectData(
            &in_blob,
            windows_core::PCWSTR::null(),
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out_blob,
        )
    };
    zeroize_bytes(&mut input_bytes);
    if let Err(err) = result {
        return Err(crypto_error(format!("DPAPI token encryption failed: {err}")));
    }

    // SAFETY: `CryptProtectData` succeeded so `out_blob.pbData` is valid for `cbData` bytes.
    let encrypted = unsafe {
        let slice = std::slice::from_raw_parts(
            out_blob.pbData,
            out_blob.cbData as usize,
        );
        let copy = slice.to_vec();
        let _ = LocalFree(Some(HLOCAL(out_blob.pbData.cast())));
        copy
    };

    Ok(format!("dpapi:v1:{}", STANDARD.encode(encrypted)))
}

#[cfg(windows)]
fn unprotect_platform(stored: &str) -> crate::Result<String> {
    use windows::Win32::Foundation::{HLOCAL, LocalFree};
    use windows::Win32::Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptUnprotectData,
    };

    let Some(b64) = stored.strip_prefix("dpapi:v1:") else {
        return Ok(stored.to_owned());
    };
    let mut encrypted = STANDARD
        .decode(b64)
        .map_err(|err| crypto_error(format!("Failed to base64-decode DPAPI token: {err}")))?;
    let Ok(len) = u32::try_from(encrypted.len()) else {
        zeroize_bytes(&mut encrypted);
        return Err(crypto_error("DPAPI token payload exceeds maximum length"));
    };

    let in_blob = CRYPT_INTEGER_BLOB {
        cbData: len,
        pbData: encrypted.as_mut_ptr(),
    };
    let mut out_blob = CRYPT_INTEGER_BLOB::default();

    // SAFETY: `in_blob` points to valid bytes for the duration of the call and
    // `out_blob` is initialized by `CryptUnprotectData` and freed with `LocalFree`.
    let result = unsafe {
        CryptUnprotectData(
            &in_blob,
            None,
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out_blob,
        )
    };
    zeroize_bytes(&mut encrypted);
    if let Err(err) = result {
        return Err(crypto_error(format!("DPAPI token decryption failed: {err}")));
    }

    // SAFETY: `CryptUnprotectData` succeeded so `out_blob.pbData` is valid for `cbData` bytes.
    let mut decrypted = unsafe {
        let slice = std::slice::from_raw_parts(
            out_blob.pbData,
            out_blob.cbData as usize,
        );
        let copy = slice.to_vec();
        zeroize_bytes(std::slice::from_raw_parts_mut(
            out_blob.pbData,
            out_blob.cbData as usize,
        ));
        let _ = LocalFree(Some(HLOCAL(out_blob.pbData.cast())));
        copy
    };

    let text = String::from_utf8(decrypted.clone()).map_err(|_| {
        crypto_error("DPAPI-decrypted token is not valid UTF-8")
    });
    zeroize_bytes(&mut decrypted);
    text
}

#[cfg(target_os = "macos")]
mod macos_keychain {
    use super::{crypto_error, zeroize_bytes};
    use std::ffi::c_void;
    use std::ptr;
    use std::sync::Mutex;

    const SERVICE: &str = "com.gradient.launcher.native";
    const ACCOUNT: &str = "token-encryption-key";
    const ERR_SEC_SUCCESS: i32 = 0;
    const ERR_SEC_DUPLICATE_ITEM: i32 = -25299;
    const ERR_SEC_ITEM_NOT_FOUND: i32 = -25300;
    const KCF_STRING_ENCODING_UTF8: u32 = 0x0800_0100;

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        static kCFAllocatorDefault: *const c_void;
        static kCFBooleanTrue: *const c_void;
        static kCFTypeDictionaryKeyCallBacks: c_void;
        static kCFTypeDictionaryValueCallBacks: c_void;

        fn CFStringCreateWithBytes(
            alloc: *const c_void,
            bytes: *const u8,
            num_bytes: isize,
            encoding: u32,
            is_external_representation: u8,
        ) -> *const c_void;
        fn CFDataCreate(
            allocator: *const c_void,
            bytes: *const u8,
            length: isize,
        ) -> *const c_void;
        fn CFDataGetLength(the_data: *const c_void) -> isize;
        fn CFDataGetBytePtr(the_data: *const c_void) -> *const u8;
        fn CFDictionaryCreate(
            allocator: *const c_void,
            keys: *const *const c_void,
            values: *const *const c_void,
            num_values: isize,
            key_callbacks: *const c_void,
            value_callbacks: *const c_void,
        ) -> *const c_void;
        fn CFRelease(cf: *const c_void);
    }

    #[link(name = "Security", kind = "framework")]
    unsafe extern "C" {
        static kSecClass: *const c_void;
        static kSecClassGenericPassword: *const c_void;
        static kSecAttrService: *const c_void;
        static kSecAttrAccount: *const c_void;
        static kSecAttrAccessible: *const c_void;
        static kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly: *const c_void;
        static kSecValueData: *const c_void;
        static kSecReturnData: *const c_void;
        static kSecMatchLimit: *const c_void;
        static kSecMatchLimitOne: *const c_void;

        fn SecItemCopyMatching(
            query: *const c_void,
            result: *mut *const c_void,
        ) -> i32;
        fn SecItemAdd(
            attributes: *const c_void,
            result: *mut *const c_void,
        ) -> i32;
    }

    struct CfRef(*const c_void);

    impl Drop for CfRef {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: `self.0` is an owned CoreFoundation object reference.
                unsafe { CFRelease(self.0) };
            }
        }
    }

    fn cf_string(value: &str) -> crate::Result<CfRef> {
        // SAFETY: `value` is valid UTF-8 for `value.len()` bytes.
        let ptr = unsafe {
            CFStringCreateWithBytes(
                kCFAllocatorDefault,
                value.as_ptr(),
                value.len() as isize,
                KCF_STRING_ENCODING_UTF8,
                0,
            )
        };
        if ptr.is_null() {
            return Err(crypto_error("Failed to allocate CFString"));
        }
        Ok(CfRef(ptr))
    }

    fn cf_dict(pairs: &[(*const c_void, *const c_void)]) -> crate::Result<CfRef> {
        let keys: Vec<*const c_void> = pairs.iter().map(|(k, _)| *k).collect();
        let vals: Vec<*const c_void> = pairs.iter().map(|(_, v)| *v).collect();
        // SAFETY: `keys` and `vals` have identical length and valid CF object pointers.
        let dict = unsafe {
            CFDictionaryCreate(
                kCFAllocatorDefault,
                keys.as_ptr(),
                vals.as_ptr(),
                pairs.len() as isize,
                &kCFTypeDictionaryKeyCallBacks,
                &kCFTypeDictionaryValueCallBacks,
            )
        };
        if dict.is_null() {
            return Err(crypto_error("Failed to allocate CFDictionary"));
        }
        Ok(CfRef(dict))
    }

    fn find_key() -> crate::Result<Option<[u8; 32]>> {
        let service = cf_string(SERVICE)?;
        let account = cf_string(ACCOUNT)?;
        // SAFETY: CoreFoundation and Security extern constants are valid CFTypeRefs.
        let query = unsafe {
            cf_dict(&[
                (kSecClass, kSecClassGenericPassword),
                (kSecAttrService, service.0),
                (kSecAttrAccount, account.0),
                (kSecReturnData, kCFBooleanTrue),
                (kSecMatchLimit, kSecMatchLimitOne),
            ])?
        };
        let mut out: *const c_void = ptr::null();
        // SAFETY: `query` is a valid CFDictionaryRef and `out` receives an owned CFDataRef.
        let status = unsafe { SecItemCopyMatching(query.0, &mut out) };
        let _out_guard = CfRef(out);
        if status == ERR_SEC_ITEM_NOT_FOUND {
            return Ok(None);
        }
        if status != ERR_SEC_SUCCESS {
            return Err(crypto_error(format!(
                "macOS Keychain lookup failed with status {status}"
            )));
        }
        if out.is_null() {
            return Ok(None);
        }
        // SAFETY: `out` is a CFDataRef returned by `SecItemCopyMatching`.
        let len = unsafe { CFDataGetLength(out) };
        if len != 32 {
            return Ok(None);
        }
        let mut key = [0u8; 32];
        // SAFETY: `CFDataGetBytePtr` is valid for `len` (32) bytes.
        unsafe {
            ptr::copy_nonoverlapping(CFDataGetBytePtr(out), key.as_mut_ptr(), 32);
        }
        Ok(Some(key))
    }

    fn add_key(key: &[u8; 32]) -> crate::Result<i32> {
        let service = cf_string(SERVICE)?;
        let account = cf_string(ACCOUNT)?;
        // SAFETY: `key` is a valid 32-byte buffer.
        let data = unsafe {
            CFDataCreate(kCFAllocatorDefault, key.as_ptr(), key.len() as isize)
        };
        if data.is_null() {
            return Err(crypto_error("Failed to allocate CFData for Keychain key"));
        }
        let data_ref = CfRef(data);
        // SAFETY: CoreFoundation and Security extern constants are valid CFTypeRefs.
        let attrs = unsafe {
            cf_dict(&[
                (kSecClass, kSecClassGenericPassword),
                (kSecAttrService, service.0),
                (kSecAttrAccount, account.0),
                (
                    kSecAttrAccessible,
                    kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly,
                ),
                (kSecValueData, data_ref.0),
            ])?
        };
        // SAFETY: `attrs` is a valid CFDictionaryRef for `SecItemAdd`.
        Ok(unsafe { SecItemAdd(attrs.0, ptr::null_mut()) })
    }

    pub(super) fn encryption_key() -> crate::Result<[u8; 32]> {
        static KEY: Mutex<Option<[u8; 32]>> = Mutex::new(None);
        let mut guard = KEY
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(key) = *guard {
            return Ok(key);
        }

        if let Some(key) = find_key()? {
            *guard = Some(key);
            return Ok(key);
        }

        let mut key = [0u8; 32];
        rand::RngCore::fill_bytes(&mut rand::rngs::OsRng, &mut key);
        let resolved = match add_key(&key)? {
            ERR_SEC_SUCCESS => key,
            ERR_SEC_DUPLICATE_ITEM => {
                zeroize_bytes(&mut key);
                find_key()?.ok_or_else(|| {
                    crypto_error("macOS Keychain item missing after duplicate status")
                })?
            }
            status => {
                zeroize_bytes(&mut key);
                return Err(crypto_error(format!(
                    "macOS Keychain key creation failed with status {status}"
                )));
            }
        };
        *guard = Some(resolved);
        Ok(resolved)
    }
}

#[cfg(target_os = "linux")]
mod linux_secrets {
    use super::{crypto_error, zeroize_bytes};
    use base64::{Engine, engine::general_purpose::STANDARD};
    use std::collections::HashMap;
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    use std::path::PathBuf;
    use std::sync::Mutex;
    use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};

    const SERVICE: &str = "com.gradient.launcher.native";
    const ACCOUNT: &str = "token-encryption-key";
    const SECRET_SERVICE_BUS: &str = "org.freedesktop.secrets";
    const SECRET_SERVICE_PATH: &str = "/org/freedesktop/secrets";
    const DEFAULT_COLLECTION: &str = "/org/freedesktop/secrets/aliases/default";

    fn try_dbus_get_or_create_key() -> Option<[u8; 32]> {
        let conn = zbus::blocking::Connection::session().ok()?;
        let service = zbus::blocking::Proxy::new(
            &conn,
            SECRET_SERVICE_BUS,
            SECRET_SERVICE_PATH,
            "org.freedesktop.Secret.Service",
        )
        .ok()?;

        let (_, session_path): (OwnedValue, OwnedObjectPath) = service
            .call("OpenSession", &("plain", Value::from("")))
            .ok()?;

        let mut attrs: HashMap<&str, &str> = HashMap::new();
        attrs.insert("service", SERVICE);
        attrs.insert("account", ACCOUNT);

        let (unlocked, locked): (Vec<OwnedObjectPath>, Vec<OwnedObjectPath>) = service
            .call("SearchItems", &(&attrs,))
            .ok()?;

        let mut item_paths = unlocked;
        if item_paths.is_empty() && !locked.is_empty() {
            let (now_unlocked, _): (Vec<OwnedObjectPath>, OwnedObjectPath) = service
                .call("Unlock", &(&locked,))
                .ok()?;
            item_paths = now_unlocked;
        }

        if !item_paths.is_empty() {
            type SecretTuple = (OwnedObjectPath, Vec<u8>, Vec<u8>, String);
            let secrets: HashMap<OwnedObjectPath, SecretTuple> = service
                .call("GetSecrets", &(&item_paths, &session_path))
                .ok()?;
            for (_, (_, _, secret_bytes, _)) in secrets {
                if let Ok(text) = std::str::from_utf8(&secret_bytes) {
                    if let Ok(decoded) = STANDARD.decode(text.trim()) {
                        if decoded.len() == 32 {
                            let mut key = [0u8; 32];
                            key.copy_from_slice(&decoded);
                            return Some(key);
                        }
                    }
                }
            }
        }

        let mut key = [0u8; 32];
        rand::RngCore::fill_bytes(&mut rand::rngs::OsRng, &mut key);
        let encoded = STANDARD.encode(key);

        let collection = zbus::blocking::Proxy::new(
            &conn,
            SECRET_SERVICE_BUS,
            DEFAULT_COLLECTION,
            "org.freedesktop.Secret.Collection",
        )
        .ok()?;

        let mut props: HashMap<&str, Value<'_>> = HashMap::new();
        props.insert(
            "org.freedesktop.Secret.Item.Label",
            Value::from("Gradient Launcher Token Key"),
        );
        let mut item_attrs: HashMap<&str, &str> = HashMap::new();
        item_attrs.insert("service", SERVICE);
        item_attrs.insert("account", ACCOUNT);
        props.insert(
            "org.freedesktop.Secret.Item.Attributes",
            Value::from(item_attrs),
        );

        let secret: (OwnedObjectPath, Vec<u8>, Vec<u8>, String) = (
            session_path,
            Vec::new(),
            encoded.into_bytes(),
            "text/plain".to_owned(),
        );

        let res: Result<(OwnedObjectPath, OwnedObjectPath), _> =
            collection.call("CreateItem", &(&props, &secret, true));
        if res.is_ok() {
            return Some(key);
        }
        zeroize_bytes(&mut key);
        None
    }

    fn key_file_path() -> crate::Result<PathBuf> {
        let base = std::env::var_os("XDG_DATA_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .or_else(dirs::data_local_dir)
            .ok_or_else(|| crypto_error("XDG data directory is unavailable"))?;
        Ok(base.join(SERVICE).join(".token-key"))
    }

    fn file_fallback_key() -> crate::Result<[u8; 32]> {
        let path = key_file_path()?;
        if let Ok(bytes) = std::fs::read(&path) {
            if bytes.len() == 32 {
                let mut key = [0u8; 32];
                key.copy_from_slice(&bytes);
                return Ok(key);
            }
        }
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
            let _ = std::fs::set_permissions(parent, std::fs::Permissions::from_mode(0o700));
        }
        let mut key = [0u8; 32];
        rand::RngCore::fill_bytes(&mut rand::rngs::OsRng, &mut key);
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .mode(0o600)
            .open(&path)?;
        std::io::Write::write_all(&mut file, &key)?;
        Ok(key)
    }

    pub(super) fn encryption_key() -> crate::Result<[u8; 32]> {
        static KEY: Mutex<Option<[u8; 32]>> = Mutex::new(None);
        let mut guard = KEY
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(key) = *guard {
            return Ok(key);
        }

        let resolved = match try_dbus_get_or_create_key() {
            Some(key) => key,
            None => file_fallback_key()?,
        };
        *guard = Some(resolved);
        Ok(resolved)
    }
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn platform_encryption_key() -> crate::Result<[u8; 32]> {
    #[cfg(target_os = "macos")]
    {
        macos_keychain::encryption_key()
    }
    #[cfg(target_os = "linux")]
    {
        linux_secrets::encryption_key()
    }
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn protect_platform(plaintext: &str) -> crate::Result<String> {
    use aes_gcm::{Aes256Gcm, KeyInit, Nonce, aead::Aead};

    let mut key = platform_encryption_key()?;
    let cipher = Aes256Gcm::new_from_slice(&key).expect("32-byte AES-256 key");
    zeroize_bytes(&mut key);
    let mut nonce_bytes = [0u8; 12];
    rand::RngCore::fill_bytes(&mut rand::rngs::OsRng, &mut nonce_bytes);
    let nonce = Nonce::from(nonce_bytes);
    let ciphertext = cipher
        .encrypt(&nonce, plaintext.as_bytes())
        .map_err(|_| crypto_error("AES-GCM token encryption failed"))?;
    let mut payload = Vec::with_capacity(12 + ciphertext.len());
    payload.extend_from_slice(&nonce_bytes);
    payload.extend_from_slice(&ciphertext);
    Ok(format!("aesgcm:v1:{}", STANDARD.encode(payload)))
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn unprotect_platform(stored: &str) -> crate::Result<String> {
    use aes_gcm::{Aes256Gcm, KeyInit, Nonce, aead::Aead};

    let Some(b64) = stored.strip_prefix("aesgcm:v1:") else {
        return Ok(stored.to_owned());
    };
    let mut key = platform_encryption_key()?;
    let payload = STANDARD
        .decode(b64)
        .map_err(|err| crypto_error(format!("Failed to base64-decode AES-GCM token: {err}")))?;
    if payload.len() < 12 {
        zeroize_bytes(&mut key);
        return Err(crypto_error("AES-GCM token payload too short"));
    }
    let (nonce_bytes, ciphertext) = payload.split_at(12);
    let nonce_array: [u8; 12] = nonce_bytes.try_into().expect("12-byte AES-GCM nonce");
    let nonce = Nonce::from(nonce_array);
    let cipher = Aes256Gcm::new_from_slice(&key).expect("32-byte AES-256 key");
    zeroize_bytes(&mut key);
    let mut plaintext = cipher
        .decrypt(&nonce, ciphertext)
        .map_err(|_| crypto_error("AES-GCM token decryption failed"))?;
    let text = String::from_utf8(plaintext.clone())
        .map_err(|_| crypto_error("AES-GCM decrypted token is not valid UTF-8"));
    zeroize_bytes(&mut plaintext);
    text
}

#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
fn protect_platform(plaintext: &str) -> crate::Result<String> {
    Ok(plaintext.to_owned())
}

#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
fn unprotect_platform(stored: &str) -> crate::Result<String> {
    Ok(stored.to_owned())
}

#[cfg(test)]
mod tests {
    use super::{protect_token, unprotect_token};

    #[test]
    fn sentinels_are_untouched() {
        for sentinel in ["", "0", "offline"] {
            assert_eq!(protect_token(sentinel).unwrap(), sentinel);
            assert_eq!(unprotect_token(sentinel).unwrap(), sentinel);
        }
    }

    #[test]
    fn legacy_plaintext_passes_through() {
        let legacy = "eyJhbGciOiJSUzI1NiJ9.legacy-token";
        assert_eq!(unprotect_token(legacy).unwrap(), legacy);
    }

    #[test]
    fn invalid_protected_payload_returns_error() {
        #[cfg(windows)]
        for bad in ["dpapi:v1:!!!not-base64!!!", "dpapi:v1:YWJj"] {
            assert!(unprotect_token(bad).is_err());
        }
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        for bad in ["aesgcm:v1:!!!", "aesgcm:v1:YWJj"] {
            assert!(unprotect_token(bad).is_err());
        }
    }

    #[test]
    fn round_trip_protects_and_restores_token() {
        let secret = "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.sample-minecraft-token";
        let protected = protect_token(secret).unwrap();
        #[cfg(windows)]
        assert!(protected.starts_with("dpapi:v1:"));
        #[cfg(windows)]
        assert_ne!(protected, secret);
        assert_eq!(unprotect_token(&protected).unwrap(), secret);
    }
}
