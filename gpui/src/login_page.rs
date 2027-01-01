//! Правила вікна входу: куди сторінці Microsoft можна переходити і коли вхід завершено.

use url::Url;

/// Вузли, на яких Microsoft проводить вхід: сама сторінка, реєстрація, підтвердження особи.
const SIGN_IN_HOSTS: [&str; 8] = [
    "login.live.com",
    "account.live.com",
    "signup.live.com",
    "login.microsoftonline.com",
    "login.microsoft.com",
    "account.microsoft.com",
    "sisu.xboxlive.com",
    "login.xboxlive.com",
];

/// Чому сторінка не дала коду.
#[derive(Debug, PartialEq)]
pub enum Refusal {
    /// Людина сама відмовилася на сторінці Microsoft.
    Cancelled,
    /// Відповідь не від того входу, який почав лаунчер.
    Mismatch,
    Microsoft(String),
}

/// Що робити з переходом сторінки. Без `Debug`: код входу не має потрапити в журнал.
#[cfg_attr(test, derive(Debug, PartialEq))]
pub enum Step {
    Follow,
    Finish(Result<String, Refusal>),
    /// Стороння адреса. `Some`, якщо її можна відкрити у звичайному браузері.
    Leave(Option<Url>),
}

/// Пам'ятає, який саме вхід почато.
pub struct Guard {
    state: Option<String>,
}

fn param(url: &Url, name: &str) -> Option<String> {
    url.query_pairs()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.into_owned())
        .filter(|value| !value.is_empty())
}

impl Guard {
    pub fn new(login_url: &str) -> Self {
        Self {
            state: Url::parse(login_url)
                .ok()
                .and_then(|url| param(&url, "state")),
        }
    }

    pub fn step(&self, address: &str) -> Step {
        let Ok(url) = Url::parse(address) else {
            return Step::Leave(None);
        };
        if url.scheme() != "https" || !url.username().is_empty() || url.password().is_some() {
            return Step::Leave(None);
        }
        if url.host_str() == Some("login.live.com")
            && url.port().is_none()
            && url.path() == "/oauth20_desktop.srf"
        {
            return Step::Finish(self.result(&url));
        }
        if url
            .host_str()
            .is_some_and(|host| SIGN_IN_HOSTS.contains(&host))
        {
            Step::Follow
        } else {
            Step::Leave(Some(url))
        }
    }

    fn result(&self, url: &Url) -> Result<String, Refusal> {
        if self.state.is_some() && param(url, "state") != self.state {
            return Err(Refusal::Mismatch);
        }
        if let Some(error) = param(url, "error") {
            return Err(if error == "access_denied" {
                Refusal::Cancelled
            } else {
                Refusal::Microsoft(param(url, "error_description").unwrap_or(error))
            });
        }
        param(url, "code").ok_or_else(|| Refusal::Microsoft("код входу не надійшов".to_owned()))
    }
}

/// Чому вставлене не підходить.
#[derive(Debug, PartialEq)]
pub enum PasteError {
    Empty,
    /// Адреса не тієї сторінки, на якій закінчується вхід.
    WrongPage,
    NotACode,
    Refused(Refusal),
}

impl Guard {
    /// Дістає код із того, що людина вставила: повної адреси останньої сторінки або самого коду.
    pub fn paste(&self, input: &str) -> Result<String, PasteError> {
        // Довгу адресу часто копіюють із переносами рядків.
        let input: String = input
            .chars()
            .filter(|letter| !matches!(letter, '\r' | '\n' | '\t'))
            .collect();
        let input = input.trim_matches(|letter: char| {
            letter.is_whitespace()
                || matches!(letter, '"' | '\'' | '`' | '<' | '>' | '«' | '»' | '“' | '”')
        });
        if input.is_empty() {
            return Err(PasteError::Empty);
        }
        if input.contains("://") || input.contains('/') {
            let address = if input.starts_with("login.live.com/") {
                format!("https://{input}")
            } else {
                input.to_owned()
            };
            return match self.step(&address) {
                Step::Finish(result) => result.map_err(PasteError::Refused),
                _ => Err(PasteError::WrongPage),
            };
        }
        // Лише частина адреси після знака питання.
        let query = input.trim_start_matches('?');
        let code = if query.starts_with("code=") || query.contains("&code=") {
            url::form_urlencoded::parse(query.as_bytes())
                .find(|(key, _)| key == "code")
                .map(|(_, value)| value.into_owned())
        } else {
            // Код, скопійований з адреси, може бути закодований відсотками.
            url::form_urlencoded::parse(format!("code={}", input.replace('+', "%2B")).as_bytes())
                .next()
                .filter(|_| !input.contains(['&', '=']))
                .map(|(_, value)| value.into_owned())
        };
        code.filter(|code| is_code(code))
            .ok_or(PasteError::NotACode)
    }
}

fn is_code(code: &str) -> bool {
    (MIN_CODE..=4096).contains(&code.len())
        && code
            .bytes()
            .all(|letter| letter.is_ascii_alphanumeric() || b"._-!*$~+".contains(&letter))
}

/// Коротшого коду Microsoft не дає, а пароль чи випадкове слово сюди зазвичай не дотягне.
pub const MIN_CODE: usize = 20;

#[cfg(test)]
mod tests {
    use super::*;

    const LOGIN: &str = "https://login.live.com/oauth20_authorize.srf?client_id=1&state=abc";
    const DONE: &str = "https://login.live.com/oauth20_desktop.srf";

    fn step(address: &str) -> Step {
        Guard::new(LOGIN).step(address)
    }

    #[test]
    fn code_is_taken_only_from_the_expected_redirect() {
        assert_eq!(
            step(&format!("{DONE}?code=M.C1%21x&state=abc")),
            Step::Finish(Ok("M.C1!x".to_owned()))
        );
        for address in [
            "https://login.live.com.example.com/oauth20_desktop.srf?code=x&state=abc",
            "https://example.com/oauth20_desktop.srf?code=x&state=abc",
            "https://account.live.com/oauth20_desktop.srf?code=x&state=abc",
            "https://login.live.com:8443/oauth20_desktop.srf?code=x&state=abc",
            "https://login.live.com/oauth20_desktop.srf/x?code=x&state=abc",
            "http://login.live.com/oauth20_desktop.srf?code=x&state=abc",
            "https://login.live.com@example.com/oauth20_desktop.srf?code=x&state=abc",
        ] {
            assert!(!matches!(step(address), Step::Finish(_)), "{address}");
        }
    }

    #[test]
    fn state_must_match_when_the_core_gave_one() {
        for query in ["code=x", "code=x&state=other", "code=x&state="] {
            assert_eq!(
                step(&format!("{DONE}?{query}")),
                Step::Finish(Err(Refusal::Mismatch))
            );
        }
        let guard = Guard::new("https://login.live.com/oauth20_authorize.srf?client_id=1");
        assert_eq!(
            guard.step(&format!("{DONE}?code=x")),
            Step::Finish(Ok("x".to_owned()))
        );
    }

    #[test]
    fn refusals_are_told_apart() {
        let refusal = |query: &str| step(&format!("{DONE}?state=abc&{query}"));
        assert_eq!(
            refusal("error=access_denied"),
            Step::Finish(Err(Refusal::Cancelled))
        );
        assert_eq!(
            refusal("error=server_error&error_description=Busy"),
            Step::Finish(Err(Refusal::Microsoft("Busy".to_owned())))
        );
        assert!(matches!(refusal("code="), Step::Finish(Err(_))));
    }

    const CODE: &str = "M.C524_BAY.2.U.1a2b3c4d-5e6f-7a8b!x*y$";

    fn paste(input: &str) -> Result<String, PasteError> {
        Guard::new(LOGIN).paste(input)
    }

    #[test]
    fn pasted_address_and_bare_code_are_accepted() {
        for input in [
            format!("{DONE}?code={CODE}&state=abc"),
            format!("{DONE}?lc=1033&state=abc&extra=1&code={CODE}#frag"),
            format!("  \"{DONE}?code={CODE}&state=abc\"\r\n"),
            format!("«{DONE}?code=M.C524_BAY.2.U.1a2b\n3c4d-5e6f-7a8b%21x%2Ay%24&state=abc»"),
            format!("login.live.com/oauth20_desktop.srf?code={CODE}&state=abc"),
            CODE.to_owned(),
            format!("\t'{CODE}' "),
            "M.C524_BAY.2.U.1a2b3c4d-5e6f-7a8b%21x%2ay%24".to_owned(),
            format!("code={CODE}&state=abc"),
            format!("?state=abc&code={CODE}"),
        ] {
            assert_eq!(paste(&input).as_deref(), Ok(CODE), "{input}");
        }
    }

    #[test]
    fn pasted_strangers_are_rejected() {
        for input in [
            format!("https://login.live.com.example.com/oauth20_desktop.srf?code={CODE}&state=abc"),
            format!(
                "https://example.com/?u=https://login.live.com/oauth20_desktop.srf&code={CODE}"
            ),
            format!("https://login.live.com@example.com/oauth20_desktop.srf?code={CODE}&state=abc"),
            format!("http://login.live.com/oauth20_desktop.srf?code={CODE}&state=abc"),
            format!("login.live.com.example.com/oauth20_desktop.srf?code={CODE}&state=abc"),
            LOGIN.to_owned(),
        ] {
            assert_eq!(paste(&input), Err(PasteError::WrongPage), "{input}");
        }
        assert_eq!(
            paste(&format!("{DONE}?code={CODE}&state=other")),
            Err(PasteError::Refused(Refusal::Mismatch))
        );
        assert_eq!(
            paste(&format!("{DONE}?error=access_denied&state=abc")),
            Err(PasteError::Refused(Refusal::Cancelled))
        );
    }

    #[test]
    fn pasted_noise_is_not_a_code() {
        assert_eq!(paste(" \n\"\" "), Err(PasteError::Empty));
        for input in [
            "слово",
            "short",
            "a sentence that is clearly not a code",
            "state=abc&lc=1033&something=else",
            "code=",
            "M.C524_BAY.2.U.1a2b3c4d%0A5e6f",
        ] {
            assert_eq!(paste(input), Err(PasteError::NotACode), "{input}");
        }
    }

    #[test]
    fn only_microsoft_pages_open_inside() {
        assert_eq!(step(LOGIN), Step::Follow);
        assert_eq!(step("https://account.live.com/recover"), Step::Follow);
        assert!(matches!(
            step("https://www.microsoft.com/privacy"),
            Step::Leave(Some(_))
        ));
        for address in [
            "http://login.live.com/",
            "file:///C:/Windows",
            "javascript:alert(1)",
            "ms-settings:",
            "about:blank",
            "https://user:pass@login.live.com/",
        ] {
            assert_eq!(step(address), Step::Leave(None), "{address}");
        }
    }
}
