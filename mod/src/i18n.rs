// What a player reads, in the language of their client: Ukrainian, English or Russian.
//
// The same file sits in each of our server mods (the progression mod has its own older copy
// of the same idea). The mod keeps writing its texts in one language, its source language,
// and sends them through `tr` just before they reach a player. A table gives each phrase in
// the other two languages:
//
//     uk<TAB>en<TAB>ru                      (the header: which language each column is)
//     Регіон {} створено<TAB>Region {} created<TAB>Регион {} создан
//
// The column of the source language is the key, exactly as the code writes the phrase.
// `{}` in a key is a hole: whatever stands there in the finished text (a number, a name, a
// phrase that is translated in turn) is carried into the translation. Lines (`\n`), card parts
// (`¶`) and tab columns are translated one by one, colour codes (`§a`) and spaces at the edges
// of a phrase stay where they were. A phrase the table lacks, or an empty cell, stays as the
// code wrote it. Lines starting with `# ` are notes.
//
// The language of each player comes from their client: `player_client(uuid).language`
// (`uk_ua`, `en_us`, `ru_ru`...) when they log in, then `player_locale_change`. Russian for
// Russian and Belarusian, Ukrainian for Ukrainian, English for every other language; Ukrainian
// while it is not known yet (most of our players).

#![allow(dead_code)]

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock, PoisonError};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Lang {
    #[default]
    Uk,
    En,
    Ru,
}

impl Lang {
    pub const ALL: [Lang; 3] = [Lang::Uk, Lang::En, Lang::Ru];

    /// From a client's locale (`uk_ua`, `en_us`, `ru_RU`...).
    pub fn from_code(code: &str) -> Lang {
        let code = code.trim().to_ascii_lowercase();
        match code.split(['_', '-']).next().unwrap_or("") {
            "uk" => Lang::Uk,
            "ru" | "be" => Lang::Ru,
            _ => Lang::En,
        }
    }

    /// The locale it stands for.
    pub fn code(self) -> &'static str {
        match self {
            Lang::Uk => "uk_ua",
            Lang::En => "en_us",
            Lang::Ru => "ru_ru",
        }
    }

    fn header(word: &str) -> Option<Lang> {
        match word.trim().to_ascii_lowercase().as_str() {
            "uk" | "ua" => Some(Lang::Uk),
            "en" => Some(Lang::En),
            "ru" => Some(Lang::Ru),
            _ => None,
        }
    }

    fn at(self) -> usize {
        self as usize
    }
}

type Row = [Option<&'static str>; 3];

pub struct Table {
    exact: HashMap<&'static str, Row>,
    /// Templates by the pieces of their key around each `{}`, the most specific first.
    templates: Vec<(Vec<&'static str>, Row)>,
    /// Lines the table could not use, for the tests.
    pub bad: Vec<String>,
}

impl Table {
    pub fn parse(tsv: &'static str, source: Lang) -> Table {
        let mut lines = tsv
            .lines()
            .map(|l| l.trim_end_matches('\r'))
            .filter(|l| !l.trim().is_empty() && !l.starts_with("# ") && *l != "#");
        let mut t = Table {
            exact: HashMap::new(),
            templates: Vec::new(),
            bad: Vec::new(),
        };
        let Some(header) = lines.next() else { return t };
        let cols: Vec<Option<Lang>> = header.split('\t').map(Lang::header).collect();
        if !cols.contains(&Some(source)) {
            t.bad
                .push(format!("the header has no column for {source:?}: {header}"));
            return t;
        }
        for line in lines {
            let mut row: Row = [None; 3];
            for (i, cell) in line.split('\t').enumerate() {
                if let Some(Some(lang)) = cols.get(i) {
                    if !cell.is_empty() {
                        row[lang.at()] = Some(cell);
                    }
                }
            }
            let Some(key) = row[source.at()] else {
                t.bad.push(format!("no {source:?} text: {line}"));
                continue;
            };
            let holes = key.matches("{}").count();
            if row
                .iter()
                .flatten()
                .any(|s| s.matches("{}").count() != holes)
            {
                t.bad
                    .push(format!("a translation has another number of {{}}: {line}"));
            }
            if key.contains("{}") {
                if key.split("{}").all(str::is_empty) {
                    t.bad.push(format!("a key of holes only: {line}"));
                    continue;
                }
                t.templates.push((key.split("{}").collect(), row));
            } else if t.exact.insert(key, row).is_some() {
                t.bad.push(format!("twice: {key}"));
            }
        }
        // The template with the most fixed text wins: "{} блоків за {}" before "{} за {}".
        t.templates.sort_by_key(|(pieces, _)| {
            std::cmp::Reverse(pieces.iter().map(|p| p.len()).sum::<usize>())
        });
        t
    }

    /// Phrases without a text in `lang` (they show in the source language).
    pub fn missing(&self, lang: Lang) -> Vec<&'static str> {
        let mut out: Vec<&'static str> = self
            .exact
            .values()
            .chain(self.templates.iter().map(|(_, r)| r))
            .filter(|r| r[lang.at()].is_none())
            .filter_map(|r| r.iter().flatten().next().copied())
            .collect();
        out.sort();
        out
    }

    pub fn len(&self) -> usize {
        self.exact.len() + self.templates.len()
    }
}

/// A mod's translator: its source language and table.
pub struct Tr {
    pub source: Lang,
    tsv: &'static [u8],
    table: OnceLock<Table>,
}

impl Tr {
    /// `tsv`: the table, from `i18n_table::TABLE.as_bytes()`.
    pub const fn new(source: Lang, tsv: &'static [u8]) -> Tr {
        Tr {
            source,
            tsv,
            table: OnceLock::new(),
        }
    }

    pub fn table(&self) -> &Table {
        self.table
            .get_or_init(|| Table::parse(std::str::from_utf8(self.tsv).unwrap_or(""), self.source))
    }

    /// `text` in `lang`.
    pub fn tr(&self, lang: Lang, text: &str) -> String {
        if lang == self.source || !has_letters(text) {
            return text.to_owned();
        }
        let mut out = String::with_capacity(text.len() + 8);
        let mut start = 0;
        for (i, c) in text.char_indices() {
            if matches!(c, '\n' | '¶' | '\t') {
                out.push_str(&self.one(lang, &text[start..i]));
                out.push(c);
                start = i + c.len_utf8();
            }
        }
        out.push_str(&self.one(lang, &text[start..]));
        out
    }

    /// `text` in the player's language.
    pub fn tr_for(&self, uuid: u128, text: &str) -> String {
        self.tr(lang_of(uuid), text)
    }

    /// One phrase: spaces and colour codes at its edges stay as they are.
    fn one(&self, lang: Lang, s: &str) -> String {
        let (lead, core, tail) = edges(s);
        if core.is_empty() || !has_letters(core) {
            return s.to_owned();
        }
        if let Some(t) = self.phrase(lang, core) {
            return format!("{lead}{t}{tail}");
        }
        // Pieces glued together, each with its own colour: "§6[Пов'язка №1] §a← ти".
        if core.contains('§') {
            let parts = coloured_parts(core);
            if parts.len() > 1 {
                let mut any = false;
                let mut out = String::with_capacity(s.len() + 8);
                out.push_str(lead);
                for part in parts {
                    let (l, c, t) = edges(part);
                    match (!c.is_empty() && has_letters(c))
                        .then(|| self.phrase(lang, c))
                        .flatten()
                    {
                        Some(done) => {
                            any = true;
                            out.push_str(l);
                            out.push_str(&done);
                            out.push_str(t);
                        }
                        None => out.push_str(part),
                    }
                }
                out.push_str(tail);
                if any {
                    return out;
                }
            }
        }
        s.to_owned()
    }

    fn phrase(&self, lang: Lang, s: &str) -> Option<String> {
        if let Some(t) = self.plain(lang, s) {
            return Some(t);
        }
        // The same phrase starting a sentence: "Далі" from "далі".
        let mut chars = s.chars();
        if let Some(first) = chars.next()
            && first.is_uppercase()
        {
            let lower: String = first.to_lowercase().chain(chars).collect();
            if let Some(t) = self.plain(lang, &lower) {
                return Some(capitalize(&t));
            }
        }
        None
    }

    /// An exact phrase or a template.
    fn plain(&self, lang: Lang, s: &str) -> Option<String> {
        let t = self.table();
        if let Some(row) = t.exact.get(s) {
            return row[lang.at()].map(str::to_owned);
        }
        for (pieces, row) in &t.templates {
            let Some(target) = row[lang.at()] else {
                continue;
            };
            let Some(caps) = fit(s, pieces) else { continue };
            let mut out = String::with_capacity(target.len() + s.len());
            let mut caps = caps.into_iter();
            for (i, piece) in target.split("{}").enumerate() {
                if i > 0 {
                    out.push_str(&self.capture(lang, caps.next().unwrap_or("")));
                }
                out.push_str(piece);
            }
            return Some(out);
        }
        None
    }

    /// What stood in a hole: a phrase is translated too, a number gets the target's decimal mark.
    fn capture(&self, lang: Lang, cap: &str) -> String {
        if !has_letters(cap) {
            return match (self.source, lang) {
                (Lang::Uk | Lang::Ru, Lang::En) => decimal(cap, ',', '.'),
                (Lang::En, Lang::Uk | Lang::Ru) => decimal(cap, '.', ','),
                _ => cap.to_owned(),
            };
        }
        self.one(lang, cap)
    }
}

/// Letters of any script: a text of numbers and signs needs no translation.
fn has_letters(s: &str) -> bool {
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '§' {
            chars.next();
        } else if c.is_alphabetic() {
            return true;
        }
    }
    false
}

/// Leading and trailing spaces and `§x` codes, and the phrase between them.
fn edges(s: &str) -> (&str, &str, &str) {
    let mut start = 0;
    loop {
        let rest = &s[start..];
        if let Some(r) = rest.strip_prefix('§') {
            start += '§'.len_utf8() + r.chars().next().map_or(0, char::len_utf8);
        } else if let Some(c) = rest.chars().next().filter(|c| c.is_whitespace()) {
            start += c.len_utf8();
        } else {
            break;
        }
    }
    let mut end = s.len();
    loop {
        let head = &s[start..end];
        let mut it = head.char_indices().rev();
        match (it.next(), it.next()) {
            (Some((_, c)), _) if c.is_whitespace() => end -= c.len_utf8(),
            (Some((_, c)), Some((j, '§'))) if !c.is_whitespace() => end = start + j,
            _ => break,
        }
    }
    (&s[..start], &s[start..end], &s[end..])
}

/// `core` cut before each colour code: "a §6b §ac" is "a ", "§6b ", "§ac".
fn coloured_parts(core: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut start = 0;
    for (i, c) in core.char_indices() {
        if c == '§' && i > start {
            parts.push(&core[start..i]);
            start = i;
        }
    }
    parts.push(&core[start..]);
    parts
}

/// "1,5" and "1.5": the decimal mark between two digits.
fn decimal(s: &str, from: char, to: char) -> String {
    let b = s.as_bytes();
    s.char_indices()
        .map(|(i, c)| {
            let between = c == from
                && i > 0
                && b[i - 1].is_ascii_digit()
                && b.get(i + 1).is_some_and(u8::is_ascii_digit);
            if between { to } else { c }
        })
        .collect()
}

/// The captures for the holes when `s` fits the pieces of a template, each non-empty.
fn fit<'a>(s: &'a str, pieces: &[&str]) -> Option<Vec<&'a str>> {
    let rest = s.strip_prefix(pieces.first()?)?;
    let mut caps = Vec::new();
    fit_rest(rest, &pieces[1..], &mut caps).then_some(caps)
}

fn fit_rest<'a>(s: &'a str, pieces: &[&str], caps: &mut Vec<&'a str>) -> bool {
    let Some((piece, more)) = pieces.split_first() else {
        return s.is_empty();
    };
    if more.is_empty() {
        return match s.strip_suffix(piece) {
            // A hole ending the key may stay empty: "{} оч.{}" fits "5 оч.".
            Some(cap) if !cap.is_empty() || piece.is_empty() => {
                caps.push(cap);
                true
            }
            _ => false,
        };
    }
    let mut from = 1;
    while from <= s.len() {
        if !s.is_char_boundary(from) {
            from += 1;
            continue;
        }
        let Some(at) = s[from..].find(piece).map(|a| a + from) else {
            return false;
        };
        caps.push(&s[..at]);
        if fit_rest(&s[at + piece.len()..], more, caps) {
            return true;
        }
        caps.pop();
        from = at + 1;
    }
    false
}

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map_or_else(String::new, |f| f.to_uppercase().chain(c).collect())
}

// ---------------------------------------------------------------------------------------------
// Each online player's language, as their client last said.

fn langs() -> &'static Mutex<HashMap<u128, Lang>> {
    static L: OnceLock<Mutex<HashMap<u128, Lang>>> = OnceLock::new();
    L.get_or_init(Default::default)
}

pub fn set_lang(uuid: u128, code: &str) -> Lang {
    let lang = Lang::from_code(code);
    langs()
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(uuid, lang);
    lang
}

pub fn forget(uuid: u128) {
    langs()
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .remove(&uuid);
}

/// Whether the client's language is known yet.
pub fn known(uuid: u128) -> bool {
    langs()
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .contains_key(&uuid)
}

/// True once every `ticks` calls: for a server tick to look up the players whose language is not
/// known yet (the mod was loaded after they joined).
pub fn due(ticks: u32) -> bool {
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    N.fetch_add(1, std::sync::atomic::Ordering::Relaxed) % ticks.max(1) == 0
}

/// Ukrainian until the client's language is known.
pub fn lang_of(uuid: u128) -> Lang {
    langs()
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(&uuid)
        .copied()
        .unwrap_or_default()
}

#[cfg(test)]
mod i18n_tests {
    use super::*;

    static UK: Tr = Tr::new(
        Lang::Uk,
        "uk\ten\tru\n# a note\nВидано: §6{}\tGiven: §6{}\tВыдано: §6{}\nІнвентар повний\tInventory is full\tИнвентарь полон\n{} блоків за {} с\t{} blocks in {} s\t{} блоков за {} с\nдалі\tnext\tдалее\nЛише укр\t\t\n"
            .as_bytes(),
    );
    static EN: Tr = Tr::new(
        Lang::En,
        "en\tuk\tru\nRadius: {}\tРадіус: {}\tРадиус: {}\nDone\tГотово\tГотово\n".as_bytes(),
    );

    #[test]
    fn locales() {
        assert_eq!(Lang::from_code("uk_ua"), Lang::Uk);
        assert_eq!(Lang::from_code("ru_RU"), Lang::Ru);
        assert_eq!(Lang::from_code("be_by"), Lang::Ru);
        assert_eq!(Lang::from_code("en_us"), Lang::En);
        assert_eq!(Lang::from_code("de_de"), Lang::En);
    }

    #[test]
    fn exact_codes_and_spaces() {
        assert_eq!(UK.tr(Lang::En, "§cІнвентар повний"), "§cInventory is full");
        assert_eq!(
            UK.tr(Lang::Ru, "  §l§cІнвентар повний§r "),
            "  §l§cИнвентарь полон§r "
        );
        assert_eq!(UK.tr(Lang::Uk, "§cІнвентар повний"), "§cІнвентар повний");
        assert_eq!(UK.tr(Lang::En, "Далі"), "Next");
        assert_eq!(UK.tr(Lang::En, "Лише укр"), "Лише укр");
        assert_eq!(UK.tr(Lang::En, "невідоме"), "невідоме");
        assert_eq!(UK.tr(Lang::En, "12 / 40"), "12 / 40");
    }

    #[test]
    fn templates() {
        assert_eq!(
            UK.tr(Lang::En, "§aВидано: §6Multibreak Pickaxe"),
            "§aGiven: §6Multibreak Pickaxe"
        );
        assert_eq!(
            UK.tr(Lang::En, "1200 блоків за 2,5 с"),
            "1200 blocks in 2.5 s"
        );
        assert_eq!(
            UK.tr(Lang::Ru, "1200 блоків за 2,5 с"),
            "1200 блоков за 2,5 с"
        );
        assert_eq!(EN.tr(Lang::Uk, "Radius: 2.5"), "Радіус: 2,5");
        assert_eq!(EN.tr(Lang::Uk, "Done\nRadius: 10"), "Готово\nРадіус: 10");
        // A hole at the end may be empty, glued coloured pieces are translated one by one.
        assert_eq!(UK.tr(Lang::En, "1 блоків за 2 с"), "1 blocks in 2 s");
        assert_eq!(
            UK.tr(Lang::En, "§6Інвентар повний §aдалі"),
            "§6Inventory is full §anext"
        );
        // A phrase in a hole is translated too.
        assert_eq!(UK.tr(Lang::En, "§aВидано: §6далі"), "§aGiven: §6next");
    }

    #[test]
    fn tables_are_clean() {
        assert!(UK.table().bad.is_empty(), "{:?}", UK.table().bad);
        assert_eq!(UK.table().missing(Lang::En), vec!["Лише укр"]);
        let bad = Table::parse("uk\ten\nА {}\tA\n", Lang::Uk);
        assert_eq!(bad.bad.len(), 1);
    }

    #[test]
    fn players() {
        assert_eq!(lang_of(7), Lang::Uk);
        assert!(!known(7));
        set_lang(7, "ru_ru");
        assert_eq!(lang_of(7), Lang::Ru);
        forget(7);
        assert_eq!(lang_of(7), Lang::Uk);
    }
}
