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
const XSD_ANY_URI: &str = "http://www.w3.org/2001/XMLSchema#anyURI";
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
        let src = inv.optional_str("src")?.ok_or_else(|| {
            invalid(
                "src",
                "urn:org:lift needs `src`, the resource IRI of an Org file",
            )
        })?;
        let iri = Iri::parse(src).map_err(|_| {
            let mut chars = src.chars();
            let prefix: String = chars.by_ref().take(64).collect();
            let suffix = if chars.next().is_some() { "…" } else { "" };
            invalid("src", format!("{prefix:?}{suffix} is not a valid IRI"))
        })?;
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
        // The read inherits the caller's authority, the file endpoint's own gate,
        // and the file's expiry and golden threads. Never read links or use the clock.
        let bytes = inv.source(&iri).await?.bytes;
        if bytes.len() > MAX_SOURCE_BYTES {
            return Err(invalid(
                "src",
                format!("Org source exceeds {MAX_SOURCE_BYTES} bytes"),
            ));
        }
        let source = std::str::from_utf8(&bytes)
            .map_err(|e| invalid("src", format!("src is not valid UTF-8: {e}")))?;
        let graph = parse::lift(source, iri.as_str(), media)?;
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
            .input(
                ArgSpec::new("src")
                    .summary("the Org file's resource IRI, read through the kernel")
                    .class(XSD_ANY_URI),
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
