//! Дати, розміри та зрозумілі пояснення технічних помилок ядра.

use chrono::{Datelike as _, Local, NaiveDate};

const MONTHS: [&str; 12] = [
    "січня",
    "лютого",
    "березня",
    "квітня",
    "травня",
    "червня",
    "липня",
    "серпня",
    "вересня",
    "жовтня",
    "листопада",
    "грудня",
];

/// Ядро повертає місцеву дату у вигляді `2026-12-31`.
pub fn day(raw: &str) -> String {
    day_from(raw, Local::now().date_naive())
}

fn day_from(raw: &str, today: NaiveDate) -> String {
    let Ok(date) = NaiveDate::parse_from_str(raw, "%Y-%m-%d") else {
        return raw.to_owned();
    };
    match (today - date).num_days() {
        0 => "Сьогодні".to_owned(),
        1 => "Вчора".to_owned(),
        _ => {
            if date.year() == today.year() {
                format!("{} {}", date.day(), MONTHS[date.month0() as usize])
            } else {
                // Назва місяця разом із роком не вміщується в комірку вузького вікна.
                date.format("%d.%m.%Y").to_string()
            }
        }
    }
}

/// `None`, якщо грали менше хвилини: показувати нема чого.
pub fn played(seconds: u64) -> Option<String> {
    match seconds / 60 {
        0 => None,
        minutes @ 1..60 => Some(format!("{minutes} хв")),
        minutes => Some(format!("{} год", minutes / 60)),
    }
}

pub fn size(bytes: u64) -> Option<String> {
    const UNITS: [&str; 4] = ["КБ", "МБ", "ГБ", "ТБ"];
    if bytes == 0 {
        return None;
    }
    let mut value = bytes as f64 / 1024.;
    let mut unit = 0;
    while value >= 1024. && unit + 1 < UNITS.len() {
        value /= 1024.;
        unit += 1;
    }
    let text = if value < 10. {
        format!("{value:.1}").replace('.', ",")
    } else {
        format!("{value:.0}")
    };
    Some(format!("{text} {}", UNITS[unit]))
}

/// 6144 МіБ -> «6 ГБ», 1536 -> «1,5 ГБ».
pub fn gigabytes(mebibytes: u32) -> String {
    let value = f64::from(mebibytes) / 1024.;
    let text = format!("{value:.1}").replace('.', ",");
    format!("{} ГБ", text.trim_end_matches(",0"))
}

/// Скорочене число: `12,3 млн`.
pub fn count(number: u64) -> String {
    let (value, unit) = match number {
        0..1_000 => return number.to_string(),
        1_000..1_000_000 => (number as f64 / 1e3, "тис."),
        1_000_000..1_000_000_000 => (number as f64 / 1e6, "млн"),
        _ => (number as f64 / 1e9, "млрд"),
    };
    // Округлення вниз, щоб не вийшло «1000 тис.».
    if value < 100. {
        let text = format!("{:.1}", (value * 10.).floor() / 10.).replace('.', ",");
        format!("{} {unit}", text.trim_end_matches(",0"))
    } else {
        format!("{} {unit}", value.floor())
    }
}

pub fn loader(id: &str) -> &str {
    match id {
        "vanilla" => "Vanilla",
        "fabric" => "Fabric",
        "forge" => "Forge",
        "neoforge" => "NeoForge",
        "quilt" => "Quilt",
        "horizon" => "Horizon",
        _ => id,
    }
}

pub fn phase(id: &str) -> &'static str {
    match id {
        "preparing_instance" => "Готую папку збірки",
        "resolving_pack" | "reading_pack_manifest" => "Читаю склад модпака",
        "downloading_pack_file" => "Завантажую модпак",
        "downloading_content" => "Завантажую моди",
        "extracting_overrides" => "Розпаковую файли",
        "resolving_minecraft" => "Шукаю версію Minecraft",
        "resolving_loader" => "Шукаю завантажувач модів",
        "preparing_java" => "Готую Java",
        "downloading_minecraft" => "Завантажую Minecraft",
        "running_loader_processors" => "Встановлюю завантажувач модів",
        "finalizing" => "Завершую",
        "rolling_back" => "Прибираю недовстановлене",
        _ => "Встановлюю",
    }
}

/// Чому Microsoft, Xbox або Minecraft не пустили в акаунт. Коди XErr дає служба Xbox.
pub fn explain_login(error: &str) -> Option<&'static str> {
    let has = |parts: &[&str]| parts.iter().any(|part| error.contains(part));
    Some(if has(&["2148916233"]) {
        "У цього акаунта ще немає профілю Xbox. Увійди з ним на xbox.com, створи профіль і спробуй ще раз."
    } else if has(&["2148916235"]) {
        "Xbox недоступний у країні цього акаунта."
    } else if has(&["2148916236", "2148916237"]) {
        "Акаунт треба підтвердити як дорослий. Зроби це на xbox.com і спробуй ще раз."
    } else if has(&["2148916238"]) {
        "Це дитячий акаунт. Дорослий має додати його до сімейної групи Microsoft."
    } else if has(&["2148916227"]) {
        "Xbox заблокував цей акаунт. Подробиці є на xbox.com."
    } else if has(&["Failed to fetch player profile"]) {
        "Не вдалося отримати профіль гравця. Перевір, чи на цьому акаунті є Minecraft: Java Edition і чи вибрано ім’я на minecraft.net."
    } else if has(&[
        "login expired",
        "No active Microsoft login",
        "invalid_grant",
    ]) {
        "Цей вхід уже не діє. Почни ще раз."
    } else if has(&["Status Code"]) && has(&["SisuAuthorize", "XstsAuthorize"]) {
        "Xbox не підтвердив цей акаунт. Увійди з ним на xbox.com і спробуй ще раз."
    } else {
        return None;
    })
}

/// Причина помилки звичайними словами. Технічний текст показуємо окремо, нижче.
pub fn explain(error: &str) -> Option<&'static str> {
    let error = error.to_lowercase();
    let has = |parts: &[&str]| parts.iter().any(|part| error.contains(part));
    Some(if has(&["not logged in", "no credentials"]) {
        "Щоб грати, спершу увійди в акаунт."
    } else if has(&[
        "os error 112",
        "os error 28",
        "no space",
        "not enough space",
    ]) {
        "На диску недостатньо місця."
    } else if has(&["process is using this application directory"]) {
        "Цією текою даних уже користується інший лаунчер. Закрий його і спробуй ще раз."
    } else if has(&["закрийте minecraft"]) {
        "Спершу закрий гру в цій збірці."
    } else if has(&["hash", "checksum"]) {
        "Завантажений файл пошкоджений. Спробуй ще раз."
    } else if has(&[
        "timed out",
        "timeout",
        "dns",
        "connect",
        "error sending request",
        "network",
        "fetching",
        "from any source",
    ]) {
        "Немає зв’язку із сервером. Перевір інтернет і спробуй ще раз."
    } else if has(&[
        "access is denied",
        "permission denied",
        "(os error 5)",
        "os error 13",
    ]) {
        "Немає доступу до файлів. Закрий програми, що їх використовують."
    } else {
        return None;
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_are_relative_only_when_close() {
        let today = NaiveDate::from_ymd_opt(2027, 1, 1).unwrap();
        assert_eq!(day_from("2027-01-01", today), "Сьогодні");
        assert_eq!(day_from("2026-12-31", today), "Вчора");
        assert_eq!(day_from("2026-12-26", today), "26.12.2026");
        assert_eq!(day_from("щось", today), "щось");
    }

    #[test]
    fn login_failures_are_explained() {
        let child = "Failed to deserialize response to JSON during step XstsAuthorize: missing \
             field. Status Code: 401 Unauthorized Body: {\"XErr\":2148916238}";
        assert!(explain_login(child).unwrap().contains("дитячий"));
        let unknown = "during step XstsAuthorize: x. Status Code: 401 Unauthorized Body: ";
        assert!(explain_login(unknown).unwrap().contains("Xbox"));
        assert!(explain_login("Failed to fetch player profile").is_some());
        assert!(explain_login("Microsoft login expired").is_some());
        assert_eq!(explain_login("dns error"), None);
        assert!(explain("Request failed during step SisuAuthenticate: dns error").is_some());
    }

    #[test]
    fn empty_values_are_hidden() {
        assert_eq!(played(59), None);
        assert_eq!(played(60 * 59).as_deref(), Some("59 хв"));
        assert_eq!(played(3600 * 214).as_deref(), Some("214 год"));
        assert_eq!(size(0), None);
        assert_eq!(size(3_435_973_837).as_deref(), Some("3,2 ГБ"));
        assert_eq!(size(20 * 1024 * 1024).as_deref(), Some("20 МБ"));
    }

    #[test]
    fn counts_are_short() {
        assert_eq!(count(999), "999");
        assert_eq!(count(1_000), "1 тис.");
        assert_eq!(count(999_999), "999 тис.");
        assert_eq!(count(12_345_678), "12,3 млн");
        assert_eq!(count(163_000_000), "163 млн");
    }
}
