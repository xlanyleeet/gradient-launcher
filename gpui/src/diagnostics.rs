//! Короткий місцевий журнал вікна: запуск, перший кадр, згортання, перші натискання й зависання.
//!
//! Потрібен, щоб зрозуміти, чому вікно часом не реагувало. Ні назв, ні тексту, ні акаунтів тут
//! немає, і нікуди він не надсилається.

use std::fs::File;
use std::io::Write as _;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

const BEAT: Duration = Duration::from_secs(1);
/// Стільки мовчання потоку інтерфейсу вже помітно людині.
const STALL: Duration = Duration::from_secs(3);

struct Journal {
    started: Instant,
    file: Mutex<File>,
}

static JOURNAL: OnceLock<Option<Journal>> = OnceLock::new();
/// Коли потік інтерфейсу відповідав востаннє, у мілісекундах від запуску.
static LAST_BEAT: AtomicU64 = AtomicU64::new(0);

fn folder() -> Option<PathBuf> {
    let from = |name: &str| {
        std::env::var_os(name)
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
    };
    from("THESEUS_CONFIG_DIR").or_else(|| {
        if cfg!(windows) {
            Some(from("LOCALAPPDATA")?.join("GradientGPUI"))
        } else {
            let state = from("XDG_STATE_HOME")
                .or_else(|| Some(from("HOME")?.join(".local").join("state")))?;
            Some(state.join("gradient-gpui"))
        }
    })
}

/// Журнал тримає два останні запуски, тож не росте.
fn open() -> Option<Journal> {
    let folder = folder()?;
    std::fs::create_dir_all(&folder).ok()?;
    let path = folder.join("gpui-window.log");
    let _ = std::fs::rename(&path, folder.join("gpui-window.previous.log"));
    Some(Journal {
        started: Instant::now(),
        file: Mutex::new(File::create(path).ok()?),
    })
}

fn journal() -> Option<&'static Journal> {
    JOURNAL.get_or_init(open).as_ref()
}

/// Дописує рядок. Якщо журнал недоступний, лаунчер працює без нього.
pub fn note(text: &str) {
    if let Some(journal) = journal()
        && let Ok(mut file) = journal.file.lock()
    {
        let _ = writeln!(
            file,
            "{:9.3} {text}",
            journal.started.elapsed().as_secs_f64()
        );
    }
}

fn beat() {
    if let Some(journal) = journal() {
        LAST_BEAT.store(
            journal.started.elapsed().as_millis() as u64,
            Ordering::Relaxed,
        );
    }
}

/// Стежить, чи відповідає потік інтерфейсу.
pub fn watch(cx: &gpui_kit::App) {
    let now = chrono::Local::now().format("%Y-%m-%d %H:%M:%S");
    note(&format!("запуск {} {now}", env!("CARGO_PKG_VERSION")));
    beat();
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(BEAT).await;
            beat();
        }
    })
    .detach();
    let watcher = || {
        let mut stalled = false;
        let mut last_check = Instant::now();
        loop {
            std::thread::sleep(BEAT);
            // Після сну комп'ютера потік інтерфейсу не винен.
            let slept = last_check.elapsed() > BEAT * 3;
            last_check = Instant::now();
            let Some(journal) = journal() else { return };
            let now = journal.started.elapsed().as_millis() as u64;
            let silent =
                Duration::from_millis(now.saturating_sub(LAST_BEAT.load(Ordering::Relaxed)));
            if !stalled && !slept && silent > STALL {
                stalled = true;
                note("інтерфейс не відповідає");
            } else if stalled && silent < STALL {
                stalled = false;
                note("інтерфейс знову відповідає");
            }
        }
    };
    let _ = std::thread::Builder::new()
        .name("window-watch".into())
        .spawn(watcher);
}
