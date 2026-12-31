use std::fmt::{self, Write};

use ikigai_core::Result;

use super::{invalid, MAX_GRAPH_BYTES, MAX_NODES, NS, TRIG};

/// Serialize in traversal order, without relying on hash iteration or retaining
/// every triple in memory. Both faces use the same RDF term syntax.
/// Core's Turtle helpers do not serialize named graphs. Write N-Quads and
/// TriG directly so the same bounded buffer serves both without adding a
/// runtime RDF dependency.
pub(super) struct Graph<'a> {
    document: &'a str,
    prefix: String,
    trig: bool,
    output: String,
    nodes: usize,
    blocks: usize,
}

impl<'a> Graph<'a> {
    pub fn new(document: &'a str, media: &str) -> Self {
        let trig = media == TRIG;
        Self {
            document,
            prefix: format!("urn:org:node:document:{}:path:", escape(document)),
            trig,
            output: if trig {
                format!("<{document}> {{\n")
            } else {
                String::new()
            },
            nodes: 0,
            blocks: 0,
        }
    }

    pub fn finish(mut self) -> Result<Vec<u8>> {
        if self.trig {
            self.output.push_str("}\n");
        }
        if self.output.len() > MAX_GRAPH_BYTES {
            return Err(graph_limit());
        }
        Ok(self.output.into_bytes())
    }

    pub fn node(&mut self, path: &str, class: &str) -> Result<String> {
        let iri = format!("{}{path}", self.prefix);
        self.class(&iri, class)?;
        self.reference(&iri, "document", self.document)?;
        Ok(iri)
    }

    pub fn class(&mut self, iri: &str, class: &str) -> Result<()> {
        self.nodes += 1;
        if self.nodes > MAX_NODES {
            return Err(invalid(
                "src",
                format!("Org lift exceeds {MAX_NODES} graph nodes"),
            ));
        }
        self.triple(
            iri,
            "http://www.w3.org/1999/02/22-rdf-syntax-ns#type",
            format_args!("<{NS}{class}>"),
        )
    }

    pub fn block_order(&mut self, iri: &str) -> Result<()> {
        self.blocks += 1;
        self.integer(iri, "order", self.blocks)
    }

    pub fn reference(&mut self, iri: &str, name: &str, target: &str) -> Result<()> {
        self.triple(iri, &format!("{NS}{name}"), format_args!("<{target}>"))
    }

    pub fn text(&mut self, iri: &str, name: &str, text: &str) -> Result<()> {
        self.triple(iri, &format!("{NS}{name}"), Quoted(text))
    }

    pub fn integer(&mut self, iri: &str, name: &str, value: usize) -> Result<()> {
        self.typed(iri, name, &value.to_string(), "integer")
    }

    pub fn boolean(&mut self, iri: &str, name: &str, value: bool) -> Result<()> {
        self.typed(iri, name, if value { "true" } else { "false" }, "boolean")
    }

    pub fn typed(&mut self, iri: &str, name: &str, value: &str, datatype: &str) -> Result<()> {
        self.triple(
            iri,
            &format!("{NS}{name}"),
            format_args!(
                "{}^^<http://www.w3.org/2001/XMLSchema#{datatype}>",
                Quoted(value)
            ),
        )
    }

    fn triple(&mut self, iri: &str, predicate: &str, object: impl std::fmt::Display) -> Result<()> {
        if self.trig {
            writeln!(self.output, "  <{iri}> <{predicate}> {object} .").expect("write to String");
        } else {
            writeln!(
                self.output,
                "<{iri}> <{predicate}> {object} <{}> .",
                self.document
            )
            .expect("write to String");
        }
        if self.output.len() > MAX_GRAPH_BYTES {
            return Err(graph_limit());
        }
        Ok(())
    }
}

fn graph_limit() -> ikigai_core::Error {
    invalid(
        "src",
        format!("Org lift exceeds {MAX_GRAPH_BYTES} serialized graph bytes"),
    )
}

/// Encode all delimiters of a node IRI so that different document IRIs or
/// drawn addresses cannot alias each other. This is the same byte encoding as
/// `ikigai_fn::html::url_segment`, kept here to avoid an HTML dependency for a
/// structural RDF endpoint.
pub(super) fn escape(value: &str) -> String {
    let mut encoded = String::new();
    for b in value.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            encoded.push(char::from(b));
        } else {
            write!(encoded, "%{b:02X}").expect("write to String");
        }
    }
    encoded
}

/// N-Quads and TriG both accept these escapes. Core's `escape_literal` and
/// `turtle_literal` leave tabs and other controls such as ESC unescaped.
/// Escape them here so the wire text carries no literal terminal controls.
struct Quoted<'a>(&'a str);

impl fmt::Display for Quoted<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_char('"')?;
        let mut from = 0;
        for (i, c) in self.0.char_indices() {
            if c == '"' || c == '\\' || c.is_control() {
                f.write_str(&self.0[from..i])?;
                match c {
                    '"' => f.write_str(r#"\""#)?,
                    '\\' => f.write_str(r"\\")?,
                    '\n' => f.write_str(r"\n")?,
                    '\r' => f.write_str(r"\r")?,
                    '\t' => f.write_str(r"\t")?,
                    c => write!(f, r"\u{:04X}", u32::from(c))?,
                }
                from = i + c.len_utf8();
            }
        }
        f.write_str(&self.0[from..])?;
        f.write_char('"')
    }
}
