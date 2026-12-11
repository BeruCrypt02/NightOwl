use ratatui::{style::Style, text::Line};
use serde::{Deserialize, Serialize};
use std::{
    cell::Cell,
    collections::{BTreeSet, HashMap},
    marker::PhantomData,
    rc::Rc,
    sync::OnceLock,
};
use unicode_bidi::{BidiInfo, Level};

#[derive(Default, Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum Language {
    #[default]
    #[serde(rename = "en")]
    English,
    #[serde(rename = "ar")]
    Arabic,
}

impl Language {
    pub fn next(self) -> Self {
        match self {
            Self::English => Self::Arabic,
            Self::Arabic => Self::English,
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Self::English => "en",
            Self::Arabic => "ar",
        }
    }
}

thread_local! {
    static LANGUAGE: Cell<Language> = const { Cell::new(Language::English) };
}

pub struct LanguageGuard {
    previous: Language,
    thread: PhantomData<Rc<()>>,
}

impl Drop for LanguageGuard {
    fn drop(&mut self) {
        LANGUAGE.set(self.previous);
    }
}

pub fn enter(language: Language) -> LanguageGuard {
    LanguageGuard {
        previous: LANGUAGE.replace(language),
        thread: PhantomData,
    }
}

pub fn rtl() -> bool {
    LANGUAGE.get() == Language::Arabic
}

pub fn translate(source: &str) -> String {
    if !rtl() {
        return source.into();
    }
    let messages = messages();
    if let Some(translated) = messages.lookup(source) {
        return translated;
    }
    source
        .split_inclusive('\n')
        .map(|segment| {
            let content = segment.trim_end_matches(['\r', '\n']);
            let trailing = &segment[content.len()..];
            format!("{}{trailing}", messages.segment(content))
        })
        .collect()
}

pub fn line(source: &str) -> String {
    display(&translate(source))
}

pub fn wrap(source: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    let mut lines = Vec::new();
    for source in translate(source).split('\n') {
        let mut current = String::new();
        for word in source.split_whitespace() {
            if !current.is_empty() && cells(&current) + 1 + cells(word) > width {
                lines.push(display(&std::mem::take(&mut current)));
            }
            if !current.is_empty() {
                current.push(' ');
            }
            let word = Line::from(word);
            for grapheme in word.styled_graphemes(Style::default()) {
                if !current.is_empty() && cells(&current) + cells(grapheme.symbol) > width {
                    lines.push(display(&std::mem::take(&mut current)));
                }
                current.push_str(grapheme.symbol);
            }
        }
        lines.push(display(&current));
    }
    lines
}

fn cells(text: &str) -> usize {
    Line::from(text).width()
}

fn display(logical: &str) -> String {
    input_line(logical).0
}

pub fn input_line(logical: &str) -> (String, usize) {
    if !rtl() || !BidiInfo::new(logical, None).has_rtl() {
        return (logical.into(), cells(logical));
    }
    static RESHAPER: OnceLock<arabic_reshaper::ArabicReshaper<'static>> = OnceLock::new();
    let shaped = RESHAPER
        .get_or_init(|| {
            let mut reshaper = arabic_reshaper::ArabicReshaper::new();
            reshaper.configuration.insert("delete_harakat", false);
            reshaper
        })
        .reshape(logical);
    let bidi = BidiInfo::new(&shaped, Some(Level::rtl()));
    let mut output = String::new();
    let mut cursor = 0;
    let mut column = 0;
    for paragraph in &bidi.paragraphs {
        let levels = bidi.reordered_levels_per_char(paragraph, paragraph.range.clone());
        let text = Line::from(&shaped[paragraph.range.clone()]);
        let mut byte = paragraph.range.start;
        let mut clusters = Vec::new();
        let mut cluster_levels = Vec::new();
        for grapheme in text.styled_graphemes(Style::default()) {
            let index = shaped[..byte].chars().count();
            cluster_levels.push(levels[index]);
            clusters.push(grapheme.symbol);
            byte += grapheme.symbol.len();
        }
        for index in BidiInfo::reorder_visual(&cluster_levels) {
            let width = cells(clusters[index]);
            if index + 1 == clusters.len() {
                cursor = column
                    + if cluster_levels[index].is_rtl() {
                        0
                    } else {
                        width
                    };
            }
            for character in clusters[index].chars() {
                output.push(if cluster_levels[index].is_rtl() {
                    mirror(character)
                } else {
                    character
                });
            }
            column += width;
        }
    }
    (output, cursor)
}

fn mirror(character: char) -> char {
    match character {
        '(' => ')',
        ')' => '(',
        '[' => ']',
        ']' => '[',
        '{' => '}',
        '}' => '{',
        '<' => '>',
        '>' => '<',
        '\u{00ab}' => '\u{00bb}',
        '\u{00bb}' => '\u{00ab}',
        '\u{2039}' => '\u{203a}',
        '\u{203a}' => '\u{2039}',
        '\u{2045}' => '\u{2046}',
        '\u{2046}' => '\u{2045}',
        '\u{207d}' => '\u{207e}',
        '\u{207e}' => '\u{207d}',
        '\u{208d}' => '\u{208e}',
        '\u{208e}' => '\u{208d}',
        '\u{2308}' => '\u{2309}',
        '\u{2309}' => '\u{2308}',
        '\u{230a}' => '\u{230b}',
        '\u{230b}' => '\u{230a}',
        '\u{3008}' => '\u{3009}',
        '\u{3009}' => '\u{3008}',
        '\u{300a}' => '\u{300b}',
        '\u{300b}' => '\u{300a}',
        '\u{ff08}' => '\u{ff09}',
        '\u{ff09}' => '\u{ff08}',
        '\u{ff3b}' => '\u{ff3d}',
        '\u{ff3d}' => '\u{ff3b}',
        '\u{ff5b}' => '\u{ff5d}',
        '\u{ff5d}' => '\u{ff5b}',
        other => other,
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    key: String,
    en: String,
    ar: String,
}

#[derive(Debug)]
struct Pattern {
    literals: Vec<String>,
    names: Vec<String>,
}

impl Pattern {
    fn parse(text: &str) -> Option<Self> {
        let mut literals = Vec::new();
        let mut names = Vec::new();
        let mut rest = text;
        while let Some(start) = rest.find('{') {
            let literal = &rest[..start];
            if literal.contains('}') || (!names.is_empty() && literal.is_empty()) {
                return None;
            }
            literals.push(literal.into());
            let end = rest[start + 1..].find('}')? + start + 1;
            let name = &rest[start + 1..end];
            if name.is_empty()
                || !name.chars().enumerate().all(|(index, c)| {
                    c == '_' || c.is_ascii_alphabetic() || (index > 0 && c.is_ascii_digit())
                })
            {
                return None;
            }
            names.push(name.into());
            rest = &rest[end + 1..];
        }
        if rest.contains('}') {
            return None;
        }
        literals.push(rest.into());
        Some(Self { literals, names })
    }

    fn captures<'a>(&self, source: &'a str) -> Option<HashMap<&str, &'a str>> {
        let mut rest = source.strip_prefix(&self.literals[0])?;
        let mut values = HashMap::new();
        for (index, name) in self.names.iter().enumerate() {
            let following = &self.literals[index + 1];
            let length = if index + 1 == self.names.len() {
                rest.strip_suffix(following)?.len()
            } else {
                rest.find(following)?
            };
            let value = &rest[..length];
            if value.contains(['\r', '\n'])
                || (numeric(name)
                    && (value.is_empty() || !value.bytes().all(|c| c.is_ascii_digit())))
            {
                return None;
            }
            if values
                .insert(name.as_str(), value)
                .is_some_and(|previous| previous != value)
            {
                return None;
            }
            rest = &rest[length + following.len()..];
        }
        rest.is_empty().then_some(values)
    }

    fn format(&self, values: &HashMap<&str, &str>) -> String {
        let mut result = self.literals[0].clone();
        for (index, name) in self.names.iter().enumerate() {
            result.push_str(values[name.as_str()]);
            result.push_str(&self.literals[index + 1]);
        }
        result
    }
}

fn numeric(name: &str) -> bool {
    matches!(
        name,
        "count"
            | "ready"
            | "already"
            | "unavailable"
            | "shown"
            | "selected"
            | "completed"
            | "total"
            | "skipped"
            | "first"
            | "last"
            | "index"
    )
}

#[derive(Debug)]
struct Messages {
    exact: HashMap<String, String>,
    templates: Vec<(Pattern, Pattern)>,
}

impl Messages {
    fn load(documents: &[&str]) -> Result<Self, String> {
        let mut exact = HashMap::new();
        let mut templates = Vec::new();
        let mut keys = BTreeSet::new();
        for document in documents {
            let entries: Vec<Entry> =
                serde_json::from_str(document).map_err(|error| error.to_string())?;
            for entry in entries {
                if entry.key.trim().is_empty()
                    || entry.en.trim().is_empty()
                    || entry.ar.trim().is_empty()
                    || !keys.insert(entry.key.clone())
                {
                    return Err(format!("Empty or duplicate locale entry: {}", entry.key));
                }
                let source = Pattern::parse(&entry.en)
                    .ok_or_else(|| format!("Invalid English template: {}", entry.key))?;
                let target = Pattern::parse(&entry.ar)
                    .ok_or_else(|| format!("Invalid Arabic template: {}", entry.key))?;
                let mut source_names = source.names.clone();
                let mut target_names = target.names.clone();
                source_names.sort();
                target_names.sort();
                if source_names != target_names
                    || (!source.names.is_empty() && source.literals.iter().all(String::is_empty))
                {
                    return Err(format!("Mismatched locale placeholders: {}", entry.key));
                }
                if let Some(previous) = exact.insert(entry.en.clone(), entry.ar.clone()) {
                    if previous != entry.ar {
                        return Err(format!("Ambiguous English locale source: {}", entry.key));
                    }
                }
                if !source.names.is_empty() {
                    templates.push((source, target));
                }
            }
        }
        templates.sort_by_key(|(source, _)| {
            std::cmp::Reverse(source.literals.iter().map(String::len).sum::<usize>())
        });
        Ok(Self { exact, templates })
    }

    fn lookup(&self, source: &str) -> Option<String> {
        self.exact.get(source).cloned().or_else(|| {
            self.templates.iter().find_map(|(pattern, target)| {
                pattern
                    .captures(source)
                    .map(|values| target.format(&values))
            })
        })
    }

    fn segment(&self, source: &str) -> String {
        if let Some(translated) = self.lookup(source) {
            return translated;
        }
        let content = source.trim();
        if let Some(translated) = self.lookup(content) {
            let start = source.len() - source.trim_start().len();
            return format!(
                "{}{translated}{}",
                &source[..start],
                &source[start + content.len()..]
            );
        }
        source.into()
    }
}

fn messages() -> &'static Messages {
    static MESSAGES: OnceLock<Messages> = OnceLock::new();
    MESSAGES.get_or_init(|| {
        Messages::load(&[
            include_str!("../assets/locales/ui.json"),
            include_str!("../assets/locales/catalog.json"),
        ])
        .expect("Bundled localization data must be valid")
    })
}
