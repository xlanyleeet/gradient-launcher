//! Аргументи Java одним рядком. Лапки працюють так само, як у ядрі: воно розбирає рядок лише
//! для окремої збірки, а для спільних налаштувань чекає на готовий список.

pub fn split(line: &str) -> Vec<String> {
    let mut arguments = Vec::new();
    let mut current: Option<String> = None;
    let mut quote = None;
    let mut letters = line.chars().peekable();
    while let Some(letter) = letters.next() {
        match quote {
            Some(open) if letter == open => quote = None,
            Some('"') if letter == '\\' && matches!(letters.peek(), Some('"' | '\\')) => {
                current.get_or_insert_default().extend(letters.next());
            }
            Some(_) => current.get_or_insert_default().push(letter),
            None if matches!(letter, '"' | '\'') => {
                quote = Some(letter);
                current.get_or_insert_default();
            }
            None if letter.is_whitespace() => arguments.extend(current.take()),
            None => current.get_or_insert_default().push(letter),
        }
    }
    arguments.extend(current);
    arguments
}

pub fn join(arguments: &[String]) -> String {
    let quoted: Vec<_> = arguments
        .iter()
        .map(|argument| {
            let special = |letter: char| letter.is_whitespace() || "\"'\\".contains(letter);
            if !argument.is_empty() && !argument.contains(special) {
                return argument.clone();
            }
            let escaped = argument.replace('\\', "\\\\").replace('"', "\\\"");
            format!("\"{escaped}\"")
        })
        .collect();
    quoted.join(" ")
}

/// Чи закрито всі лапки.
pub fn is_complete(line: &str) -> bool {
    // Незакриті лапки поглинуть дописане слово, а закриті ні.
    split(&format!("{line} end"))
        .last()
        .is_some_and(|last| last == "end")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arguments_survive_a_round_trip() {
        let arguments = [
            "-Xss4M",
            "-Dpath=C:\\Мої файли\\a",
            "",
            "it's",
            "say \"hi\"",
        ]
        .map(String::from);
        assert_eq!(split(&join(&arguments)), arguments);
    }

    #[test]
    fn quotes_group_words() {
        assert_eq!(split("  -a  \"b c\"d 'e f' "), ["-a", "b cd", "e f"]);
        assert!(split("   ").is_empty());
        assert!(is_complete("-a \"b c\""));
        assert!(is_complete(""));
        assert!(!is_complete("-a \"b c"));
    }
}
