//! Опис проєкту: Markdown без картинок і HTML. Автори вставляють туди значки зі сторонніх сайтів,
//! а відкриття сторінки не повинне надсилати запити невідомим серверам.

pub fn clean(source: &str) -> String {
    let mut text = String::with_capacity(source.len());
    let mut fenced = false;
    for line in without_comments(source).lines() {
        if line.trim_start().starts_with("```") {
            fenced = !fenced;
            text.push_str(line);
        } else if fenced {
            text.push_str(line);
        } else {
            let line = without_tags(&without_images(line));
            let line = line.trim_end();
            // Після прибраних значків лишаються порожні посилання та самі розділювачі.
            if !line.trim().chars().all(|letter| "|·•".contains(letter)) {
                text.push_str(line);
            }
        }
        text.push('\n');
    }
    let mut result = String::with_capacity(text.len());
    let mut empty = 0;
    for line in text.trim().lines() {
        empty = if line.is_empty() { empty + 1 } else { 0 };
        if empty < 2 {
            result.push_str(line);
            result.push('\n');
        }
    }
    result
}

fn without_comments(source: &str) -> String {
    let mut text = String::with_capacity(source.len());
    let mut rest = source;
    while let Some(start) = rest.find("<!--") {
        text.push_str(&rest[..start]);
        match rest[start..].find("-->") {
            Some(end) => rest = &rest[start + end + 3..],
            None => return text,
        }
    }
    text + rest
}

/// Прибирає `![опис](адреса)`, а разом із ним і посилання, у якому більше нічого не лишилося.
fn without_images(line: &str) -> String {
    let mut text = line.to_owned();
    while let Some(start) = text.find("![") {
        let Some(end) = link_end(&text[start + 1..]) else {
            break;
        };
        text.replace_range(start..start + 1 + end, "");
    }
    while let Some(start) = text.find("[]") {
        let Some(end) = link_end(&text[start..]) else {
            break;
        };
        text.replace_range(start..start + end, "");
    }
    text
}

/// Довжина `[опис](адреса)` або `[опис][мітка]` від початку рядка.
fn link_end(text: &str) -> Option<usize> {
    let label = closing(text, b'[', b']')?;
    let rest = &text[label..];
    let target = match rest.as_bytes().first() {
        Some(b'(') => closing(rest, b'(', b')')?,
        Some(b'[') => closing(rest, b'[', b']')?,
        _ => 0,
    };
    Some(label + target)
}

fn closing(text: &str, open: u8, close: u8) -> Option<usize> {
    let mut depth = 0;
    for (index, byte) in text.bytes().enumerate() {
        if byte == open {
            depth += 1;
        } else if byte == close {
            depth -= 1;
            if depth == 0 {
                return Some(index + 1);
            }
        }
    }
    None
}

fn without_tags(line: &str) -> String {
    let mut text = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(start) = rest.find('<') {
        text.push_str(&rest[..start]);
        rest = &rest[start..];
        let name = rest[1..].trim_start_matches('/');
        let is_tag = name.starts_with(|letter: char| letter.is_ascii_alphabetic())
            && !name.starts_with("http");
        match rest.find('>') {
            Some(end) if is_tag => rest = &rest[end + 1..],
            // Тег закінчується на іншому рядку.
            None if is_tag => rest = "",
            _ => {
                text.push('<');
                rest = &rest[1..];
            }
        }
    }
    text + rest
}

#[cfg(test)]
mod tests {
    use super::clean;

    #[test]
    fn images_and_html_are_removed() {
        let source = "<p align=\"center\">\n<img src=\"https://a.example/b.png\"></p>\n\n\
            [![Discord](https://b.example/c.png)](https://discord.example) | ![x][y]\n\n\
            # Назва\n<!-- примітка\nдалі -->\nТекст <b>жирний</b> 1 < 2 і <https://modrinth.com>";
        assert_eq!(
            clean(source),
            "# Назва\n\nТекст жирний 1 < 2 і <https://modrinth.com>\n"
        );
    }

    #[test]
    fn code_and_links_stay() {
        let source = "```xml\n<tag>![a](b)</tag>\n```\n[Вікі](https://a.example/(x)) ![незакрито";
        assert_eq!(clean(source), format!("{source}\n"));
    }
}
