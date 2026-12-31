//! Переміщення файлу в системний кошик.

use std::path::Path;

#[cfg(windows)]
pub fn recycle(path: &Path) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt as _;

    use windows_sys::Win32::UI::Shell::{
        FO_DELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_SILENT, FOF_WANTNUKEWARNING,
        SHFILEOPSTRUCTW, SHFileOperationW,
    };

    // Для відносного шляху Windows видаляє файл назавжди, а не в кошик.
    if !path.is_absolute() || !path.is_file() {
        return Err("Файлу вже немає на місці.".to_owned());
    }
    // Система чекає на список шляхів, який закінчується двома нулями, і зі зворотними скісними.
    let list: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .map(|unit| {
            if unit == u16::from(b'/') {
                u16::from(b'\\')
            } else {
                unit
            }
        })
        .chain([0, 0])
        .collect();
    // SAFETY: нульові значення допустимі для всіх полів цієї структури.
    let mut operation: SHFILEOPSTRUCTW = unsafe { std::mem::zeroed() };
    operation.wFunc = FO_DELETE;
    operation.pFrom = list.as_ptr();
    // Якщо кошика на диску немає, Windows спитає, перш ніж видаляти назавжди.
    operation.fFlags =
        (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT | FOF_WANTNUKEWARNING) as u16;
    // SAFETY: `list` живе довше за виклик, решта вказівників порожні.
    let code = unsafe { SHFileOperationW(&mut operation) };
    match code {
        0 if operation.fAnyOperationsAborted == 0 => Ok(()),
        0 => Err("Видалення скасовано.".to_owned()),
        code => Err(format!("Windows повернула код {code}.")),
    }
}

#[cfg(not(windows))]
pub fn recycle(_: &Path) -> Result<(), String> {
    Err("Кошик поки підтримується лише у Windows.".to_owned())
}

#[cfg(all(test, windows))]
mod tests {
    use super::recycle;
    use std::path::Path;

    #[test]
    fn only_existing_absolute_files_are_accepted() {
        assert!(recycle(Path::new("Cargo.toml")).is_err());
        assert!(recycle(Path::new("C:/нема/такого.png")).is_err());
        // Теку теж не чіпаємо.
        assert!(recycle(&std::env::temp_dir()).is_err());
    }
}
