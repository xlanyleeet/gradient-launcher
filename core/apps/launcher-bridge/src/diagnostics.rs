use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::LazyLock;
use std::time::Duration;

const MAX_UPLOAD_BYTES: usize = 10 * 1024 * 1024;

pub(super) fn analyze(log: &str) -> Value {
    if log.trim().is_empty() {
        return json!({
            "detected": false,
            "kind": Value::Null,
            "mod_hint": Value::Null,
            "summary": "Лог порожній.",
            "details": "",
            "suggestion": ""
        });
    }

    if let Some(line) = find_line(
        log,
        &[
            "OutOfMemoryError",
            "GC overhead limit exceeded",
            "Java heap space",
        ],
    ) {
        return json!({
            "detected": true,
            "kind": "memory",
            "mod_hint": Value::Null,
            "summary": "Недостатньо оперативної пам’яті (OutOfMemoryError)",
            "details": line,
            "suggestion": "Збільште максимальний обсяг пам’яті (RAM) у налаштуваннях лаунчера або профілю."
        });
    }

    if let Some(line) = find_line(
        log,
        &[
            "UnsupportedClassVersionError",
            "class file version",
            "requires Java",
        ],
    ) {
        return json!({
            "detected": true,
            "kind": "java",
            "mod_hint": Value::Null,
            "summary": "Несумісна версія Java",
            "details": line,
            "suggestion": "Встановіть або виберіть відповідну версію Java (17 або 21) в налаштуваннях інсталяцій Java."
        });
    }

    if let Some(line) = find_line(
        log,
        &[
            "Missing or unsupported mandatory dependencies",
            "ModResolutionException",
            "Incompatible mod set",
            "Could not find required mod",
            "requires any version of",
        ],
    ) {
        let mod_hint = extract_mod_hint(&line);
        return json!({
            "detected": true,
            "kind": "dependency",
            "mod_hint": mod_hint,
            "summary": "Відсутня або несумісна залежність мода",
            "details": line,
            "suggestion": "Перевірте повідомлення про відсутній мод у деталях та встановіть потрібну бібліотеку або версію."
        });
    }

    if let Some(line) = find_line(
        log,
        &[
            "MixinTransformerError",
            "MixinApplyError",
            "MixinTargetAlreadyLoadedException",
            "Error loading class",
        ],
    ) {
        let mod_hint = extract_mod_hint(&line);
        return json!({
            "detected": true,
            "kind": "mod",
            "mod_hint": mod_hint,
            "summary": "Конфлікт або помилка завантаження мода (Mixin)",
            "details": line,
            "suggestion": "Спробуйте оновити або тимчасово вимкнути мод, згаданий у рядку помилки."
        });
    }

    if let Some(line) = find_line(
        log,
        &[
            "EXCEPTION_ACCESS_VIOLATION",
            "GLFW error",
            "Pixel format not accelerated",
            "driver does not appear to support OpenGL",
            "no OpenGL context",
            "No OpenGL context",
            "Failed to create OpenGL context",
        ],
    ) {
        return json!({
            "detected": true,
            "kind": "gpu",
            "mod_hint": Value::Null,
            "summary": "Збій графічного драйвера або OpenGL/GLFW",
            "details": line,
            "suggestion": "Оновіть драйвери відеокарти та перевірте налаштування шейдерів або роздільної здатності."
        });
    }

    json!({
        "detected": false,
        "kind": Value::Null,
        "mod_hint": Value::Null,
        "summary": "Явних відомих причин збою не виявлено.",
        "details": "",
        "suggestion": "Завантажте лог на mclo.gs, щоб подібрати діагностику."
    })
}

fn extract_mod_hint(line: &str) -> Option<String> {
    for token in line.split(|ch: char| ch.is_whitespace() || matches!(ch, '[' | ']' | '(' | ')' | ',' | ';' | '"' | '\'')) {
        if token.ends_with(".jar") && token.len() > 4 {
            return Some(token.to_owned());
        }
    }
    for marker in ["from mod ", "for mod ", "mod "] {
        if let Some(idx) = line.find(marker) {
            let rest = &line[idx + marker.len()..];
            let candidate: String = rest
                .trim_start_matches(['\'', '"', '`', '('])
                .chars()
                .take_while(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_'))
                .collect();
            if candidate.len() >= 2 && !matches!(candidate.as_str(), "id" | "is" | "or" | "in" | "to" | "of") {
                return Some(candidate);
            }
        }
    }
    None
}

fn find_line(log: &str, patterns: &[&str]) -> Option<String> {
    log.lines().find_map(|line| {
        patterns
            .iter()
            .any(|pattern| line.contains(pattern))
            .then(|| line.trim().chars().take(320).collect())
    })
}

fn is_token_char(byte: u8) -> bool {
    byte.is_ascii_alphanumeric()
        || matches!(byte, b'.' | b'_' | b'~' | b'+' | b'-' | b'/' | b'=')
}

fn is_b64url_char(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_')
}

fn redact_bearer(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    let mut last = 0;
    while i + 7 <= bytes.len() {
        if bytes[i..i + 6].eq_ignore_ascii_case(b"bearer")
            && bytes[i + 6].is_ascii_whitespace()
            && (i == 0 || !bytes[i - 1].is_ascii_alphanumeric())
        {
            let mut j = i + 7;
            while j < bytes.len() && bytes[j] == b' ' {
                j += 1;
            }
            let start = j;
            while j < bytes.len() && is_token_char(bytes[j]) {
                j += 1;
            }
            if j > start {
                out.push_str(&input[last..i]);
                out.push_str("Bearer [REDACTED]");
                last = j;
                i = j;
                continue;
            }
        }
        i += 1;
    }
    out.push_str(&input[last..]);
    out
}

fn redact_jwt(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    let mut last = 0;
    while i + 3 <= bytes.len() {
        if &bytes[i..i + 3] == b"eyJ"
            && (i == 0 || !is_b64url_char(bytes[i - 1]))
        {
            let mut j = i;
            let mut seg1 = 0;
            while j < bytes.len() && is_b64url_char(bytes[j]) {
                seg1 += 1;
                j += 1;
            }
            if seg1 >= 8 && j < bytes.len() && bytes[j] == b'.' {
                j += 1;
                let mut seg2 = 0;
                while j < bytes.len() && is_b64url_char(bytes[j]) {
                    seg2 += 1;
                    j += 1;
                }
                if seg2 >= 8 && j < bytes.len() && bytes[j] == b'.' {
                    j += 1;
                    let mut seg3 = 0;
                    while j < bytes.len() && is_b64url_char(bytes[j]) {
                        seg3 += 1;
                        j += 1;
                    }
                    if seg3 >= 8 {
                        out.push_str(&input[last..i]);
                        out.push_str("[REDACTED_JWT]");
                        last = j;
                        i = j;
                        continue;
                    }
                }
            }
        }
        i += 1;
    }
    out.push_str(&input[last..]);
    out
}

fn redact_token_fields(input: &str) -> String {
    const KEYS: [&[u8]; 12] = [
        b"accessToken",
        b"access_token",
        b"refreshToken",
        b"refresh_token",
        b"sessionId",
        b"session_id",
        b"clientToken",
        b"client_token",
        b"x-api-key",
        b"password",
        b"cookie",
        b"authorization",
    ];
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    let mut last = 0;
    while i < bytes.len() {
        if i + 7 <= bytes.len()
            && bytes[i..i + 6].eq_ignore_ascii_case(b"xbl3.0")
            && (i == 0 || !bytes[i - 1].is_ascii_alphanumeric())
        {
            let mut j = i + 6;
            let mut had_space = false;
            while j < bytes.len() && matches!(bytes[j], b' ' | b'\t') {
                had_space = true;
                j += 1;
            }
            if had_space && j + 2 <= bytes.len() && bytes[j].eq_ignore_ascii_case(&b'x') {
                j += 1;
                while j < bytes.len() && matches!(bytes[j], b' ' | b'\t') {
                    j += 1;
                }
                if j < bytes.len() && bytes[j] == b'=' {
                    j += 1;
                    while j < bytes.len() && matches!(bytes[j], b' ' | b'\t') {
                        j += 1;
                    }
                    if j < bytes.len() && matches!(bytes[j], b'"' | b'\'') {
                        j += 1;
                    }
                    let val_start = j;
                    while j < bytes.len()
                        && !matches!(
                            bytes[j],
                            b'"' | b'\'' | b' ' | b'\t' | b'\r' | b'\n' | b',' | b'}'
                        )
                    {
                        j += 1;
                    }
                    if j > val_start {
                        out.push_str(&input[last..val_start]);
                        out.push_str("[REDACTED]");
                        last = j;
                        i = j;
                        continue;
                    }
                }
            }
        }

        let matched = KEYS.iter().find(|key| {
            i + key.len() <= bytes.len()
                && bytes[i..i + key.len()].eq_ignore_ascii_case(key)
                && (i == 0 || !bytes[i - 1].is_ascii_alphanumeric())
        });
        if let Some(key) = matched {
            let is_cli_flag = i > 0 && bytes[i - 1] == b'-';
            let mut j = i + key.len();
            if j < bytes.len() && matches!(bytes[j], b'"' | b'\'') {
                j += 1;
            }
            let mut had_space = false;
            while j < bytes.len() && matches!(bytes[j], b' ' | b'\t') {
                had_space = true;
                j += 1;
            }
            let has_sep = j < bytes.len() && matches!(bytes[j], b':' | b'=');
            if has_sep || (is_cli_flag && had_space) {
                if has_sep {
                    j += 1;
                    while j < bytes.len() && matches!(bytes[j], b' ' | b'\t') {
                        j += 1;
                    }
                }
                if j < bytes.len() && matches!(bytes[j], b'"' | b'\'') {
                    j += 1;
                }
                let val_start = j;
                while j < bytes.len()
                    && !matches!(
                        bytes[j],
                        b'"' | b'\'' | b' ' | b'\t' | b'\r' | b'\n' | b',' | b'}'
                    )
                {
                    j += 1;
                }
                if key.eq_ignore_ascii_case(b"authorization")
                    && j > val_start
                    && (input[val_start..j].eq_ignore_ascii_case("basic")
                        || input[val_start..j].eq_ignore_ascii_case("bearer"))
                {
                    let mut k = j;
                    while k < bytes.len() && matches!(bytes[k], b' ' | b'\t') {
                        k += 1;
                    }
                    let tok_start = k;
                    while k < bytes.len()
                        && !matches!(
                            bytes[k],
                            b'"' | b'\'' | b' ' | b'\t' | b'\r' | b'\n' | b',' | b'}'
                        )
                    {
                        k += 1;
                    }
                    if k > tok_start {
                        j = k;
                    }
                }
                if j > val_start {
                    out.push_str(&input[last..val_start]);
                    out.push_str("[REDACTED]");
                    last = j;
                    i = j;
                    continue;
                }
            }
        }
        i += 1;
    }
    out.push_str(&input[last..]);
    out
}

fn replace_ascii_case_insensitive(
    haystack: &str,
    needle: &str,
    replacement: &str,
) -> String {
    if needle.is_empty() || haystack.len() < needle.len() {
        return haystack.to_string();
    }
    let h_bytes = haystack.as_bytes();
    let n_bytes = needle.as_bytes();
    let mut out = String::with_capacity(haystack.len());
    let mut i = 0;
    let mut last = 0;
    while i + n_bytes.len() <= h_bytes.len() {
        if h_bytes[i..i + n_bytes.len()].eq_ignore_ascii_case(n_bytes) {
            out.push_str(&haystack[last..i]);
            out.push_str(replacement);
            i += n_bytes.len();
            last = i;
        } else {
            i += 1;
        }
    }
    out.push_str(&haystack[last..]);
    out
}

/// Прибирає токени та ключі. Застосовується до кожного логу, який бачить інтерфейс.
pub(super) fn redact_secrets(content: &str) -> String {
    let mut text = redact_bearer(content);
    text = redact_jwt(&text);
    text = redact_token_fields(&text);
    if let Ok(key) = std::env::var("CURSEFORGE_API_KEY") {
        let key = key.trim();
        if !key.is_empty() {
            text = text.replace(key, "[REDACTED_SECRET]");
        }
    }
    text
}

pub(super) fn sanitize_for_upload(
    content: &str,
    extra_secrets: &[String],
) -> String {
    let mut text = redact_secrets(content);
    for secret in extra_secrets {
        let secret = secret.trim();
        if secret.len() >= 6 {
            text = text.replace(secret, "[REDACTED_SECRET]");
        }
    }
    for var in ["USERPROFILE", "HOME"] {
        if let Ok(home) = std::env::var(var) {
            let home = home.trim();
            if home.len() >= 4 {
                let escaped = home.replace('\\', "\\\\");
                let forward = home.replace('\\', "/");
                let mut variants = vec![escaped, home.to_string()];
                if forward != home {
                    variants.push(forward);
                }
                for pattern in variants {
                    if cfg!(windows) {
                        text = replace_ascii_case_insensitive(
                            &text,
                            &pattern,
                            "<HOME>",
                        );
                    } else {
                        text = text.replace(&pattern, "<HOME>");
                    }
                }
            }
        }
    }
    if text.len() > MAX_UPLOAD_BYTES {
        let start = text.len() - MAX_UPLOAD_BYTES;
        let boundary = text.ceil_char_boundary(start);
        text = text[boundary..].to_string();
    }
    text
}

pub(super) async fn upload_mclogs(
    content: &str,
    extra_secrets: &[String],
) -> super::Result<String> {
    if content.trim().is_empty() {
        return Err("Лог порожній.".into());
    }
    let mut sanitized = sanitize_for_upload(content, extra_secrets);
    let mut encoded = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("content", &sanitized)
        .finish();
    while encoded.len() > MAX_UPLOAD_BYTES && !sanitized.is_empty() {
        let excess = encoded.len() - MAX_UPLOAD_BYTES;
        let step = (excess / 3).max(1).min(sanitized.len());
        let boundary = sanitized.ceil_char_boundary(step);
        sanitized = sanitized[boundary..].to_string();
        encoded = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("content", &sanitized)
            .finish();
    }
    static CLIENT: LazyLock<std::result::Result<reqwest::Client, String>> =
        LazyLock::new(|| {
            reqwest::Client::builder()
                .https_only(true)
                .timeout(Duration::from_secs(15))
                .build()
                .map_err(|err| format!("Failed to build HTTP client: {err}"))
        });
    let client = CLIENT.as_ref().map_err(|err| err.clone())?;

    #[derive(Deserialize)]
    struct McLogsResponse {
        success: bool,
        url: Option<String>,
        error: Option<String>,
    }

    let response: McLogsResponse = client
        .post("https://api.mclo.gs/1/log")
        .header(
            reqwest::header::CONTENT_TYPE,
            "application/x-www-form-urlencoded",
        )
        .body(encoded)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;

    if !response.success {
        return Err(response
            .error
            .unwrap_or_else(|| "Не вдалося завантажити лог на mclo.gs.".into())
            .into());
    }
    let url = response
        .url
        .filter(|u| u.starts_with("https://mclo.gs/"))
        .ok_or("Сервер mclo.gs повернув некоректне посилання.")?;
    Ok(url)
}

#[cfg(test)]
mod tests {
    use super::{analyze, sanitize_for_upload};

    #[test]
    fn detects_out_of_memory() {
        let res = analyze(
            "java.lang.OutOfMemoryError: Java heap space\n\tat net.minecraft...",
        );
        assert_eq!(res["detected"], true);
        assert_eq!(res["kind"], "memory");
    }

    #[test]
    fn detects_java_version_mismatch() {
        let res = analyze(
            "java.lang.UnsupportedClassVersionError: class file version 65.0",
        );
        assert_eq!(res["detected"], true);
        assert_eq!(res["kind"], "java");
    }

    #[test]
    fn detects_missing_dependency() {
        let res = analyze(
            "ModResolutionException: Missing or unsupported mandatory dependencies: fabric-api",
        );
        assert_eq!(res["detected"], true);
        assert_eq!(res["kind"], "dependency");
    }

    #[test]
    fn opengl_mention_is_not_a_driver_crash() {
        let res = analyze("[Render thread/INFO]: OpenGL Version: 4.6.0 NVIDIA 580.88");
        assert_eq!(res["detected"], false);
        let res = analyze("WGL: The driver does not appear to support OpenGL");
        assert_eq!(res["kind"], "gpu");
    }

    #[test]
    fn clean_log_reports_not_detected() {
        let res = analyze("[main/INFO]: Sound engine started");
        assert_eq!(res["detected"], false);
    }

    #[test]
    fn sanitizes_tokens_and_secrets() {
        let raw = r#"Authorization: Bearer secret123.abc "accessToken":"my_tok" jwt=eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3OCJ9.signature123 MY_API_TOKEN_VALUE --accessToken cli_tok_1 --refreshToken 'cli_ref_2' XBL3.0 x=uhs123;xbltok456 SESSIONID='sess_val' x-api-key: cf_key_999 password=hunter2 cookie: sid=abc Authorization: Basic dXNlcjpwYXNz"#;
        let out = sanitize_for_upload(raw, &["MY_API_TOKEN_VALUE".to_string()]);
        assert!(!out.contains("secret123.abc"));
        assert!(!out.contains("my_tok"));
        assert!(!out.contains("signature123"));
        assert!(!out.contains("MY_API_TOKEN_VALUE"));
        assert!(!out.contains("cli_tok_1"));
        assert!(!out.contains("cli_ref_2"));
        assert!(!out.contains("xbltok456"));
        assert!(!out.contains("sess_val"));
        assert!(!out.contains("cf_key_999"));
        assert!(!out.contains("hunter2"));
        assert!(!out.contains("sid=abc"));
        assert!(!out.contains("dXNlcjpwYXNz"));
    }
}
