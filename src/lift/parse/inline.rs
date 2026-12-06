use std::sync::LazyLock;

use chrono::{NaiveDate, NaiveTime};
use ikigai_core::Result;
use regex::Regex;

use super::{Graph, Kind, Line};

static INLINE: LazyLock<Regex> = LazyLock::new(|| {
    // Keep bracket links first, so a timestamp or URI in a description does
    // not become a second inline object. Disallow unescaped nested brackets.
    let date = r"[0-9]{4}-[0-9]{2}-[0-9]{2}";
    let stamp = format!(r"(?:<{date}[^<>\[\]\r\n]*>|\[{date}[^<>\[\]\r\n]*\])");
    Regex::new(&format!(
        r"\[\[(?P<target>(?:\\[^\r\n]|[^\[\]\\\r\n])+)\](?:\[(?P<label>(?:\\[^\r\n]|[^\[\]\\\r\n])*)\])?\]|(?P<stamp>{stamp})(?:--(?P<end>{stamp}))?|<(?P<angle>[a-zA-Z][a-zA-Z0-9+.-]*:[^<>\s\p{{Cc}}]+)>|(?P<plain>\b(?:[a-zA-Z][a-zA-Z0-9+.-]*://|file:|id:|mailto:|news:|doi:)[^<>\[\]\s\p{{Cc}}]+)"
    ))
    .expect("valid inline grammar")
});

fn planning_kind(prefix: &str) -> Option<&'static str> {
    match prefix.split_whitespace().last()? {
        "SCHEDULED:" => Some("scheduled"),
        "DEADLINE:" => Some("deadline"),
        "CLOSED:" => Some("closed"),
        _ => None,
    }
}

pub(super) fn is_planning(line: &str) -> bool {
    let line = line.trim_start();
    let Some((prefix, stamp)) = line.split_once(':') else {
        return false;
    };
    if planning_kind(&line[..prefix.len() + 1]).is_none() {
        return false;
    }
    let stamp = stamp.trim_start();
    INLINE.captures(stamp).is_some_and(|c| {
        c.name("stamp")
            .is_some_and(|m| m.start() == 0 && date_time(m.as_str()).is_some())
    })
}

struct Stamp {
    date: NaiveDate,
    time: Option<NaiveTime>,
    end: Option<NaiveTime>,
}

fn date_time(raw: &str) -> Option<Stamp> {
    let mut words = raw[1..raw.len() - 1].split_whitespace();
    let date = words.next()?.parse().ok()?;
    let mut time = None;
    let mut end = None;
    let parse_time = |s: &str| NaiveTime::parse_from_str(s, "%H:%M").ok();
    for word in words {
        let (start, finish) = word.split_once('-').unwrap_or((word, ""));
        if let Some(t) = parse_time(start) {
            time = Some(t);
            end = parse_time(finish);
            break;
        }
    }
    Some(Stamp { date, time, end })
}

fn typed_value(
    graph: &mut Graph<'_>,
    node: &str,
    key: &str,
    date: NaiveDate,
    time: Option<NaiveTime>,
) -> Result<()> {
    match time {
        Some(time) => graph.typed(node, key, &format!("{date}T{time}"), "dateTime"),
        None => graph.typed(node, key, &date.to_string(), "date"),
    }
}

struct Inline<'a, 'doc> {
    graph: &'a mut Graph<'doc>,
    block: &'a str,
    path: &'a str,
    index: usize,
}

impl Inline<'_, '_> {
    fn node(&mut self, class: &str, predicate: &str) -> Result<String> {
        self.index += 1;
        let node = self
            .graph
            .node(&format!("{}/inline/{}", self.path, self.index), class)?;
        self.graph.reference(self.block, predicate, &node)?;
        self.graph.reference(&node, "block", self.block)?;
        self.graph.integer(&node, "order", self.index)?;
        Ok(node)
    }

    fn scan(&mut self, raw: &str, planning: bool) -> Result<String> {
        let mut last = 0;
        let mut text = String::new();
        for captures in INLINE.captures_iter(raw) {
            let whole = captures.get(0).expect("there is a match");
            let prefix = &raw[last..whole.start()];
            text.push_str(prefix);
            let mut end = whole.end();
            if let Some(target) = captures.name("target").or_else(|| captures.name("angle")) {
                let target = target.as_str();
                let node = self.node("Link", "link")?;
                let label = captures.name("label").map(|m| m.as_str());
                let display = label.unwrap_or(target);
                self.graph.text(&node, "href", target)?;
                self.graph.text(&node, "text", &collapse(display))?;
                if let Some(label) = label {
                    self.graph.text(&node, "raw", label)?;
                }
                text.push_str(display);
            } else if let Some(plain) = captures.name("plain") {
                let target = trim_plain_link(plain.as_str());
                if target.ends_with(':') || target.ends_with("://") {
                    text.push_str(plain.as_str());
                } else {
                    let node = self.node("Link", "link")?;
                    self.graph.text(&node, "href", target)?;
                    self.graph.text(&node, "text", target)?;
                    text.push_str(target);
                    end = plain.start() + target.len();
                }
            } else {
                if let Some((raw_stamp, stamp)) = captures
                    .name("stamp")
                    .and_then(|m| Some((m.as_str(), date_time(m.as_str())?)))
                {
                    let node = self.node("Timestamp", "timestamp")?;
                    let kind = if planning {
                        planning_kind(prefix).unwrap_or("plain")
                    } else {
                        "plain"
                    };
                    self.graph.text(&node, "kind", kind)?;
                    self.graph.text(&node, "raw", whole.as_str())?;
                    self.graph
                        .boolean(&node, "active", raw_stamp.starts_with('<'))?;
                    typed_value(self.graph, &node, "value", stamp.date, stamp.time)?;
                    if let Some(end) = captures.name("end").and_then(|m| date_time(m.as_str())) {
                        typed_value(self.graph, &node, "endValue", end.date, end.time)?;
                    } else if let Some(end) = stamp.end {
                        typed_value(self.graph, &node, "endValue", stamp.date, Some(end))?;
                    }
                }
                text.push_str(whole.as_str());
            }
            last = end;
        }
        text.push_str(&raw[last..]);
        Ok(collapse(&text))
    }
}

// Outside bracket/angle forms, leave trailing sentence punctuation in the text.
fn trim_plain_link(link: &str) -> &str {
    let (mut opens, mut closes) = (0, 0);
    for byte in link.bytes() {
        match byte {
            b'(' => opens += 1,
            b')' => closes += 1,
            _ => {}
        }
    }
    let mut link = link.trim_end_matches(['.', ',', ';', '!', '?', '\'', '"']);
    while closes > opens {
        let Some(shorter) = link.strip_suffix(')') else {
            break;
        };
        link = shorter.trim_end_matches(['.', ',', ';', '!', '?', '\'', '"']);
        closes -= 1;
    }
    link
}

fn collapse(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub(super) fn content(
    graph: &mut Graph<'_>,
    block: &str,
    path: &str,
    raw: &str,
    planning: &[(Line<'_>, Kind<'_>)],
) -> Result<()> {
    let mut inline = Inline {
        graph,
        block,
        path,
        index: 0,
    };
    let text = inline.scan(raw, false)?;
    inline.graph.text(block, "raw", raw)?;
    inline.graph.text(block, "text", &text)?;
    for (line, _) in planning {
        inline.scan(line.text, true)?;
    }
    Ok(())
}
