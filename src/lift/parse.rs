use std::collections::HashSet;

use ikigai_core::Result;

use super::graph::{escape, Graph};
use super::{invalid, MAX_DEPTH, MAX_SOURCE_LINES};
use crate::todo::{keyword_line, tag_group};

mod inline;

#[derive(Clone, Copy)]
struct Line<'a> {
    text: &'a str,
    number: usize,
    byte: usize,
    start: usize,
    end: usize,
    after: usize,
}

fn lines(source: &str) -> impl Iterator<Item = Line<'_>> {
    let (mut byte, mut start) = (0, 0);
    std::iter::from_fn(move || {
        let rest = &source[byte..];
        if rest.is_empty() {
            return None;
        }
        let content = rest.find(['\n', '\r']).unwrap_or(rest.len());
        let newline = &rest[content..];
        let width = if newline.starts_with("\r\n") {
            2
        } else {
            usize::from(!newline.is_empty())
        };
        let after = byte + content + width;
        let end = start + rest[..content].chars().count() + width;
        let text = &rest[..content];
        // Strip the mark from syntax, while keeping coordinates in the source.
        let syntax = if byte == 0 {
            text.strip_prefix('\u{feff}').unwrap_or(text)
        } else {
            text
        };
        let skipped = text.len() - syntax.len();
        let line = Line {
            text: syntax,
            number: 0,
            byte: byte + skipped,
            start: start + usize::from(skipped > 0),
            end,
            after,
        };
        (byte, start) = (after, end);
        Some(line)
    })
    .enumerate()
    .map(|(i, line)| Line {
        number: i + 1,
        ..line
    })
}

type Heading<'a> = (usize, Option<&'a str>);

fn headline(text: &str) -> Option<Heading<'_>> {
    let rest = text.trim_start_matches('*');
    let level = text.len() - rest.len();
    if level == 0 {
        return None;
    }
    if let Some(title) = rest.strip_prefix(' ') {
        Some((level, Some(title)))
    } else if !rest.is_empty() && rest.starts_with(char::is_whitespace) {
        // An apparent heading without the required space is not silently lost.
        // A word like *emphasis*, however, is ordinary body text.
        Some((level, None))
    } else {
        None
    }
}

#[derive(Clone, Copy)]
struct Item<'a> {
    indent: usize,
    body: &'a str,
    number: Option<&'a str>,
}

fn indentation(line: &str) -> usize {
    line.bytes()
        .take_while(|&b| b == b' ' || b == b'\t')
        .fold(0, |col, b| {
            if b == b'\t' {
                col + (8 - col % 8)
            } else {
                col + 1
            }
        })
}

fn list_item(line: &str) -> Option<Item<'_>> {
    let text = line.trim_start_matches([' ', '\t']);
    let indent = indentation(line);
    let (marker, body) = text.split_once([' ', '\t'])?;
    let number = match marker {
        "-" | "+" => None,
        "*" if indent > 0 => None,
        _ => {
            let value = marker.strip_suffix(['.', ')'])?;
            if value.is_empty() || !value.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            Some(value)
        }
    };
    Some(Item {
        indent,
        body: body.trim_start(),
        number,
    })
}

fn directive<'a>(line: &'a str, prefix: &str) -> Option<&'a str> {
    let head = line.get(..prefix.len())?;
    if !head.eq_ignore_ascii_case(prefix) {
        return None;
    }
    let name = line[prefix.len()..].split_whitespace().next()?;
    (!name.is_empty()).then_some(name)
}

#[derive(Clone, Copy)]
enum Kind<'a> {
    Heading(Heading<'a>),
    Begin(&'a str),
    Opaque,
    End,
    Blank,
    Item(Item<'a>),
    Comment,
    Text,
}

fn lex(source: &str) -> impl Iterator<Item = (Line<'_>, Kind<'_>)> {
    let mut block: Option<&str> = None;
    lines(source).map(move |line| {
        let trimmed = line.text.trim();
        let kind = if let Some(h) = headline(line.text) {
            // As in the TODO parser, a headline ends an unterminated block.
            block = None;
            Kind::Heading(h)
        } else if let Some(name) = block {
            if directive(trimmed, "#+END_").is_some_and(|end| end.eq_ignore_ascii_case(name)) {
                block = None;
                Kind::End
            } else {
                Kind::Opaque
            }
        } else if let Some(name) = directive(trimmed, "#+BEGIN_") {
            block = Some(name);
            Kind::Begin(name)
        } else if trimmed.is_empty() {
            Kind::Blank
        } else if line
            .text
            .trim_start()
            .strip_prefix('#')
            .is_some_and(|rest| rest.is_empty() || rest.starts_with([' ', '\t']))
        {
            Kind::Comment
        } else if let Some(item) = list_item(line.text) {
            Kind::Item(item)
        } else {
            Kind::Text
        };
        (line, kind)
    })
}

/// No syntax tree, graph, or recursive descent before this pass. A large star
/// count is a large level even if the file skips all the intermediate levels.
/// Likewise count successively indented item markers, not indentation columns.
fn preflight(source: &str) -> Result<()> {
    let mut indents = Vec::new();
    let mut level = 0;
    let mut blank = false;
    for (line, kind) in lex(source) {
        if line.number > MAX_SOURCE_LINES {
            return Err(invalid(
                "src",
                format!("Org source exceeds {MAX_SOURCE_LINES} lines"),
            ));
        }
        match kind {
            Kind::Heading((n, _)) => {
                level = n;
                indents.clear();
            }
            Kind::Item(item) => {
                while indents.last().is_some_and(|&i| i >= item.indent) {
                    indents.pop();
                }
                indents.push(item.indent);
            }
            Kind::Blank if blank => indents.clear(),
            Kind::Text | Kind::Comment | Kind::Begin(_) => {
                while indents.last().is_some_and(|&i| i >= indentation(line.text)) {
                    indents.pop();
                }
            }
            _ => {}
        }
        blank = matches!(kind, Kind::Blank);
        if level + indents.len() > MAX_DEPTH {
            return Err(invalid(
                "src",
                format!(
                    "Org nesting depth exceeds {MAX_DEPTH} at line {}",
                    line.number
                ),
            ));
        }
    }
    Ok(())
}

fn keyword(line: &str) -> Option<(&str, &str)> {
    let (key, value) = line.trim_start().strip_prefix("#+")?.split_once(':')?;
    (!key.is_empty() && !key.chars().any(char::is_whitespace)).then_some((key, value.trim()))
}

fn property(line: &str) -> Option<(&str, &str)> {
    let (key, value) = line.trim().strip_prefix(':')?.split_once(':')?;
    (!key.is_empty()
        && !key.chars().any(char::is_whitespace)
        && (value.is_empty() || value.starts_with(char::is_whitespace)))
    .then_some((key, value.trim()))
}

fn drawer_end(rows: &[(Line<'_>, Kind<'_>)], at: usize) -> Option<usize> {
    let (start, Kind::Text) = rows.get(at)? else {
        return None;
    };
    if !start.text.trim().eq_ignore_ascii_case(":PROPERTIES:") {
        return None;
    }
    for (i, (line, kind)) in rows.iter().enumerate().skip(at + 1) {
        if !matches!(kind, Kind::Text) || property(line.text).is_none() {
            break;
        }
        let text = line.text.trim();
        if text.eq_ignore_ascii_case(":END:") {
            return Some(i);
        }
        if text.eq_ignore_ascii_case(":PROPERTIES:") {
            break;
        }
    }
    None
}

fn priority(text: &str) -> (Option<&str>, &str) {
    let Some((cookie, rest)) = text.strip_prefix("[#").and_then(|s| s.split_once(']')) else {
        return (None, text);
    };
    let letter = matches!(cookie.as_bytes(), [b'A'..=b'Z']);
    let number =
        cookie.bytes().all(|b| b.is_ascii_digit()) && cookie.parse::<u8>().is_ok_and(|n| n <= 64);
    if !(letter || number) || !(rest.is_empty() || rest.starts_with(char::is_whitespace)) {
        (None, text)
    } else {
        (Some(cookie), rest.trim_start())
    }
}

struct HeadText<'a> {
    state: Option<&'a str>,
    priority: Option<&'a str>,
    title: &'a str,
    tags: Vec<&'a str>,
}

fn head_text<'a>(text: &'a str, states: &HashSet<&str>) -> HeadText<'a> {
    let text = text.trim();
    let (first, rest) = text.split_once(char::is_whitespace).unwrap_or((text, ""));
    let (state, text) = if states.contains(first) {
        (Some(first), rest.trim_start())
    } else {
        (None, text)
    };
    let (priority, text) = priority(text);
    let (before, last) = text.rsplit_once(char::is_whitespace).unwrap_or(("", text));
    let (title, tags) = match tag_group(last) {
        Some(tags) => (before.trim_end(), tags),
        None => (text, Vec::new()),
    };
    HeadText {
        state,
        priority,
        title,
        tags,
    }
}

struct Frame {
    iri: String,
    path: String,
    next: usize,
}

impl Frame {
    fn new(iri: String, path: String) -> Self {
        Self { iri, path, next: 0 }
    }

    fn child(&mut self) -> String {
        self.next += 1;
        format!("{}/{}", self.path, self.next)
    }
}

struct Section<'a> {
    level: usize,
    block: Frame,
    tags: Vec<&'a str>,
}

struct ListFrame<'a> {
    indent: usize,
    block: Frame,
    first: Line<'a>,
    last: Line<'a>,
}

fn span(graph: &mut Graph<'_>, iri: &str, first: Line<'_>, last: Line<'_>) -> Result<()> {
    graph.integer(iri, "line", first.number)?;
    graph.integer(iri, "endLine", last.number)?;
    graph.integer(iri, "startChar", first.start)?;
    graph.integer(iri, "endChar", last.end)
}

fn block(
    graph: &mut Graph<'_>,
    path: &str,
    class: &str,
    parent: &str,
    section: Option<&str>,
) -> Result<String> {
    let iri = graph.node(path, class)?;
    graph.reference(&iri, "parent", parent)?;
    if let Some(section) = section {
        graph.reference(&iri, "section", section)?;
    }
    graph.block_order(&iri)?;
    Ok(iri)
}

fn close_list(graph: &mut Graph<'_>, lists: &mut Vec<ListFrame<'_>>) -> Result<()> {
    let item = lists.pop().expect("there is a list to close");
    if let Some(parent) = lists.last_mut() {
        parent.last = item.last;
    }
    span(graph, &item.block.iri, item.first, item.last)
}

fn drawer(
    graph: &mut Graph<'_>,
    path: &str,
    parent: &str,
    section: Option<&str>,
    rows: &[(Line<'_>, Kind<'_>)],
) -> Result<()> {
    let iri = block(graph, path, "PropertyDrawer", parent, section)?;
    span(
        graph,
        &iri,
        rows[0].0,
        rows.last().expect("drawer has an end").0,
    )?;
    graph.reference(parent, "drawer", &iri)?;
    for (i, (line, _)) in rows[1..rows.len() - 1].iter().enumerate() {
        let (key, value) = property(line.text).expect("drawer was recognized");
        let field = graph.node(&format!("{path}/property/{}", i + 1), "Property")?;
        graph.reference(&iri, "property", &field)?;
        graph.reference(&field, "parent", &iri)?;
        graph.text(&field, "key", key)?;
        graph.text(&field, "value", value)?;
        graph.integer(&field, "order", i + 1)?;
    }
    Ok(())
}

fn explicit_id<'a>(rows: &[(Line<'a>, Kind<'a>)]) -> Option<(&'static str, &'a str)> {
    let mut custom = None;
    for (line, _) in rows {
        if let Some((key, value)) = property(line.text).filter(|(_, value)| !value.is_empty()) {
            if key.eq_ignore_ascii_case("ID") {
                return Some(("id", value));
            } else if key.eq_ignore_ascii_case("CUSTOM_ID") && custom.is_none() {
                custom = Some(("custom-id", value));
            }
        }
    }
    custom
}

fn is_paragraph(line: Line<'_>, kind: Kind<'_>) -> bool {
    matches!(kind, Kind::Text)
        && keyword(line.text).is_none()
        && !line.text.trim().eq_ignore_ascii_case(":PROPERTIES:")
}

pub(super) fn lift(source: &str, document: &str, media: &str, has_source: bool) -> Result<Vec<u8>> {
    preflight(source)?;
    let rows: Vec<_> = lex(source).collect();
    let mut states = HashSet::new();
    let mut file_tags = Vec::new();
    for (line, kind) in &rows {
        if !matches!(kind, Kind::Text) {
            continue;
        }
        if let Some(words) = keyword_line(line.text) {
            states.extend(words.split_whitespace().filter_map(|w| {
                let state = w.split('(').next().unwrap_or(w);
                (!state.is_empty() && state != "|").then_some(state)
            }));
        }
        if let Some((key, value)) = keyword(line.text) {
            if key.eq_ignore_ascii_case("FILETAGS") {
                file_tags.extend(tag_group(value).unwrap_or_default());
            }
        }
    }
    let mut seen_file_tags = HashSet::new();
    file_tags.retain(|tag| seen_file_tags.insert(*tag));
    if states.is_empty() {
        states.extend(["TODO", "DONE"]);
    }

    let mut graph = Graph::new(document, media);
    graph.class(document, "Document")?;
    if has_source {
        graph.reference(document, "source", document)?;
        graph.text(document, "path", document)?;
    }
    graph.integer(document, "lineCount", rows.len())?;

    let mut root = Frame::new(document.to_owned(), "p".to_owned());
    let mut sections: Vec<Section<'_>> = Vec::new();
    let mut lists: Vec<ListFrame<'_>> = Vec::new();
    let mut ids = HashSet::new();
    let mut at = 0;
    while let Some(&(line, kind)) = rows.get(at) {
        if let Kind::Heading((level, title)) = kind {
            while !lists.is_empty() {
                close_list(&mut graph, &mut lists)?;
            }
            while sections.last().is_some_and(|s| s.level >= level) {
                sections.pop();
            }
            let parent = sections
                .last_mut()
                .map(|s| &mut s.block)
                .unwrap_or(&mut root);
            let position = parent.child();
            let mut after_planning = at + 1;
            while rows.get(after_planning).is_some_and(|(line, kind)| {
                matches!(kind, Kind::Text) && inline::is_planning(line.text)
            }) {
                after_planning += 1;
            }
            let end_drawer = drawer_end(&rows, after_planning);
            let mut duplicate_id = false;
            let path = match end_drawer
                .filter(|_| title.is_some())
                .and_then(|end| explicit_id(&rows[after_planning + 1..end]))
            {
                Some((scheme, value)) if ids.insert((scheme, value)) => {
                    format!("{scheme}/{}", escape(value))
                }
                Some(_) => {
                    duplicate_id = true;
                    position.clone()
                }
                None => position.clone(),
            };
            let section = (parent.iri != document).then_some(parent.iri.as_str());
            let iri = block(&mut graph, &path, "Heading", &parent.iri, section)?;
            graph.integer(&iri, "level", level)?;
            span(&mut graph, &iri, line, line)?;
            if duplicate_id {
                graph.text(
                    &iri,
                    "addressError",
                    "The heading repeats an ID or CUSTOM_ID. Its position is used instead.",
                )?;
            }
            let Some(title) = title else {
                graph.text(
                    &iri,
                    "headingError",
                    "Expected a space after the heading stars.",
                )?;
                graph.text(&iri, "raw", line.text)?;
                sections.push(Section {
                    level,
                    block: Frame::new(iri, position),
                    tags: Vec::new(),
                });
                at += 1;
                continue;
            };
            let head = head_text(title, &states);
            if let Some(state) = head.state {
                graph.text(&iri, "todoState", state)?;
            }
            if let Some(priority) = head.priority {
                graph.text(&iri, "priority", priority)?;
            }
            inline::content(&mut graph, &iri, &path, head.title, None)?;
            let mut seen = HashSet::new();
            for (tag, inherited) in head.tags.iter().map(|tag| (*tag, false)).chain(
                sections
                    .iter()
                    .rev()
                    .flat_map(|s| s.tags.iter())
                    .chain(file_tags.iter())
                    .map(|tag| (*tag, true)),
            ) {
                if seen.insert(tag) {
                    let tag_iri = graph.node(&format!("{path}/tag/{}", seen.len()), "Tag")?;
                    graph.reference(&iri, "tag", &tag_iri)?;
                    graph.reference(&tag_iri, "parent", &iri)?;
                    graph.text(&tag_iri, "name", tag)?;
                    graph.boolean(&tag_iri, "inherited", inherited)?;
                }
            }
            let mut frame = Frame::new(iri, position);
            for &(planning, _) in &rows[at + 1..after_planning] {
                let path = frame.child();
                let iri = block(&mut graph, &path, "Planning", &frame.iri, Some(&frame.iri))?;
                span(&mut graph, &iri, planning, planning)?;
                inline::content(&mut graph, &iri, &path, planning.text, Some(&frame.iri))?;
            }
            at = after_planning;
            if let Some(end) = end_drawer {
                let path = frame.child();
                drawer(
                    &mut graph,
                    &path,
                    &frame.iri,
                    Some(&frame.iri),
                    &rows[at..=end],
                )?;
                at = end + 1;
            }
            sections.push(Section {
                level,
                block: frame,
                tags: head.tags,
            });
            continue;
        }

        if matches!(kind, Kind::Blank) {
            if at > 0 && matches!(rows[at - 1].1, Kind::Blank) {
                while !lists.is_empty() {
                    close_list(&mut graph, &mut lists)?;
                }
            }
            at += 1;
            continue;
        }
        let indent = indentation(line.text);
        while lists.last().is_some_and(|list| list.indent >= indent) {
            close_list(&mut graph, &mut lists)?;
        }
        let section = sections.last_mut();
        let section_iri = section.as_ref().map(|s| s.block.iri.clone());
        let parent = lists
            .last_mut()
            .map(|item| &mut item.block)
            .or_else(|| section.map(|s| &mut s.block))
            .unwrap_or(&mut root);
        let section_iri = section_iri.as_deref();
        let mut end = at;
        match kind {
            Kind::Item(item) => {
                while rows.get(end + 1).is_some_and(|&(next, kind)| {
                    is_paragraph(next, kind) && indentation(next.text) > item.indent
                }) {
                    end += 1;
                }
                let path = parent.child();
                let iri = block(&mut graph, &path, "ListItem", &parent.iri, section_iri)?;
                if let Some(n) = item.number {
                    graph.typed(&iri, "number", n, "integer")?;
                }
                let last = rows[end].0;
                let body_start = line.byte + line.text.len() - item.body.len();
                let body = &source[body_start..last.byte + last.text.len()];
                let mut body = body;
                for (cookie, state, checked) in [
                    ("[ ]", "unchecked", Some(false)),
                    ("[X]", "checked", Some(true)),
                    ("[x]", "checked", Some(true)),
                    ("[-]", "partial", None),
                ] {
                    if let Some(rest) = body
                        .strip_prefix(cookie)
                        .filter(|rest| rest.is_empty() || rest.starts_with(char::is_whitespace))
                    {
                        if let Some(checked) = checked {
                            graph.boolean(&iri, "checked", checked)?;
                        }
                        graph.text(&iri, "checkboxState", state)?;
                        body = rest.trim_start();
                        break;
                    }
                }
                inline::content(&mut graph, &iri, &path, body, None)?;
                lists.push(ListFrame {
                    indent,
                    block: Frame::new(iri, path),
                    first: line,
                    last,
                });
            }
            Kind::Begin(name) => {
                while rows
                    .get(end + 1)
                    .is_some_and(|(_, kind)| matches!(kind, Kind::Opaque | Kind::End))
                {
                    end += 1;
                }
                let path = parent.child();
                let iri = block(
                    &mut graph,
                    &path,
                    "DelimitedBlock",
                    &parent.iri,
                    section_iri,
                )?;
                let last = rows[end].0;
                span(&mut graph, &iri, line, last)?;
                graph.text(&iri, "name", name)?;
                graph.text(&iri, "raw", &source[line.byte..last.after])?;
                if !matches!(rows[end].1, Kind::End) {
                    graph.text(
                        &iri,
                        "blockError",
                        "No matching #+END_ line before the next heading or end of file.",
                    )?;
                }
            }
            Kind::Comment => {
                let iri = block(
                    &mut graph,
                    &parent.child(),
                    "Comment",
                    &parent.iri,
                    section_iri,
                )?;
                span(&mut graph, &iri, line, line)?;
                graph.text(&iri, "raw", line.text)?;
            }
            Kind::Text => {
                if let Some((key, value)) = keyword(line.text) {
                    let path = parent.child();
                    let iri = block(&mut graph, &path, "Keyword", &parent.iri, section_iri)?;
                    graph.reference(&parent.iri, "keyword", &iri)?;
                    span(&mut graph, &iri, line, line)?;
                    graph.text(&iri, "key", key)?;
                    graph.text(&iri, "value", value)?;
                } else if let Some(drawer_last) = drawer_end(&rows, at) {
                    let path = parent.child();
                    end = drawer_last;
                    drawer(&mut graph, &path, &parent.iri, section_iri, &rows[at..=end])?;
                } else {
                    while rows.get(end + 1).is_some_and(|&(next, kind)| {
                        is_paragraph(next, kind)
                            && lists
                                .last()
                                .is_none_or(|l| indentation(next.text) > l.indent)
                    }) {
                        end += 1;
                    }
                    let parent = lists
                        .last_mut()
                        .map(|item| &mut item.block)
                        .or_else(|| sections.last_mut().map(|s| &mut s.block))
                        .unwrap_or(&mut root);
                    let path = parent.child();
                    let iri = block(&mut graph, &path, "Paragraph", &parent.iri, section_iri)?;
                    let last = rows[end].0;
                    span(&mut graph, &iri, line, last)?;
                    inline::content(
                        &mut graph,
                        &iri,
                        &path,
                        &source[line.byte..last.byte + last.text.len()],
                        None,
                    )?;
                }
            }
            _ => unreachable!("headings, blanks and delimited blocks are consumed above"),
        }
        if let Some(list) = lists.last_mut() {
            list.last = rows[end].0;
        }
        at = end + 1;
    }
    while !lists.is_empty() {
        close_list(&mut graph, &mut lists)?;
    }
    graph.finish()
}
