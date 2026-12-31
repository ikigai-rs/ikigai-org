//! Org document structure as a named RDF graph, without a domain mapping.

use async_trait::async_trait;
use ikigai_core::{
    ArgSpec, Description, Endpoint, EndpointSpace, Error, Exact, FnEndpoint, Invocation, Iri,
    ReprType, Representation, Result, Verb,
};

mod graph;
mod parse;

pub const LIFT_IRI: &str = "urn:org:lift";
pub const LIFT_ID: &str = "org-lift";
pub const VOCABULARY_IRI: &str = "urn:org:vocabulary";
pub const VOCABULARY_ID: &str = "org-vocabulary";
pub const VOCABULARY: &str = include_str!("lift/vocabulary.ttl");
pub const NS: &str = "https://ikigai-rs.dev/ns/org#";
pub const NQUADS: &str = "application/n-quads";
pub const TRIG: &str = "application/trig";
pub const MAX_DEPTH: usize = 64;
pub const MAX_NODES: usize = 25_000;
pub const MAX_SOURCE_BYTES: usize = 1024 * 1024;
pub const MAX_SOURCE_LINES: usize = 65_536;
pub const MAX_GRAPH_BYTES: usize = 32 * 1024 * 1024;
const XSD_STRING: &str = "http://www.w3.org/2001/XMLSchema#string";

/// Mount just the structural lift and its vocabulary, without the agenda or TODO endpoints.
pub fn lift_space() -> EndpointSpace {
    EndpointSpace::new()
        .bind(Exact::new(LIFT_IRI), LiftEndpoint)
        .bind(
            Exact::new(VOCABULARY_IRI),
            FnEndpoint::new(VOCABULARY_ID, |_: &Invocation<'_>| {
                Ok(Representation::new(
                    ReprType::new("text/turtle"),
                    VOCABULARY.as_bytes().to_vec(),
                )
                .cacheable())
            })
            .with_description(
                Description::new(VOCABULARY_ID)
                    .title("Org structural vocabulary")
                    .summary("The classes and properties of a lifted Org document.")
                    .verb(Verb::Source)
                    .verb(Verb::Meta)
                    .output("text/turtle"),
            ),
        )
}

struct LiftEndpoint;

#[async_trait]
impl Endpoint for LiftEndpoint {
    async fn invoke(&self, inv: &Invocation<'_>) -> Result<Representation> {
        let (src, may_reference) = match inv.optional_str("src")? {
            Some(src) => (src, true),
            None => (inv.optional_str("content")?.ok_or_else(|| {
                invalid("src", "urn:org:lift needs `src` (a resource IRI or Org document) or piped content")
            })?, false),
        };
        let media = match inv.optional_str("as")?.map(str::trim) {
            None | Some(NQUADS) => NQUADS,
            Some(TRIG) => TRIG,
            Some(other) => {
                return Err(invalid(
                    "as",
                    format!("expected {NQUADS} or {TRIG}, got {other:?}"),
                ));
            }
        };
        // A referenced source inherits the caller's authority, expiry and threads.
        let (bytes, document) = if may_reference && is_reference(src) {
            let iri = Iri::parse(src).map_err(|_| {
                let mut chars = src.chars();
                let prefix: String = chars.by_ref().take(64).collect();
                let suffix = if chars.next().is_some() { "…" } else { "" };
                invalid("src", format!("{prefix:?}{suffix} is not a valid IRI"))
            })?;
            let bytes = inv.source(&iri).await?.bytes;
            (bytes, iri.to_string())
        } else {
            (src.as_bytes().to_vec(), "urn:org:doc:anonymous".to_string())
        };
        if bytes.len() > MAX_SOURCE_BYTES {
            return Err(invalid(
                "src",
                format!("Org source exceeds {MAX_SOURCE_BYTES} bytes"),
            ));
        }
        let source = std::str::from_utf8(&bytes)
            .map_err(|e| invalid("src", format!("src is not valid UTF-8: {e}")))?;
        let graph = parse::lift(source, &document, media, may_reference && is_reference(src))?;
        Ok(Representation::new(ReprType::new(media), graph).cacheable())
    }

    fn name(&self) -> &str {
        LIFT_ID
    }

    fn describe(&self) -> Description {
        Description::new(LIFT_ID)
            .title("Org lift")
            .summary("Read an Org file as one named RDF graph of its document structure.")
            .verb(Verb::Source)
            .verb(Verb::Meta)
            .requires(crate::todo::FS_READ)
            // `src` stays required although `content` may stand in for it: a pipe fills the one
            // required input, and would be refused as ambiguous if both were optional.
            .input(
                ArgSpec::new("src")
                    .summary(
                        "a resource IRI read through the kernel, or the Org document itself: pipe \
                         it in. One token shaped like an absolute IRI is read as a reference; pass \
                         `content=` to force by-value.",
                    )
                    .class(XSD_STRING),
            )
            .input(
                ArgSpec::new("content")
                    .summary(
                        "the Org document by value; `src` takes precedence when both are given",
                    )
                    .class(XSD_STRING)
                    .optional(),
            )
            .input(
                ArgSpec::new("as")
                    .summary("output media type")
                    .class(XSD_STRING)
                    .one_of([NQUADS, TRIG])
                    .default_value(NQUADS)
                    .optional(),
            )
            .output(NQUADS)
            .output(TRIG)
    }
}

fn invalid(name: &str, detail: impl Into<String>) -> Error {
    Error::InvalidArgument {
        name: name.into(),
        detail: detail.into(),
    }
}

// Match ikigai-markdown: one whitespace-free token with a URI scheme is a reference.
fn is_reference(value: &str) -> bool {
    let Some((scheme, rest)) = value.split_once(':') else {
        return false;
    };
    !rest.is_empty()
        && !value.chars().any(char::is_whitespace)
        && scheme.starts_with(|c: char| c.is_ascii_alphabetic())
        && scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
}
