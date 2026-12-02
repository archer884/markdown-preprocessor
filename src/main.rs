use std::{
    fs,
    io::{self, Read, Write},
    ops::Range,
    process,
};

use clap::Parser;
use pulldown_cmark::{Event, LinkType, Options, Tag};
use regex::{Captures, Regex};

/// Strip comments, replace -- with mdash and number ranges with ndash, and pull !/? inside
/// adjacent italic runs
#[derive(Debug, Parser)]
#[command(author, about)]
struct Opts {
    /// read from path instead of stdin
    path: Option<String>,
}

fn main() {
    if let Err(e) = run(Opts::parse()) {
        eprintln!("{e}");
        process::exit(1);
    }
}

fn run(opts: Opts) -> io::Result<()> {
    let content = load_content(&opts)?;
    let content = strip_and_replace(&content);

    io::stdout().lock().write_all(content.as_bytes())?;

    Ok(())
}

fn load_content(opts: &Opts) -> io::Result<String> {
    if let Some(path) = opts.path.as_deref() {
        return fs::read_to_string(path);
    }

    let mut content = String::new();
    io::stdin().lock().read_to_string(&mut content)?;
    Ok(content)
}

fn strip_and_replace(s: &str) -> String {
    let comment = Regex::new(r"(?s)<!--.+?-->").unwrap();
    let emph_star = Regex::new(r"\*([^*]+)\*([!?])").unwrap();
    let content = comment.replace_all(s, "");
    let content = emph_star.replace_all(&content, "*${1}${2}*");
    replace_dashes(&content)
}

fn replace_dashes(s: &str) -> String {
    let candidate = Regex::new(r"\w+://\S+|-{2,}|\w+(?:-\w+)+").unwrap();
    let mut content = String::with_capacity(s.len());
    let mut end = 0;

    for range in prose_ranges(s) {
        content.push_str(&s[end..range.start]);
        content.push_str(
            &candidate.replace_all(&s[range.clone()], |c: &Captures| replace_dash(&c[0])),
        );
        end = range.end;
    }

    content.push_str(&s[end..]);
    content
}

fn replace_dash(s: &str) -> String {
    if s == "--" {
        return String::from("—");
    }

    match s.split_once('-') {
        Some((a, b)) if is_number(a) && is_number(b) && !is_phone_number(a, b) => {
            format!("{a}–{b}")
        }
        _ => s.to_string(),
    }
}

fn is_number(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

fn is_phone_number(a: &str, b: &str) -> bool {
    a.len() == 3 && b.len() == 4
}

fn prose_ranges(s: &str) -> Vec<Range<usize>> {
    let options = Options::ENABLE_TABLES
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_DEFINITION_LIST
        | Options::ENABLE_HEADING_ATTRIBUTES
        | Options::ENABLE_YAML_STYLE_METADATA_BLOCKS;
    let mut ranges = Vec::new();
    let mut skip_until = 0;

    for (event, range) in pulldown_cmark::Parser::new_ext(s, options).into_offset_iter() {
        match event {
            Event::Start(Tag::HtmlBlock) => ranges.extend(html_prose_ranges(s, range)),
            Event::Start(tag) if is_verbatim(&tag) => skip_until = skip_until.max(range.end),
            Event::Text(_) if range.start >= skip_until => ranges.push(range),
            _ => {}
        }
    }

    ranges
}

fn is_verbatim(tag: &Tag) -> bool {
    match tag {
        Tag::CodeBlock(_) | Tag::MetadataBlock(_) => true,
        Tag::Link { link_type, .. } | Tag::Image { link_type, .. } => matches!(
            link_type,
            LinkType::Autolink | LinkType::Email | LinkType::Shortcut | LinkType::Collapsed
        ),
        _ => false,
    }
}

fn html_prose_ranges(s: &str, range: Range<usize>) -> Vec<Range<usize>> {
    let verbatim = Regex::new(r"(?i)^\s*<(?:pre|script|style|textarea)\b").unwrap();
    let tag = Regex::new(r"</?[A-Za-z][^>]*>").unwrap();
    let html = &s[range.clone()];
    let mut ranges = Vec::new();

    if verbatim.is_match(html) {
        return ranges;
    }

    let mut start = range.start;
    for m in tag.find_iter(html) {
        ranges.push(start..range.start + m.start());
        start = range.start + m.end();
    }

    ranges.push(start..range.end);
    ranges
}

#[cfg(test)]
mod test {
    #[test]
    fn strip_and_replace_works() {
        let sample = include_str!("../resource/sample.md");
        let expected = include_str!("../resource/clean-sample.md");
        let actual = super::strip_and_replace(sample);
        assert_eq!(actual, expected);
    }

    #[test]
    fn moves_tall_punctuation_into_italics() {
        assert_eq!(super::strip_and_replace("Sit *down*!"), "Sit *down!*");
        assert_eq!(super::strip_and_replace("*What*?"), "*What?*");
    }

    #[test]
    fn leaves_low_punctuation_and_bold_alone() {
        assert_eq!(
            super::strip_and_replace("He sat *down*, shrugged."),
            "He sat *down*, shrugged."
        );
        assert_eq!(
            super::strip_and_replace("It went **boom**!"),
            "It went **boom**!"
        );
    }

    #[test]
    fn replaces_number_ranges() {
        for (sample, expected) in [
            ("1998-2002", "1998–2002"),
            ("(1998-99)", "(1998–99)"),
            ("See pages 10-15.", "See pages 10–15."),
            ("*1998-2002*", "*1998–2002*"),
            ("A 3-2 win--barely.", "A 3–2 win—barely."),
            ("1998-2002--or so", "1998–2002—or so"),
        ] {
            assert_eq!(super::strip_and_replace(sample), expected);
        }
    }

    #[test]
    fn leaves_other_hyphens_alone() {
        for sample in [
            "555-1234",
            "1-800-555-1234",
            "1-800-FLOWERS",
            "2026-12-02",
            "2026-12-02T10:30",
            "9-1-1",
            "978-0-306-40615-7",
            "An F-16 and an AK-47.",
            "A 10-year-old, twenty-six.",
            r"1998\-2002",
        ] {
            assert_eq!(super::strip_and_replace(sample), sample);
        }
    }

    #[test]
    fn leaves_markup_alone() {
        for sample in [
            "---\ntitle: a--b\ndate: 1998-2002\n---\n\nText.\n",
            "One.\n\n---\n\nTwo.\n",
            "|a|b|\n|--|---|\n|c|d|\n",
            "`a--b 1-2`",
            "```\na--b 1-2\n```\n",
            "![x](img/1998-2002.png)",
            "[x](http://x.com/a--b/1998-2002)",
            "<http://x.com/1998-2002>",
            "Go to http://x.com/a--b/1998-2002 now.",
            "[a--b]\n\n[a--b]: http://x.com\n",
            "<a href=\"a--b\">x</a>",
            "<style>\na { --b: 1-2 }\n</style>\n",
            "a---b",
        ] {
            assert_eq!(super::strip_and_replace(sample), sample);
        }
    }

    #[test]
    fn replaces_dashes_around_html() {
        assert_eq!(
            super::strip_and_replace("a--b\n\n<br>\nc--d 1-2\n\ne--f\n"),
            "a—b\n\n<br>\nc—d 1–2\n\ne—f\n"
        );
        assert_eq!(
            super::strip_and_replace("<div class=\"a--b\">\nc--d\n</div>\n"),
            "<div class=\"a--b\">\nc—d\n</div>\n"
        );
    }
}
