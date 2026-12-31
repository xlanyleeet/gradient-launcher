//! Текст логу, поділений на рядки з рівнями, і пошук у ньому.

use std::ops::Range;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Default)]
pub enum Level {
    #[default]
    Info,
    Warning,
    Error,
}

#[derive(Default, PartialEq)]
pub struct LogText {
    text: String,
    lines: Vec<(Range<usize>, Level)>,
}

impl LogText {
    pub fn new(text: String) -> Self {
        let mut lines = Vec::new();
        let mut level = Level::Info;
        let mut start = 0;
        for line in text.split_inclusive('\n') {
            let end = start + line.trim_end_matches(['\r', '\n']).len();
            // Рядки без позначки, наприклад стек помилки, належать до попереднього запису.
            level = level_of(&text[start..end]).unwrap_or(level);
            lines.push((start..end, level));
            start += line.len();
        }
        Self { text, lines }
    }

    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    pub fn line(&self, index: usize) -> (&str, Level) {
        let (range, level) = &self.lines[index];
        (&self.text[range.clone()], *level)
    }

    /// Номери рядків, які не нижчі за `level` і містять `query`.
    pub fn find(&self, query: &str, level: Level) -> Vec<usize> {
        let query = query.trim().to_lowercase();
        (0..self.lines.len())
            .filter(|&index| {
                let (line, own) = self.line(index);
                own >= level && (query.is_empty() || line.to_lowercase().contains(&query))
            })
            .collect()
    }

    pub fn copy(&self, lines: &[usize]) -> String {
        let mut text = String::new();
        for &index in lines {
            text.push_str(self.line(index).0);
            text.push('\n');
        }
        text
    }

    /// Найдовший із показаних рядків: за ним список знає, як далеко гортати вбік.
    pub fn longest(&self, lines: &[usize]) -> Option<usize> {
        (0..lines.len()).max_by_key(|&index| self.lines[lines[index]].0.len())
    }
}

/// Рівень із заголовка запису: `[18:07:00] [main/WARN]: …`.
fn level_of(line: &str) -> Option<Level> {
    if !line.starts_with('[') {
        // Помилка Java без заголовка: `Exception in thread "main" …`.
        return line
            .starts_with("Exception in thread")
            .then_some(Level::Error);
    }
    // Далі від початку такі слова вже належать до самого повідомлення.
    line.split(']').take(3).find_map(|part| {
        let word = part.rsplit(['/', '[', ' ']).next()?;
        match word {
            "WARN" | "WARNING" => Some(Level::Warning),
            "ERROR" | "FATAL" | "SEVERE" => Some(Level::Error),
            "INFO" | "DEBUG" | "TRACE" => Some(Level::Info),
            _ => None,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::{Level, LogText};

    const LOG: &str = "[18:07:00] [main/INFO]: Старт ERROR у тексті\r\n\
        [18:07:01] [Render thread/WARN] (fabric): Попередження\n\
        [18:07:02] [main/ERROR]: Збій\n\
        java.lang.RuntimeException: x\n\tat a.b.C\n\
        [18:07:03] [main/INFO]: Далі";

    #[test]
    fn stack_traces_keep_the_level_of_their_record() {
        let log = LogText::new(LOG.into());
        let levels: Vec<_> = (0..6).map(|index| log.line(index).1).collect();
        use Level::*;
        assert_eq!(levels, [Info, Warning, Error, Error, Error, Info]);
        assert_eq!(
            log.line(0).0,
            "[18:07:00] [main/INFO]: Старт ERROR у тексті"
        );
    }

    #[test]
    fn search_ignores_case_and_respects_the_level() {
        let log = LogText::new(LOG.into());
        assert_eq!(log.find("збій", Level::Info), [2]);
        assert_eq!(log.find("", Level::Warning), [1, 2, 3, 4]);
        assert_eq!(log.find("старт", Level::Error), [0usize; 0]);
        assert_eq!(log.copy(&[4]), "\tat a.b.C\n");
        assert_eq!(log.longest(&[]), None);
    }
}
