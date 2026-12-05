//! The translation gate: every `@tr` string in `ui/**/*.slint` has a complete translation
//! in every `translations/<lang>/LC_MESSAGES/sorte-app.po`, no translation loses a
//! placeholder, and no catalogue keeps a string the UI no longer uses. Adding an `@tr`
//! string means adding its entry to every catalogue in the same commit; removing one means
//! deleting its entry.
//!
//! A string Slint finds no translation for shows in English, without any build warning.
//! The check looks strings up the way Slint bundles them at build time (i-slint-compiler
//! 1.19.1, translations.rs, `lower_translate_call`). This is an integration test of its
//! own because sorte-app is a binary crate, whose modules a test cannot import.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use rspolib::prelude::TranslatedEntry;
use rspolib::{POEntry, POFile};

/// A `@tr(...)` call: its context (empty when it has none), its string and its plural form.
#[derive(Clone, Debug, PartialEq, Eq)]
struct TrCall {
    context: String,
    msgid: String,
    plural: Option<String>,
    /// The source, relative to the crate (`ui/main.slint`), or `std-widgets`.
    file: String,
    /// The line of `@tr`, from 1; 0 for the std-widget strings, which have no line of ours.
    line: usize,
}

impl fmt::Display for TrCall {
    /// `ui/main.slint:12 "Ctx" => "{n} item" | "{n} items"`, as the call reads in the source.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.file)?;
        if self.line > 0 {
            write!(f, ":{}", self.line)?;
        }
        if !self.context.is_empty() {
            write!(f, " {:?} =>", self.context)?;
        }
        write!(f, " {:?}", self.msgid)?;
        if let Some(plural) = &self.plural {
            write!(f, " | {plural:?}")?;
        }
        Ok(())
    }
}

/// The strings that Slint's std widgets look up, with no context, in the app's catalogue:
/// the LineEdit and TextEdit context menus and AboutSlint's version line (i-slint-compiler
/// 1.19.1, widgets/common/lineedit-base.slint, textedit-base.slint and about-slint.slint).
/// Their entries stay even when no `@tr` of ours uses them, so the stale check skips them,
/// and each must be translated, or the widget shows it in English.
const STD_WIDGET_MSGIDS: [&str; 7] = ["Undo", "Redo", "Cut", "Copy", "Paste", "Select All", "Version {}"];

/// The std-widget strings as calls, reported as `std-widgets "<msgid>"`.
fn std_widget_calls() -> Vec<TrCall> {
    STD_WIDGET_MSGIDS
        .iter()
        .map(|msgid| TrCall {
            context: String::new(),
            msgid: msgid.to_string(),
            plural: None,
            file: "std-widgets".into(),
            line: 0,
        })
        .collect()
}

/// One `@tr` form per line, after a comment, a nested comment and a string that only look
/// like calls.
const FIXTURE: &str = r##"// @tr("in a line comment")
/* @tr("in a /* nested */ block") */
Text { text: "not @tr(\"in a string\")"; }
Text { text: @tr("Plain"); }
Text { text: @tr("Hello {}", name); }
Text { text: @tr("Menu" => "Open"); }
Text { text: @tr("{n} file" | "{n} files" % count); }
Text { text: @tr("Ctx" => "{0} of {n} item" | "{0} of {n} items" % total, done); }
Text { text: @tr("Say \"hi\" \\ \u{2014}"); }
"##;

/// A call inside a string's `\{...}`, next to braces and a string holding `\"}`, and a call
/// nested in another's arguments.
const NESTED: &str = r#"Text { text: "a \{ { b: "\"}" }.b + @tr("Inside") } c @tr(\"no\")"; }
Text { text: @tr("Outer {}", @tr("Argument")); }
"#;

#[test]
fn extractor_reads_contexts_plurals_arguments_and_escapes() {
    let calls = extract_tr_calls(FIXTURE, "fixture.slint");

    let found: Vec<_> = calls
        .iter()
        .map(|call| (call.context.as_str(), call.msgid.as_str(), call.plural.as_deref(), call.line))
        .collect();
    assert_eq!(
        found,
        [
            ("", "Plain", None, 4),
            ("", "Hello {}", None, 5),
            ("Menu", "Open", None, 6),
            ("", "{n} file", Some("{n} files"), 7),
            ("Ctx", "{0} of {n} item", Some("{0} of {n} items"), 8),
            ("", "Say \"hi\" \\ \u{2014}", None, 9),
        ]
    );
    assert!(calls.iter().all(|call| call.file == "fixture.slint"), "{calls:?}");

    let nested: Vec<_> =
        extract_tr_calls(NESTED, "nested.slint").into_iter().map(|call| (call.msgid, call.line)).collect();
    assert_eq!(nested, [("Inside".to_string(), 1), ("Outer {}".to_string(), 2), ("Argument".to_string(), 2)]);
}

/// A catalogue with one string of each kind: translated, fuzzy, empty with a context, a
/// plural missing a form, and one whose context differs from the call's.
const CHECKER_PO: &str = r#"msgid ""
msgstr ""
"Plural-Forms: nplurals=2; plural=(n != 1);\n"

msgid "Plain"
msgstr "Semplice"

#, fuzzy
msgid "Hello {}"
msgstr "Ciao {}"

msgctxt "Menu"
msgid "Open"
msgstr ""

msgid "{n} file"
msgid_plural "{n} files"
msgstr[0] "{n} file"
msgstr[1] ""

msgid "Close"
msgstr "Chiudi"
"#;

/// A header alone, declaring three plural forms.
const THREE_FORMS_PO: &str = r#"msgid ""
msgstr "Plural-Forms: nplurals=3; plural=(n == 1 ? 0 : n < 5 ? 1 : 2);\n"
"#;

#[test]
fn checker_reports_missing_fuzzy_wrong_context_and_stale() {
    let po = rspolib::pofile(CHECKER_PO).expect("the test catalogue parses");
    let call = |context: &str, msgid: &str, plural: Option<&str>| TrCall {
        context: context.into(),
        msgid: msgid.into(),
        plural: plural.map(Into::into),
        file: "fixture.slint".into(),
        line: 1,
    };
    let calls = [
        call("", "Plain", None),
        call("", "Hello {}", None),
        call("Menu", "Open", None),
        call("", "{n} file", Some("{n} files")),
        call("Menu", "Close", None),
        call("", "Missing", None),
    ];

    let missing: Vec<_> = missing_translations(&calls, &po).iter().map(|call| call.msgid.as_str()).collect();
    assert_eq!(missing, ["Hello {}", "Open", "{n} file", "Close", "Missing"]);
    let stale: Vec<_> = stale_entries(&calls, &po).iter().map(|entry| entry.msgid.as_str()).collect();
    assert_eq!(stale, ["Close"]);
    assert_eq!(nplurals(&po), 2);
    assert_eq!(nplurals(&rspolib::pofile(THREE_FORMS_PO).expect("the header parses")), 3);
    assert_eq!(
        placeholders("{0} of {n} {{x}} {}"),
        BTreeMap::from([("{0}".to_string(), 1), ("{n}".to_string(), 1), ("{}".to_string(), 1)])
    );
}

#[test]
fn every_tr_source_has_a_translation_in_every_catalogue() {
    let main = crate_dir().join("ui").join("main.slint");
    assert!(slint_sources().contains(&main), "{} is not among the sources", main.display());
    let mut calls = ui_calls();
    assert!(!calls.is_empty(), "no @tr call found under ui/");
    calls.extend(std_widget_calls());
    let catalogs = po_catalogs();
    let languages: Vec<_> = catalogs.iter().map(|(lang, _)| lang.as_str()).collect();
    assert_eq!(languages, ["it"]);

    let mut report = String::new();
    for (lang, po) in &catalogs {
        for call in missing_translations(&calls, po) {
            report += &format!("\n  {}: {call}", catalogue_path(lang));
        }
    }
    assert!(report.is_empty(), "strings without a translation, which the app shows in English:{report}");
}

#[test]
fn translations_keep_every_placeholder() {
    let mut report = String::new();
    for (lang, po) in &po_catalogs() {
        let forms = nplurals(po);
        for entry in po.entries.iter().filter(|entry| entry.translated()) {
            let at = format!("{}:{}", catalogue_path(lang), entry.linenum);
            if let Some(msgstr) = &entry.msgstr {
                let (want, got) = (placeholders(&entry.msgid), placeholders(msgstr));
                if got != want {
                    report += &format!("\n  {at}: {msgstr:?} has {got:?}, {:?} has {want:?}", entry.msgid);
                }
            }
            if let Some(msgid_plural) = &entry.msgid_plural {
                if entry.msgstr_plural.len() != forms {
                    report += &format!(
                        "\n  {at}: {:?} has {} plural forms, Plural-Forms says {forms}",
                        entry.msgid,
                        entry.msgstr_plural.len()
                    );
                }
                // `{n}` is the count, which a form may leave out ("one file") or add.
                let want = without_count(placeholders(msgid_plural));
                for (index, form) in entry.msgstr_plural.iter().enumerate() {
                    let got = without_count(placeholders(form));
                    if got != want {
                        report +=
                            &format!("\n  {at}: msgstr[{index}] {form:?} has {got:?}, {msgid_plural:?} has {want:?}");
                    }
                }
            }
        }
    }
    assert!(report.is_empty(), "translations that drop or add a placeholder (besides {{n}} in a plural):{report}");
}

#[test]
fn catalogues_list_no_string_the_ui_no_longer_uses() {
    let calls = ui_calls();
    let mut report = String::new();
    for (lang, po) in &po_catalogs() {
        for entry in stale_entries(&calls, po) {
            let context = entry.msgctxt.as_deref().filter(|context| !context.is_empty());
            let context = context.map(|context| format!(" {context:?} =>")).unwrap_or_default();
            report += &format!("\n  {}:{}{context} {:?}", catalogue_path(lang), entry.linenum, entry.msgid);
        }
    }
    assert!(report.is_empty(), "catalogue entries no @tr call uses (delete them):{report}");
}

// Sources and catalogues.

fn crate_dir() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

/// The .slint files under `ui/`, at any depth, sorted.
fn slint_sources() -> Vec<PathBuf> {
    fn collect(dir: &Path, sources: &mut Vec<PathBuf>) {
        for entry in fs::read_dir(dir).unwrap_or_else(|err| panic!("{}: {err}", dir.display())) {
            let path = entry.unwrap_or_else(|err| panic!("{}: {err}", dir.display())).path();
            if path.is_dir() {
                collect(&path, sources);
            } else if path.extension().is_some_and(|extension| extension == "slint") {
                sources.push(path);
            }
        }
    }
    let mut sources = Vec::new();
    collect(&crate_dir().join("ui"), &mut sources);
    sources.sort();
    sources
}

/// Every `@tr` call in the app's sources, file by file.
fn ui_calls() -> Vec<TrCall> {
    slint_sources()
        .iter()
        .flat_map(|path| {
            let source = fs::read_to_string(path).unwrap_or_else(|err| panic!("{}: {err}", path.display()));
            let relative = path.strip_prefix(crate_dir()).expect("the sources lie under the crate");
            // Forward slashes on every OS, so the messages read the same everywhere.
            let name = relative.iter().map(|part| part.to_string_lossy()).collect::<Vec<_>>().join("/");
            extract_tr_calls(&source, &name)
        })
        .collect()
}

/// A language's catalogue, relative to the crate.
fn catalogue_path(lang: &str) -> String {
    format!("translations/{lang}/LC_MESSAGES/sorte-app.po")
}

/// The catalogue of each language under `translations/`, sorted by language. A folder
/// without one is skipped, as Slint's loader skips it.
fn po_catalogs() -> Vec<(String, POFile)> {
    let dir = crate_dir().join("translations");
    let mut catalogs = Vec::new();
    for entry in fs::read_dir(&dir).unwrap_or_else(|err| panic!("{}: {err}", dir.display())) {
        let lang = entry.unwrap_or_else(|err| panic!("{}: {err}", dir.display())).file_name();
        let lang = lang.to_string_lossy().into_owned();
        let path = crate_dir().join(catalogue_path(&lang));
        if path.is_file() {
            let po = rspolib::pofile(path.as_path()).unwrap_or_else(|err| panic!("{}: {err}", path.display()));
            catalogs.push((lang, po));
        }
    }
    catalogs.sort_by(|(a, _), (b, _)| a.cmp(b));
    catalogs
}

// Extraction.

/// Every `@tr(...)` call in a .slint source, in source order. Comments (`/* */` nests, as
/// in Slint) and string literals are skipped, but the code in a string's `\{...}` is
/// scanned like any other. A call follows i-slint-compiler 1.19.1's grammar
/// (parser/expressions.rs, `parse_tr`): a string literal, an optional `=> literal` that
/// makes the first one the context, then an optional plural `| literal % count`; the
/// arguments are not read, though the calls nested in them are found.
fn extract_tr_calls(source: &str, file: &str) -> Vec<TrCall> {
    let mut scanner = Scanner { text: source, pos: 0, line: 1, file, calls: Vec::new() };
    scanner.code(false);
    scanner.calls
}

/// A cursor over a .slint source that collects the `@tr` calls it passes.
struct Scanner<'a> {
    text: &'a str,
    /// A byte offset, always on a char boundary.
    pos: usize,
    /// The line of `pos`, from 1.
    line: usize,
    file: &'a str,
    calls: Vec<TrCall>,
}

impl<'a> Scanner<'a> {
    fn rest(&self) -> &'a str {
        &self.text[self.pos..]
    }

    fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }

    fn bump(&mut self) {
        if let Some(c) = self.peek() {
            self.line += usize::from(c == '\n');
            self.pos += c.len_utf8();
        }
    }

    /// Consumes `token` if the source continues with it.
    fn eat(&mut self, token: &str) -> bool {
        let found = self.rest().starts_with(token);
        if found {
            token.chars().for_each(|_| self.bump());
        }
        found
    }

    /// The scanner is out of step with Slint: say where.
    fn fail(&self, line: usize, problem: &str) -> ! {
        panic!("{}:{line}: {problem}", self.file)
    }

    /// Scans code to the end of the source, or, `in_interpolation`, past the `}` that closes
    /// a string's `\{`.
    fn code(&mut self, in_interpolation: bool) {
        let line = self.line;
        let mut braces = 0_usize;
        while let Some(c) = self.peek() {
            match c {
                '/' if self.at_comment() => self.comment(),
                '"' => {
                    self.string();
                }
                '@' => self.at_keyword(),
                '{' => {
                    braces += 1;
                    self.bump();
                }
                '}' => {
                    self.bump();
                    if braces == 0 && in_interpolation {
                        return;
                    }
                    braces = braces.saturating_sub(1);
                }
                _ => self.bump(),
            }
        }
        if in_interpolation {
            self.fail(line, "a string's \\{ is never closed");
        }
    }

    fn at_comment(&self) -> bool {
        self.rest().starts_with("//") || self.rest().starts_with("/*")
    }

    /// Skips a `//` comment up to the line break, or a `/* */` one with the ones it nests.
    fn comment(&mut self) {
        let line = self.line;
        if self.eat("//") {
            while self.peek().is_some_and(|c| c != '\n' && c != '\r') {
                self.bump();
            }
            return;
        }
        self.eat("/*");
        let mut depth = 1;
        while depth > 0 {
            if self.eat("/*") {
                depth += 1;
            } else if self.eat("*/") {
                depth -= 1;
            } else if self.peek().is_some() {
                self.bump();
            } else {
                self.fail(line, "a /* comment is never closed");
            }
        }
    }

    /// Skips whitespace and comments, which Slint allows between any two tokens.
    fn trivia(&mut self) {
        loop {
            match self.peek() {
                Some(c) if c.is_whitespace() => self.bump(),
                Some('/') if self.at_comment() => self.comment(),
                _ => return,
            }
        }
    }

    /// Skips the string literal at the cursor, scanning the code in its `\{...}` like any
    /// other. Returns its text between the quotes, still escaped, or `None` if it has a `\{`.
    fn string(&mut self) -> Option<&'a str> {
        let line = self.line;
        self.bump();
        let start = self.pos;
        let mut plain = true;
        loop {
            match self.peek() {
                Some('"') => {
                    let raw = &self.text[start..self.pos];
                    self.bump();
                    return plain.then_some(raw);
                }
                Some('\\') => {
                    if self.eat("\\{") {
                        plain = false;
                        self.code(true);
                    } else {
                        // An escape: the char after the backslash never ends the string.
                        self.bump();
                        self.bump();
                    }
                }
                Some(_) => self.bump(),
                None => self.fail(line, "a string is never closed"),
            }
        }
    }

    /// At `@`: records the call if the keyword is `tr`, the line being the line of `@`.
    fn at_keyword(&mut self) {
        let line = self.line;
        self.bump();
        self.trivia();
        let start = self.pos;
        while self.peek().is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '-') {
            self.bump();
        }
        if &self.text[start..self.pos] != "tr" {
            return;
        }
        self.trivia();
        if !self.eat("(") {
            self.fail(line, "@tr without (");
        }
        let first = self.literal(line);
        self.trivia();
        let (context, msgid) = if self.eat("=>") { (first, self.literal(line)) } else { (String::new(), first) };
        self.trivia();
        let plural = if self.rest().starts_with('|') && !self.rest().starts_with("||") {
            self.bump();
            Some(self.literal(line))
        } else {
            None
        };
        self.calls.push(TrCall { context, msgid, plural, file: self.file.to_owned(), line });
    }

    /// Reads the plain string literal that a `@tr` call has next, decoded.
    fn literal(&mut self, line: usize) -> String {
        self.trivia();
        if self.peek() != Some('"') {
            self.fail(line, "@tr without a string literal where one belongs");
        }
        match self.string() {
            Some(raw) => self.unescape(raw, line),
            None => self.fail(line, "@tr with a \\{ in a string literal"),
        }
    }

    /// Decodes a literal's escapes as i-slint-compiler 1.19.1 does (literals.rs,
    /// `unescape_string`): `\"`, `\\`, `\n` and `\u{hex}`. Slint rejects any other.
    fn unescape(&self, raw: &str, line: usize) -> String {
        let mut text = String::with_capacity(raw.len());
        let mut chars = raw.chars();
        while let Some(c) = chars.next() {
            if c != '\\' {
                text.push(c);
                continue;
            }
            match chars.next() {
                Some('"') => text.push('"'),
                Some('\\') => text.push('\\'),
                Some('n') => text.push('\n'),
                Some('u') => {
                    let (hex, rest) = chars
                        .as_str()
                        .strip_prefix('{')
                        .and_then(|code| code.split_once('}'))
                        .unwrap_or_else(|| self.fail(line, "\\u without {hex}"));
                    let decoded = u32::from_str_radix(hex, 16)
                        .ok()
                        .and_then(char::from_u32)
                        .unwrap_or_else(|| self.fail(line, &format!("\\u{{{hex}}} is no char")));
                    text.push(decoded);
                    chars = rest.chars();
                }
                other => self.fail(line, &format!("unknown escape \\{}", other.map(String::from).unwrap_or_default())),
            }
        }
        text
    }
}

// Checks.

/// The calls whose string `po` does not translate, looked up as Slint bundles them: the
/// entry with the call's msgid and context ("" for none) must be `translated()` (neither
/// fuzzy nor obsolete, and no empty msgstr) and fit the call. A plain call needs a msgstr
/// (from a plural-only entry it shows in English); a plural one needs the same
/// msgid_plural and every plural form. Each string is looked up once, and every call to
/// it is reported, in call order.
fn missing_translations<'a>(calls: &'a [TrCall], po: &POFile) -> Vec<&'a TrCall> {
    let forms = nplurals(po);
    let mut translated = HashMap::new();
    calls
        .iter()
        .filter(|call| {
            !*translated.entry((&call.context, &call.msgid, &call.plural)).or_insert_with(|| {
                po.find_by_msgid_msgctxt(&call.msgid, &call.context).is_some_and(|entry| {
                    entry.translated()
                        && match &call.plural {
                            None => entry.msgstr.is_some(),
                            Some(plural) => {
                                entry.msgid_plural.as_ref() == Some(plural) && entry.msgstr_plural.len() == forms
                            }
                        }
                })
            })
        })
        .collect()
}

/// The entries of `po` that no call looks up, by msgid and context, except the std-widget
/// strings. Obsolete `#~` entries are kept history, not stale; rspolib keeps the header
/// out of `entries`.
fn stale_entries<'a>(calls: &[TrCall], po: &'a POFile) -> Vec<&'a POEntry> {
    let used: HashSet<_> = calls.iter().map(|call| (call.context.as_str(), call.msgid.as_str())).collect();
    po.entries
        .iter()
        .filter(|entry| {
            let context = entry.msgctxt.as_deref().unwrap_or_default();
            !entry.obsolete
                && !used.contains(&(context, entry.msgid.as_str()))
                && !(context.is_empty() && STD_WIDGET_MSGIDS.contains(&entry.msgid.as_str()))
        })
        .collect()
}

/// The placeholders that Slint's formatter fills in `s` (i-slint-core 1.19.1,
/// translations.rs, `formatter`), counted: `{}`, `{N}` and the plural count `{n}`, with
/// any spaces inside the braces dropped. `{{` and `}}` are escapes, and other text in
/// braces prints as written.
fn placeholders(s: &str) -> BTreeMap<String, usize> {
    let mut found = BTreeMap::new();
    let mut rest = s;
    while let Some(at) = rest.find(['{', '}']) {
        let tail = &rest[at..];
        if tail.starts_with("{{") || tail.starts_with("}}") {
            rest = &tail[2..];
        } else if let Some(after) = tail.strip_prefix('}') {
            rest = after;
        } else if let Some(end) = tail.find('}') {
            let inside = tail[1..end].trim();
            let placeholder = if end == 1 {
                Some("{}".to_string())
            } else if let Ok(index) = inside.parse::<usize>() {
                Some(format!("{{{index}}}"))
            } else {
                (inside == "n").then(|| "{n}".to_string())
            };
            if let Some(placeholder) = placeholder {
                *found.entry(placeholder).or_default() += 1;
            }
            rest = &tail[end + 1..];
        } else {
            break;
        }
    }
    found
}

/// `placeholders` without the plural count `{n}`.
fn without_count(mut placeholders: BTreeMap<String, usize>) -> BTreeMap<String, usize> {
    placeholders.remove("{n}");
    placeholders
}

/// The number of plural forms that `po`'s Plural-Forms header declares; 2, as in English,
/// without one.
fn nplurals(po: &POFile) -> usize {
    let Some(header) = po.metadata.get("Plural-Forms") else { return 2 };
    let nplurals = header.split(';').find_map(|part| {
        let (key, value) = part.split_once('=')?;
        (key.trim() == "nplurals").then(|| value.trim())
    });
    nplurals.map_or(2, |value| value.parse().unwrap_or_else(|_| panic!("Plural-Forms {header:?}: bad nplurals")))
}
