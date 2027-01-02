//! The formatting of a message (Discord's Markdown) and its spoilers: the
//! text becomes blocks (paragraphs, headings, list items, code) made of
//! segments with their style, tags already readable.
//!
//! The text comes from others: reading it takes a time proportional to its
//! length (a mark with no closing one is looked for once, nesting and the
//! length of names and addresses are bounded), and a link's name is used
//! only if it does not look like another site's address.

use std::ops::Range;

use crate::links;
use crate::text::{replace_tag, Ctx, Segment, SegmentKind};

/// Most spoilers counted in a message: beyond them `||` stays as text.
pub const MAX_SPOILERS: usize = 200;
/// Most styles one inside the other; beyond them marks stay as text.
const MAX_DEPTH: usize = 8;
/// Most levels of a list.
const MAX_LEVEL: usize = 10;
/// Longest tag (`<…>`) and longest name of a link, in bytes.
const MAX_TAG: usize = 80;
const MAX_NAME: usize = 512;
/// What `/shrug` writes: its backslash is not an escape.
const SHRUG: &str = "\\_(ツ)_/¯";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Style {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub code: bool,
}

/// Where a click on a segment goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextLink {
    pub url: String,
    /// The text is a name given to the link, not its address.
    pub named: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BlockKind {
    Text,
    /// Level 1 (the largest) to 3.
    Heading(u8),
    /// `-# small`
    Small,
    /// Level from 0, and its sign (`•` or a number).
    Item {
        level: usize,
        sign: String,
    },
    Code,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    pub kind: BlockKind,
    pub quote: bool,
    pub segments: Vec<Segment>,
}

/// Where the code is; `inner` without its marks and its language.
struct Code {
    outer: Range<usize>,
    inner: Range<usize>,
    block: bool,
}

struct Reader<'a> {
    s: &'a str,
    ctx: &'a Ctx<'a>,
    code: Vec<Code>,
    spoilers: Vec<Range<usize>>,
}

/// The text of a message, read.
pub fn blocks(s: &str, ctx: &Ctx) -> Vec<Block> {
    let code = find_code(s);
    let reader = Reader {
        s,
        ctx,
        spoilers: find_spoilers(s, &code),
        code,
    };
    reader.blocks()
}

/// How many spoilers a text has.
pub fn spoiler_count(s: &str) -> usize {
    find_spoilers(s, &find_code(s)).len()
}

/// The spoiler a link is written in, if any: its preview is hidden too.
pub fn link_spoiler(content: &str, link: &str) -> Option<usize> {
    if link.is_empty() {
        return None;
    }
    find_spoilers(content, &find_code(content))
        .into_iter()
        .position(|r| content[r].contains(link))
}

/// `` `code` `` and ` ```blocks``` `, in order.
fn find_code(s: &str) -> Vec<Code> {
    let b = s.as_bytes();
    let run = |at: usize| b[at..].iter().take_while(|c| **c == b'`').count();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'\\' => i += 2,
            b'`' => {
                let n = run(i);
                let start = i + n.min(3);
                let fence = (n >= 3)
                    .then(|| s[start..].find("```"))
                    .flatten()
                    .map(|len| start..start + len)
                    .filter(|r| !s[r.clone()].trim().is_empty());
                if let Some(r) = fence {
                    let end = r.end + 3;
                    out.push(Code {
                        outer: i..end,
                        inner: without_language(s, r),
                        block: true,
                    });
                    i = end;
                    continue;
                }
                // In the line: closed by as many marks as it is opened by.
                let mut j = i + n;
                let mut close = None;
                while j < b.len() {
                    if b[j] == b'`' {
                        let m = run(j);
                        if m == n {
                            close = Some(j);
                            break;
                        }
                        j += m;
                    } else {
                        j += 1;
                    }
                }
                if let Some(c) = close {
                    out.push(Code {
                        outer: i..c + n,
                        inner: i + n..c,
                        block: false,
                    });
                    i = c + n;
                } else {
                    i += n;
                }
            }
            _ => i += 1,
        }
    }
    out
}

/// A code block's text: the name of the language on the first line and the
/// empty lines around are left out.
fn without_language(s: &str, r: Range<usize>) -> Range<usize> {
    let text = &s[r.clone()];
    let mut start = r.start;
    if let Some((first, rest)) = text.split_once('\n') {
        let name = |c: char| c.is_ascii_alphanumeric() || "_+-.#".contains(c);
        if !rest.trim().is_empty() && first.trim_end().chars().all(name) {
            start += first.len() + 1;
        }
    }
    let text = &s[start..r.end];
    let start = start + (text.len() - text.trim_start_matches('\n').len());
    start..start + s[start..r.end].trim_end().len()
}

/// The spoilers (`||…||`), marks included. As Discord: a `||` with no closing
/// one stays as text, and `||||` is not a spoiler; code has none.
fn find_spoilers(s: &str, code: &[Code]) -> Vec<Range<usize>> {
    let b = s.as_bytes();
    let mut code = code.iter().peekable();
    let mut marks = Vec::new();
    let mut i = 0;
    while i < b.len() {
        while code.next_if(|c| c.outer.end <= i).is_some() {}
        if let Some(c) = code.peek().filter(|c| c.outer.start <= i) {
            i = c.outer.end;
        } else if b[i] == b'\\' {
            i += 2;
        } else if b[i..].starts_with(b"||") {
            marks.push(i);
            i += 2;
        } else {
            i += 1;
        }
    }
    let mut out = Vec::new();
    let mut k = 0;
    while k + 1 < marks.len() && out.len() < MAX_SPOILERS {
        if marks[k + 1] > marks[k] + 2 {
            out.push(marks[k]..marks[k + 1] + 2);
        }
        k += 2;
    }
    out
}

fn word_char(c: Option<char>) -> bool {
    c.is_some_and(|c| c.is_alphanumeric() || c == '_')
}

impl Reader<'_> {
    fn blocks(&self) -> Vec<Block> {
        let mut out = Vec::new();
        let mut quote = false;
        let mut at = 0;
        for c in self.code.iter().filter(|c| c.block) {
            let mut before = at..c.outer.start;
            // "> ```": the code is in the quote.
            let line = self.s[before.clone()].rfind('\n').map_or(at, |n| at + n + 1);
            let quoted = &self.s[line..before.end] == "> ";
            if quoted {
                before.end = line;
            }
            if self.s[before.clone()].ends_with('\n') {
                before.end -= 1;
            }
            self.lines(before, &mut quote, &mut out);
            let text = &self.s[c.inner.clone()];
            let text = if quoted {
                let text = text.strip_suffix("\n>").unwrap_or(text);
                text.replace("\n> ", "\n").trim_start_matches("> ").to_string()
            } else {
                text.to_string()
            };
            let style = Style {
                code: true,
                ..Style::default()
            };
            out.push(Block {
                kind: BlockKind::Code,
                quote: quote || quoted,
                segments: vec![self.segment(text, c.inner.start, style, None)],
            });
            at = c.outer.end;
            if self.s[at..].starts_with('\n') {
                at += 1;
            }
        }
        self.lines(at..self.s.len(), &mut quote, &mut out);
        out
    }

    /// Text without code blocks, line by line: the plain ones stay together
    /// (a style can go over more lines).
    fn lines(&self, range: Range<usize>, quote: &mut bool, out: &mut Vec<Block>) {
        if range.is_empty() {
            return;
        }
        let mut plain: Option<Range<usize>> = None;
        let mut numbers = [None; MAX_LEVEL + 1];
        let mut start = range.start;
        while start <= range.end {
            let end = self.s[start..range.end]
                .find('\n')
                .map_or(range.end, |n| start + n);
            let mut body = start..end;
            let mut this_line = false;
            let in_code = self
                .code
                .iter()
                .any(|c| !c.block && c.outer.start < start && start < c.outer.end);
            if !in_code && !*quote {
                if self.s[body.clone()].starts_with(">>> ") {
                    self.paragraph(&mut plain, *quote, out);
                    *quote = true;
                    body.start += 4;
                } else if self.s[body.clone()].starts_with("> ") {
                    this_line = true;
                    body.start += 2;
                }
            }
            let special = (!in_code)
                .then(|| line_kind(&self.s[body.clone()], &mut numbers))
                .flatten();
            if let Some((kind, skip)) = special {
                self.paragraph(&mut plain, *quote, out);
                let style = Style {
                    bold: matches!(kind, BlockKind::Heading(_)),
                    ..Style::default()
                };
                out.push(Block {
                    kind,
                    quote: *quote || this_line,
                    segments: self.inline(body.start + skip..body.end, style),
                });
            } else if this_line {
                self.paragraph(&mut plain, *quote, out);
                self.paragraph(&mut Some(body), true, out);
            } else {
                plain = Some(plain.map_or(body.start, |p| p.start)..body.end);
            }
            start = end + 1;
        }
        self.paragraph(&mut plain, *quote, out);
    }

    fn paragraph(&self, plain: &mut Option<Range<usize>>, quote: bool, out: &mut Vec<Block>) {
        if let Some(r) = plain.take() {
            out.push(Block {
                kind: BlockKind::Text,
                quote,
                segments: self.inline(r, Style::default()),
            });
        }
    }

    fn inline(&self, r: Range<usize>, style: Style) -> Vec<Segment> {
        let mut out = Vec::new();
        self.inline_into(r, style, None, 0, &mut out);
        out
    }

    fn inline_into(
        &self,
        r: Range<usize>,
        style: Style,
        link: Option<&TextLink>,
        depth: usize,
        out: &mut Vec<Segment>,
    ) {
        let (s, b) = (self.s, self.s.as_bytes());
        let mut plain = String::new();
        let mut from = r.start;
        // Marks with no closing one in this piece: not looked for again.
        let mut unclosed: Vec<&str> = Vec::new();
        let mut i = r.start;
        while i < r.end {
            let rest = &s[i..r.end];
            // What is here, and where it ends; plain text goes on.
            let mut found = Vec::new();
            let next = match b[i] {
                b'|' if self.is_mark(i) => Some(i + 2),
                b'`' => self.code_at(i).filter(|c| c.outer.end <= r.end).map(|c| {
                    let text = s[c.inner.clone()].to_string();
                    let style = Style { code: true, ..style };
                    found.push(self.segment(text, i, style, link));
                    c.outer.end
                }),
                b'<' => self.tag(rest, i, style, link).map(|(seg, len)| {
                    found.push(seg);
                    i + len
                }),
                b'[' if link.is_none() && depth < MAX_DEPTH => {
                    self.named_link(rest, i).map(|(name, target, len)| {
                        self.inline_into(name, style, Some(&target), depth + 1, &mut found);
                        i + len
                    })
                }
                b'h' if link.is_none() => self.address(rest, i).map(|(target, len)| {
                    found.push(self.segment(rest[..len].to_string(), i, style, Some(&target)));
                    i + len
                }),
                b'*' | b'_' | b'~' if depth < MAX_DEPTH => {
                    ["**", "__", "~~", "*", "_"].into_iter().find_map(|mark| {
                        if !rest.starts_with(mark) || unclosed.contains(&mark) {
                            return None;
                        }
                        let inner = i + mark.len();
                        let opens = match mark {
                            "*" => !s[inner..r.end].starts_with(char::is_whitespace),
                            "_" => !word_char(s[..i].chars().next_back()),
                            _ => true,
                        };
                        if !opens {
                            return None;
                        }
                        let Some(close) = self.closing(inner..r.end, mark) else {
                            unclosed.push(mark);
                            return None;
                        };
                        if s[inner..close].bytes().all(|c| mark.as_bytes()[0] == c) {
                            return None;
                        }
                        let mut style = style;
                        match mark {
                            "**" => style.bold = true,
                            "__" => style.underline = true,
                            "~~" => style.strike = true,
                            _ => style.italic = true,
                        }
                        self.inline_into(inner..close, style, link, depth + 1, &mut found);
                        Some(close + mark.len())
                    })
                }
                _ => None,
            };
            if let Some(next) = next {
                if !plain.is_empty() {
                    out.push(self.segment(std::mem::take(&mut plain), from, style, link));
                }
                out.append(&mut found);
                i = next;
                from = i;
                continue;
            }
            if b[i] == b'\\' {
                if rest.starts_with(SHRUG) && s[..i].ends_with('¯') {
                    plain.push_str(SHRUG);
                    i += SHRUG.len();
                    continue;
                }
                if rest.as_bytes().get(1).is_some_and(u8::is_ascii_punctuation) {
                    plain.push(char::from(b[i + 1]));
                    i += 2;
                    continue;
                }
            }
            let c = rest.chars().next().unwrap_or_default();
            plain.push(c);
            i += c.len_utf8();
        }
        if !plain.is_empty() {
            out.push(self.segment(plain, from, style, link));
        }
    }

    /// Where the style opened just before `r` closes.
    fn closing(&self, r: Range<usize>, mark: &str) -> Option<usize> {
        let b = &self.s.as_bytes()[..r.end];
        let m = mark.as_bytes();
        let mut j = r.start;
        while j < r.end {
            if b[j] == b'\\' {
                j += 2;
                continue;
            }
            if let Some(c) = (b[j] == b'`').then(|| self.code_at(j)).flatten() {
                j = c.outer.end;
                continue;
            }
            if b[j] != m[0] {
                j += 1;
                continue;
            }
            let doubled = b.get(j + 1) == Some(&m[0]);
            if m.len() == 1 && doubled {
                // A `**` inside `*…*` is another style.
                j += 2;
                continue;
            }
            let closes = b[j..].starts_with(m)
                && b.get(j + m.len()) != Some(&m[0])
                && j > r.start
                && match mark {
                    "*" => !b[j - 1].is_ascii_whitespace(),
                    "_" => !word_char(self.s[j + 1..].chars().next()),
                    _ => true,
                };
            if closes {
                return Some(j);
            }
            j += 1;
        }
        None
    }

    /// A tag (`<@id>`…) or an address without preview (`<https://…>`).
    fn tag(&self, rest: &str, at: usize, style: Style, link: Option<&TextLink>) -> Option<(Segment, usize)> {
        let end = rest
            .bytes()
            .take(links::MAX_LEN)
            .position(|c| c == b'>' || c == b'\n')
            .filter(|n| rest.as_bytes()[*n] == b'>')?;
        let inner = &rest[1..end];
        if end <= MAX_TAG {
            if let Some(mut seg) = replace_tag(inner, self.ctx) {
                seg.style = style;
                seg.spoiler = self.spoiler_at(at);
                return Some((seg, end + 1));
            }
        }
        let (target, len) = self.address(inner, at + 1)?;
        (link.is_none() && len == inner.len())
            .then(|| (self.segment(inner.to_string(), at, style, Some(&target)), end + 1))
    }

    /// An address written in the text, and how long it is.
    fn address(&self, rest: &str, at: usize) -> Option<(TextLink, usize)> {
        if !rest.starts_with("https://") && !rest.starts_with("http://") {
            return None;
        }
        let end = rest
            .char_indices()
            .find(|(n, c)| c.is_whitespace() || matches!(c, '<' | '>') || self.is_mark(at + n))
            .map_or(rest.len(), |(n, _)| n);
        let mut text = &rest[..end];
        // Punctuation after it is the sentence's, as a `)` it does not open.
        while let Some(c) = text.chars().next_back() {
            let extra =
                ".,:;\"']".contains(c) || (c == ')' && text.matches(')').count() > text.matches('(').count());
            if !extra {
                break;
            }
            text = &text[..text.len() - c.len_utf8()];
        }
        let url = links::checked(text)?.url;
        Some((TextLink { url, named: false }, text.len()))
    }

    /// `[name](https://…)`: the name, where it goes, how long it all is.
    fn named_link(&self, rest: &str, at: usize) -> Option<(Range<usize>, TextLink, usize)> {
        let b = rest.as_bytes();
        let mut open = 0;
        let mut i = 0;
        let close = loop {
            match b.get(i).filter(|_| i <= MAX_NAME)? {
                b'\\' => i += 1,
                b'[' => open += 1,
                b']' if open == 1 => break i,
                b']' => open -= 1,
                _ => {}
            }
            i += 1;
        };
        let target = rest[close + 1..].strip_prefix('(')?;
        let mut open = 1;
        let end = target.bytes().take(links::MAX_LEN).position(|c| {
            match c {
                b'(' => open += 1,
                b')' => open -= 1,
                _ => {}
            }
            open == 0 || c == b'\n'
        })?;
        if target.as_bytes()[end] != b')' {
            return None;
        }
        // `(<address> "title")`: the title is not used.
        let url = target[..end].split_whitespace().next()?;
        let url = url
            .strip_prefix('<')
            .and_then(|u| u.strip_suffix('>'))
            .unwrap_or(url);
        let link = links::checked(url)?;
        let name = &rest[1..close];
        let len = close + 2 + end + 1;
        let marked = (close..len).any(|n| self.is_mark(at + n));
        if name.trim().is_empty() || marked || links::names_another_site(name, &link.host) {
            return None;
        }
        let target = TextLink {
            url: link.url,
            named: true,
        };
        Some((at + 1..at + close, target, len))
    }

    fn segment(&self, text: String, at: usize, style: Style, link: Option<&TextLink>) -> Segment {
        Segment {
            style,
            link: link.cloned(),
            spoiler: self.spoiler_at(at),
            ..Segment::new(text, SegmentKind::Plain)
        }
    }

    fn code_at(&self, at: usize) -> Option<&Code> {
        let n = self.code.binary_search_by_key(&at, |c| c.outer.start).ok()?;
        self.code.get(n)
    }

    fn spoiler_at(&self, at: usize) -> Option<usize> {
        let n = self.spoilers.partition_point(|r| r.end <= at);
        self.spoilers.get(n).filter(|r| r.start <= at).map(|_| n)
    }

    /// `||` that opens or closes a spoiler.
    fn is_mark(&self, at: usize) -> bool {
        self.spoiler_at(at)
            .and_then(|n| self.spoilers.get(n))
            .is_some_and(|r| r.start == at || r.end == at + 2)
    }
}

/// What a line is from how it starts, and where its text begins; `None` for
/// a plain one. `numbers` are the last ones of the list, by level.
fn line_kind(line: &str, numbers: &mut [Option<u64>; MAX_LEVEL + 1]) -> Option<(BlockKind, usize)> {
    let text = |skip: usize| line.get(skip..).is_some_and(|t| !t.trim().is_empty());
    let marks = line.bytes().take_while(|c| *c == b'#').count();
    let indent = line.bytes().take_while(|c| *c == b' ').count();
    let rest = &line[indent..];
    let level = (indent / 2).min(MAX_LEVEL);
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    let (kind, skip, number) = if (1..=3).contains(&marks) && line[marks..].starts_with(' ') {
        (BlockKind::Heading(marks as u8), marks + 1, None)
    } else if line.starts_with("-# ") {
        (BlockKind::Small, 3, None)
    } else if rest.starts_with("- ") || rest.starts_with("* ") {
        let sign = if level == 0 { "•" } else { "◦" }.to_string();
        (BlockKind::Item { level, sign }, indent + 2, None)
    } else if (1..=9).contains(&digits) && rest[digits..].starts_with(". ") {
        // As Discord: the first number counts, the next ones follow it.
        let n = match numbers[level] {
            Some(last) => last + 1,
            None => rest[..digits].parse().ok()?,
        };
        let sign = format!("{n}.");
        (BlockKind::Item { level, sign }, indent + digits + 2, Some(n))
    } else {
        *numbers = [None; MAX_LEVEL + 1];
        return None;
    };
    if !text(skip) {
        return None;
    }
    let first = if matches!(kind, BlockKind::Item { .. }) {
        level
    } else {
        0
    };
    numbers[first..].fill(None);
    numbers[level] = number;
    Some((kind, skip))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::fmt::Write as _;

    fn read(s: &str) -> Vec<Block> {
        let (users, channels) = (HashMap::new(), HashMap::new());
        blocks(
            s,
            &Ctx {
                users: &users,
                channels: &channels,
                me: None,
                roles: &[],
                my_roles: &[],
                guild_id: None,
            },
        )
    }

    /// The blocks written back: styles as letters, `@` for links.
    fn seen(s: &str) -> String {
        let mut out = Vec::new();
        for b in read(s) {
            let mut line = String::new();
            if b.quote {
                line.push('|');
            }
            match &b.kind {
                BlockKind::Text => {}
                BlockKind::Heading(n) => drop(write!(line, "H{n} ")),
                BlockKind::Small => line.push_str("S "),
                BlockKind::Item { level, sign } => drop(write!(line, "{level}{sign} ")),
                BlockKind::Code => line.push_str("C "),
            }
            for seg in b.segments {
                let st = seg.style;
                let marks: String = [
                    (st.bold, 'b'),
                    (st.italic, 'i'),
                    (st.underline, 'u'),
                    (st.strike, 's'),
                    (st.code, 'c'),
                    (seg.link.is_some(), '@'),
                    (seg.spoiler.is_some(), '?'),
                ]
                .iter()
                .filter(|(on, _)| *on)
                .map(|(_, c)| *c)
                .collect();
                if marks.is_empty() {
                    line += &seg.text;
                } else {
                    let _ = write!(line, "{{{marks}:{}}}", seg.text);
                }
            }
            out.push(line);
        }
        out.join("\n")
    }

    #[test]
    fn styles() {
        assert_eq!(
            seen("a **b** *c* _d_ __e__ ~~f~~ `g`"),
            "a {b:b} {i:c} {i:d} {u:e} {s:f} {c:g}"
        );
        assert_eq!(seen("***x***"), "{bi:x}");
        assert_eq!(seen("**a *b***"), "{b:a }{bi:b}");
        assert_eq!(seen("*a **b***"), "{i:a }{bi:b}");
        assert_eq!(seen("**two\nlines**"), "{b:two\nlines}");
        assert_eq!(seen("`**a** ||b||`"), "{c:**a** ||b||}");
        assert_eq!(seen("``a ` b``"), "{c:a ` b}");
        // Left as written.
        for same in [
            "snake_case_name",
            "2 * 3 * 4",
            "**open",
            "****",
            "a ** b",
            "`open",
            "¯\\_(ツ)_/¯",
            "C:\\Users",
            "#hash",
            "-dash",
            "3.14",
            "# ",
            ">no",
        ] {
            assert_eq!(seen(same), same);
        }
        assert_eq!(seen("\\*a\\* \\`b\\`"), "*a* `b`");
    }

    #[test]
    fn lines() {
        assert_eq!(
            seen("# A\n## B\n### C\n#### D\n-# e"),
            "H1 {b:A}\nH2 {b:B}\nH3 {b:C}\n#### D\nS e"
        );
        assert_eq!(seen("x\n- a\n  - b\n* c\ny"), "x\n0• a\n1◦ b\n0• c\ny");
        assert_eq!(
            seen("1. a\n1. b\n  1. c\n7. d\n\n5. e"),
            "01. a\n02. b\n11. c\n03. d\n\n05. e"
        );
        assert_eq!(seen("> a\n> # b\nc"), "|a\n|H1 {b:b}\nc");
        assert_eq!(seen("z\n>>> a\nb\n- c"), "z\n|a\nb\n|0• c");
        assert_eq!(seen(""), "");
    }

    #[test]
    fn code_blocks() {
        assert_eq!(seen("a\n```rust\nlet x;\n```\nb"), "a\nC {c:let x;}\nb");
        assert_eq!(seen("```one line```"), "C {c:one line}");
        assert_eq!(seen("```\n\n  a\nb\n```"), "C {c:  a\nb}");
        assert_eq!(seen("> ```\n> a\n> b\n> ```"), "|C {c:a\nb}");
        assert_eq!(seen("``````"), "``````");
    }

    #[test]
    fn spoilers() {
        assert_eq!(seen("a ||b|| c"), "a {?:b} c");
        assert_eq!(seen("||x|| ||y||"), "{?:x} {?:y}");
        assert_eq!(read("||x|| ||y||")[0].segments[2].spoiler, Some(1));
        assert_eq!(seen("a ||b"), "a ||b");
        assert_eq!(seen("a |||| b"), "a |||| b");
        // Everything inside stays hidden, whatever it is made of.
        assert_eq!(
            seen("||a **b**\n- `c`\n# d\n```\ne\n```||f"),
            "{?:a }{b?:b}\n0• {c?:c}\nH1 {b?:d}\nC {c?:e}\nf"
        );
        assert_eq!(seen("**a ||b||**"), "{b:a }{b?:b}");
        let many = "||x||".repeat(MAX_SPOILERS + 10);
        assert_eq!(spoiler_count(&many), MAX_SPOILERS);
        assert_eq!(link_spoiler("a ||https://x.y/1|| b", "https://x.y/1"), Some(0));
        assert_eq!(link_spoiler("https://x.y/1 ||z||", "https://x.y/1"), None);
        assert_eq!(link_spoiler("||z||", ""), None);
    }

    #[test]
    fn links_in_the_text() {
        assert_eq!(
            seen("see https://a.example/b_c_d. (https://a.example/x_(y))"),
            "see {@:https://a.example/b_c_d}. ({@:https://a.example/x_(y)})"
        );
        assert_eq!(seen("<https://a.example/>"), "{@:https://a.example/}");
        assert_eq!(seen("||https://a.example||"), "{@?:https://a.example}");
        assert_eq!(seen("**https://a.example**"), "{b@:https://a.example}");
        assert_eq!(
            seen("[the **guide**](https://a.example/g \"t\")"),
            "{@:the }{b@:guide}"
        );
        let link = read("[g](<https://a.example/g>)")[0].segments[0].link.clone();
        assert_eq!(
            link,
            Some(TextLink {
                url: "https://a.example/g".into(),
                named: true
            })
        );
        // Never opened, or a name that passes for another site.
        assert_eq!(seen("http://192.168.1.1/x"), "http://192.168.1.1/x");
        assert_eq!(seen("[x](file:///etc/passwd)"), "[x](file:///etc/passwd)");
        assert_eq!(
            seen("[discord.com/gift](https://a.example/l)"),
            "[discord.com/gift]({@:https://a.example/l})"
        );
        assert_eq!(seen("[a] (b)"), "[a] (b)");
    }

    #[test]
    fn hostile_texts_are_read_quickly() {
        let started = std::time::Instant::now();
        for piece in [
            "*",
            "_",
            "**a",
            "*a ",
            "_a ",
            "~~",
            "||",
            "`",
            "``a`",
            "[",
            "[a](",
            "<",
            "<h",
            "\\",
            "> ",
            "- ",
            "https://a.b/",
            "***a",
            "[a](https://a.b)",
            "```",
            "è*",
            "||*`",
        ] {
            let _ = read(&piece.repeat(6000 / piece.len()));
        }
        assert!(started.elapsed().as_secs() < 5, "{:?}", started.elapsed());
    }

    /// No text is lost nor breaks on a letter of more bytes.
    #[test]
    fn odd_mixes_do_not_panic() {
        let parts = [
            "*",
            "**",
            "_",
            "__",
            "~~",
            "||",
            "`",
            "```",
            "\n",
            "> ",
            ">>> ",
            "- ",
            "1. ",
            "# ",
            "[",
            "](",
            ")",
            "<",
            ">",
            "\\",
            "è",
            "🦀",
            "https://a.example/",
            " ",
            "¯",
            "(ツ)_/¯",
        ];
        let mut n: u64 = 1;
        for _ in 0..20_000 {
            let mut s = String::new();
            for _ in 0..12 {
                n = n
                    .wrapping_mul(6_364_136_223_846_793_005)
                    .wrapping_add(1_442_695_040_888_963_407);
                s += parts[(n >> 33) as usize % parts.len()];
            }
            let _ = read(&s);
        }
    }
}
