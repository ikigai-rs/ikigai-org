use std::collections::HashSet;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use ikigai_conformance::{rdf, Check, Fixture, Suite};
use ikigai_core::{
    ArgRef, Capability, Description, EndpointSpace, Error, Exact, Expiry, Fallback, FnEndpoint,
    Invocation, Iri, Kernel, ReprType, Representation, Request, Result, Verb,
};
use ikigai_org::lift::{
    lift_space, LIFT_ID, LIFT_IRI, MAX_DEPTH, MAX_NODES, MAX_SOURCE_BYTES, NQUADS, NS, TRIG,
    VOCABULARY, VOCABULARY_ID, VOCABULARY_IRI,
};
use oxrdf::{GraphNameRef, NamedNodeRef, NamedOrBlankNode, Quad, Term};
use oxttl::{NQuadsParser, TriGParser};

const DOC: &str = "urn:test:sample.org#bytes";
const THREAD: &str = "urn:test:sample-content";
const FILE_GATE: &str = "urn:cap:test:sample";
const READ: &str = "urn:cap:fs:read:sample";
const FIXTURE: &str = concat!(
    "#+TITLE: A document\r\n",
    "#+TODO: NEXT(n) | DONE(d)\r\n",
    "#+FILETAGS: :file:\r\n",
    "\r\n",
    "Intro 🦀 with [[https://example.test/link][a label]]\r\n",
    "and [[#child]] before any heading.\r\n",
    "\r\n",
    "* NEXT [#A] Parent :shared:parent:\r\n",
    "SCHEDULED: <2026-12-07 Mon 9:15> DEADLINE: <2026-12-08 Tue> CLOSED: [2026-12-06 Sun 08:00]\r\n",
    ":PROPERTIES:\r\n",
    ":ID: abc/é\r\n",
    ":CUSTOM_ID: secondary\r\n",
    ":Owner: A \"quote\" and \\ slash\r\n",
    ":END:\r\n",
    "A body paragraph [2026-12-04 Fri] and <2026-12-05 Sat>--<2026-12-06 Sun>.\r\n",
    "1. [X] First item\r\n",
    "   still first\r\n",
    "   - nested\r\n",
    "2. [ ] Second item\r\n",
    "** Child :shared:local:\r\n",
    ":PROPERTIES:\r\n",
    ":CUSTOM_ID: child\r\n",
    ":END:\r\n",
    "child text\r\n",
    "***\tUnreadable heading\r\n",
    "under the unreadable heading\r\n",
    "* Next section\r\n",
    "#+BEGIN_SRC org\r\n",
    ",* Not a heading [[not-a-link]]\r\n",
    "#+END_SRC\r\n",
);

fn request(iri: &str, args: &[(&str, &str)]) -> Request {
    args.iter().fold(
        Request::new(Verb::Source, Iri::parse(iri).unwrap()),
        |rq, (key, value)| rq.with_arg(*key, ArgRef::Inline(value.as_bytes().to_vec())),
    )
}

fn issue(kernel: &Kernel, request: Request, cap: &Capability) -> Result<Representation> {
    futures::executor::block_on(kernel.issue(request, cap))
}

fn file<F>(iri: &str, description: Description, read: F) -> EndpointSpace
where
    F: Fn(&Invocation<'_>) -> Result<Representation> + Send + Sync + 'static,
{
    EndpointSpace::new().bind(
        Exact::new(iri),
        FnEndpoint::new("sample-org", read).with_description(description),
    )
}

fn file_description() -> Description {
    Description::new("sample-org")
        .verb(Verb::Source)
        .output("text/plain")
}

fn compose(file: EndpointSpace) -> Kernel {
    Kernel::new(Arc::new(Fallback::new(vec![
        Arc::new(lift_space()),
        Arc::new(file),
    ])))
}

fn fixture(iri: &str, source: impl AsRef<[u8]>) -> Kernel {
    let source = source.as_ref().to_vec();
    compose(file(iri, file_description(), move |_| {
        Ok(Representation::new(
            ReprType::new("text/plain"),
            source.clone(),
        ))
    }))
}

fn lift(kernel: &Kernel, src: &str, face: &str) -> Result<Representation> {
    issue(
        kernel,
        request(LIFT_IRI, &[("src", src), ("as", face)]),
        &Capability::root(),
    )
}

#[test]
fn the_lift_space_lifts_a_document() {
    let result = issue(
        &fixture(DOC, "* Heading\n"),
        request(LIFT_IRI, &[("src", DOC)]),
        &Capability::root(),
    )
    .unwrap();
    assert_eq!(result.repr_type.media_type, NQUADS);
}

fn quads(repr: &Representation) -> HashSet<Quad> {
    let data: Vec<Quad> = match repr.repr_type.media_type.as_str() {
        TRIG => TriGParser::new()
            .for_slice(&repr.bytes)
            .collect::<std::result::Result<_, _>>()
            .unwrap(),
        NQUADS => NQuadsParser::new()
            .for_slice(&repr.bytes)
            .collect::<std::result::Result<_, _>>()
            .unwrap(),
        media => panic!("unexpected media type {media}"),
    };
    let n = data.len();
    let unique: HashSet<_> = data.into_iter().collect();
    assert_eq!(unique.len(), n, "no duplicate RDF statements");
    unique
}

fn rdf_type(q: &Quad) -> bool {
    q.predicate.as_str() == "http://www.w3.org/1999/02/22-rdf-syntax-ns#type"
}

fn belongs(q: &Quad, local: &str) -> bool {
    rdf_type(q) && q.object == Term::from(NamedNodeRef::new_unchecked(&format!("{NS}{local}")))
}

fn get<'a>(quads: &'a HashSet<Quad>, subject: &NamedOrBlankNode, key: &str) -> &'a Term {
    let predicate = format!("{NS}{key}");
    let mut terms = quads
        .iter()
        .filter(|q| q.subject == *subject && q.predicate.as_str() == predicate);
    let t = &terms
        .next()
        .unwrap_or_else(|| panic!("missing {key} on {subject}"))
        .object;
    assert!(
        terms.next().is_none(),
        "{key} has multiple values on {subject}"
    );
    t
}

fn value(t: &Term) -> &str {
    match t {
        Term::Literal(lit) => lit.value(),
        Term::NamedNode(iri) => iri.as_str(),
        _ => panic!("unexpected term {t}"),
    }
}

fn text<'a>(qs: &'a HashSet<Quad>, subject: &NamedOrBlankNode, key: &str) -> &'a str {
    value(get(qs, subject, key))
}

fn typed(qs: &HashSet<Quad>, subj: &NamedOrBlankNode, key: &str, lexical: &str, datatype: &str) {
    let Term::Literal(lit) = get(qs, subj, key) else {
        panic!("not a literal")
    };
    assert_eq!(lit.value(), lexical);
    assert_eq!(
        lit.datatype().as_str(),
        format!("http://www.w3.org/2001/XMLSchema#{datatype}")
    );
}

fn node<'a>(qs: &'a HashSet<Quad>, class: &str, key: &str, expected: &str) -> &'a NamedOrBlankNode {
    &qs.iter()
        .find(|q| {
            belongs(q, class)
                && qs.iter().any(|p| {
                    p.subject == q.subject
                        && p.predicate.as_str() == format!("{NS}{key}")
                        && value(&p.object) == expected
                })
        })
        .unwrap_or_else(|| panic!("missing {class} with {key} {expected:?}"))
        .subject
}

fn passage(qs: &HashSet<Quad>, subject: &NamedOrBlankNode) -> String {
    cut(FIXTURE, qs, subject)
}

#[test]
fn both_faces_are_the_same_deterministic_named_graph_with_defined_terms() {
    let source = format!(
        "{FIXTURE}# Comment\n- [-] Partial\n* Duplicate address\nDEADLINE: <2026-02-30 Mon>\n:PROPERTIES:\n:ID: abc/é\n:END:\n#+BEGIN_SRC org\n"
    );
    let kernel = fixture(DOC, source);
    let nquads = lift(&kernel, DOC, NQUADS).unwrap();
    let trig = lift(&kernel, DOC, TRIG).unwrap();
    // The fixture is live, so these calls actually recompute.
    assert_eq!(nquads.expiry, Expiry::Always);
    assert_eq!(nquads.bytes, lift(&kernel, DOC, NQUADS).unwrap().bytes);
    assert_eq!(trig.bytes, lift(&kernel, DOC, TRIG).unwrap().bytes);
    let qs = quads(&nquads);
    assert_eq!(qs, quads(&trig));
    assert!(qs.iter().all(|q| {
        q.graph_name.as_ref() == GraphNameRef::NamedNode(NamedNodeRef::new_unchecked(DOC))
            && matches!(q.subject, NamedOrBlankNode::NamedNode(_))
            && !matches!(q.object, Term::BlankNode(_))
    }));
    let vocab = issue(
        &kernel,
        request(VOCABULARY_IRI, &[]),
        &Capability::scoped([] as [&str; 0]),
    )
    .unwrap();
    assert_eq!(vocab.repr_type.media_type, "text/turtle");
    assert_eq!(vocab.expiry, Expiry::Never);
    let vocab = rdf::Vocabulary::parse(std::str::from_utf8(&vocab.bytes).unwrap()).unwrap();
    for q in &qs {
        if rdf_type(q) {
            assert!(vocab.defines(value(&q.object)), "undefined class: {q}");
        } else {
            assert!(
                vocab.defines(q.predicate.as_str()),
                "undefined property: {q}"
            );
        }
    }
}

#[test]
fn the_graph_preserves_org_structure_and_source_locations() {
    let qs = quads(&lift(&fixture(DOC, FIXTURE), DOC, NQUADS).unwrap());
    let doc = node(&qs, "Document", "source", DOC);
    typed(&qs, doc, "lineCount", "30", "integer");
    let title = node(&qs, "Keyword", "key", "TITLE");
    assert_eq!(text(&qs, title, "value"), "A document");
    let intro = node(
        &qs,
        "Paragraph",
        "text",
        "Intro 🦀 with a label and #child before any heading.",
    );
    assert_eq!(text(&qs, intro, "parent"), DOC);
    assert_eq!(
        passage(&qs, intro),
        FIXTURE
            .lines()
            .skip(4)
            .take(2)
            .collect::<Vec<_>>()
            .join("\r\n")
            + "\r\n"
    );
    let parent = node(&qs, "Heading", "text", "Parent");
    let child = node(&qs, "Heading", "text", "Child");

    assert!(parent.to_string().ends_with(":id/abc%2F%C3%A9>"));
    assert!(child.to_string().ends_with(":custom-id/child>"));
    assert_eq!(text(&qs, child, "parent"), text(&qs, child, "section"));
    assert_eq!(
        format!("<{}>", text(&qs, child, "parent")),
        parent.to_string()
    );
    assert_eq!(text(&qs, parent, "todoState"), "NEXT");
    assert_eq!(text(&qs, parent, "priority"), "A");
    typed(&qs, parent, "level", "1", "integer");
    typed(&qs, child, "level", "2", "integer");
    assert_eq!(
        passage(&qs, parent),
        "* NEXT [#A] Parent :shared:parent:\r\n"
    );

    let tags: HashSet<_> = qs
        .iter()
        .filter(|q| q.subject == *child && q.predicate.as_str() == format!("{NS}tag"))
        .map(|q| {
            let Term::NamedNode(iri) = &q.object else {
                panic!("tag without an IRI")
            };
            let tag = NamedOrBlankNode::from(iri.clone());
            (text(&qs, &tag, "name"), text(&qs, &tag, "inherited"))
        })
        .collect();
    assert_eq!(
        tags,
        HashSet::from([
            ("file", "true"),
            ("parent", "true"),
            ("shared", "false"),
            ("local", "false")
        ])
    );

    let property = node(&qs, "Property", "key", "Owner");
    assert_eq!(text(&qs, property, "value"), "A \"quote\" and \\ slash");
    let drawer_iri = text(&qs, parent, "drawer");
    let NamedOrBlankNode::NamedNode(parent_iri) = parent else {
        panic!("heading is not named")
    };
    let drawer = node(&qs, "PropertyDrawer", "parent", parent_iri.as_str());
    assert_eq!(text(&qs, property, "parent"), drawer_iri);
    assert!(passage(&qs, drawer).starts_with(":PROPERTIES:\r\n:ID: abc/é"));

    let planning = node(&qs, "Planning", "parent", parent_iri.as_str());
    for (kind, lexical, datatype, active) in [
        ("scheduled", "2026-12-07T09:15:00", "dateTime", "true"),
        ("deadline", "2026-12-08", "date", "true"),
        ("closed", "2026-12-06T08:00:00", "dateTime", "false"),
    ] {
        let stamp = node(&qs, "Timestamp", "kind", kind);
        typed(&qs, stamp, "value", lexical, datatype);
        typed(&qs, stamp, "active", active, "boolean");
        assert_eq!(
            format!("<{}>", text(&qs, stamp, "block")),
            planning.to_string()
        );
        assert!(qs.iter().any(|q| q.subject == *parent
            && q.predicate.as_str() == format!("{NS}timestamp")
            && format!("<{}>", value(&q.object)) == stamp.to_string()));
    }
    let date = node(&qs, "Timestamp", "raw", "[2026-12-04 Fri]");
    assert_eq!(text(&qs, date, "kind"), "plain");
    typed(&qs, date, "value", "2026-12-04", "date");
    let range = node(&qs, "Timestamp", "endValue", "2026-12-06");
    typed(&qs, range, "value", "2026-12-05", "date");

    let labeled = node(&qs, "Link", "href", "https://example.test/link");
    let unlabeled = node(&qs, "Link", "href", "#child");
    assert_eq!(text(&qs, labeled, "text"), "a label");
    assert_eq!(text(&qs, unlabeled, "text"), "#child");
    assert_eq!(
        format!("<{}>", text(&qs, labeled, "block")),
        intro.to_string()
    );
    assert_eq!(qs.iter().filter(|q| belongs(q, "Link")).count(), 2);

    let list = node(&qs, "ListItem", "text", "First item still first");
    let nested = node(&qs, "ListItem", "text", "nested");
    let second = node(&qs, "ListItem", "text", "Second item");
    typed(&qs, list, "number", "1", "integer");
    typed(&qs, list, "checked", "true", "boolean");
    typed(&qs, second, "checked", "false", "boolean");
    assert_eq!(
        format!("<{}>", text(&qs, nested, "parent")),
        list.to_string()
    );
    assert_eq!(
        passage(&qs, list),
        "1. [X] First item\r\n   still first\r\n   - nested\r\n"
    );
    let order = |item| text(&qs, item, "order").parse::<usize>().unwrap();
    assert!(
        order(intro) < order(parent)
            && order(list) < order(nested)
            && order(nested) < order(second)
    );
}

#[test]
fn an_unreadable_heading_is_retained_with_its_source_and_diagnostic() {
    let qs = quads(&lift(&fixture(DOC, FIXTURE), DOC, TRIG).unwrap());
    let unreadable = node(&qs, "Heading", "raw", "***\tUnreadable heading");
    assert_eq!(
        text(&qs, unreadable, "headingError"),
        "Expected a space after the heading stars."
    );
    assert_eq!(passage(&qs, unreadable), "***\tUnreadable heading\r\n");
    let body = node(&qs, "Paragraph", "text", "under the unreadable heading");
    assert_eq!(
        format!("<{}>", text(&qs, body, "section")),
        unreadable.to_string()
    );
}

#[test]
fn explicit_addresses_survive_moves_and_duplicate_ids_do_not_alias() {
    let head = "* Original\n:PROPERTIES:\n:ID: stable\n:END:\n";
    let a = quads(&lift(&fixture(DOC, head), DOC, NQUADS).unwrap());
    let edited = format!(
        "Text before the first heading\n\n* Inserted\n{head}{}",
        head.replace("Original", "Copy")
    );
    let b = quads(&lift(&fixture(DOC, edited), DOC, NQUADS).unwrap());
    let original = node(&b, "Heading", "text", "Original");
    assert_eq!(node(&a, "Heading", "text", "Original"), original);
    // Each part of a node's name has a key; the document's is percent-encoded.
    let named = |path: &str| {
        let document: String = DOC
            .bytes()
            .map(|b| match b {
                b if b.is_ascii_alphanumeric() || b"-._~".contains(&b) => char::from(b).to_string(),
                b => format!("%{b:02X}"),
            })
            .collect();
        format!("urn:org:node:document:{document}:path:{path}")
    };
    assert_eq!(original.to_string(), format!("<{}>", named("id/stable")));
    let copy = node(&b, "Heading", "text", "Copy");
    assert_ne!(copy, original);
    assert!(text(&b, copy, "addressError").contains("repeats an ID"));
    assert!(!b
        .iter()
        .any(|q| q.subject == *copy && q.predicate.as_str() == format!("{NS}headingError")));
    let c = quads(
        &lift(
            &fixture("urn:test:different", head),
            "urn:test:different",
            NQUADS,
        )
        .unwrap(),
    );
    assert_ne!(node(&c, "Heading", "text", "Original"), original);
}

fn assert_invalid(error: Error, input: &str, message: &str) {
    match error {
        Error::InvalidArgument { name, detail } => {
            assert_eq!(name, input);
            assert!(detail.contains(message), "{detail:?} lacks {message:?}");
        }
        other => panic!("expected invalid {input}, got {other}"),
    }
}

#[test]
fn the_lift_refuses_missing_or_invalid_arguments_and_bad_file_bytes() {
    let kernel = fixture(DOC, [0xff]);
    let root = Capability::root();
    let bad = |args: &[(&str, &str)]| issue(&kernel, request(LIFT_IRI, args), &root).unwrap_err();
    assert_invalid(bad(&[]), "src", "needs `src`");
    assert_invalid(
        bad(&[("src", DOC), ("as", "text/html")]),
        "as",
        "expected application/n-quads or application/trig",
    );
    assert_invalid(bad(&[("src", DOC)]), "src", "not valid UTF-8");
    assert!(
        matches!(bad(&[("src", "urn:test:missing")]), Error::Unresolved(iri) if iri.as_str() == "urn:test:missing")
    );
    let large = fixture(DOC, vec![b' '; MAX_SOURCE_BYTES + 1]);
    assert_invalid(
        lift(&large, DOC, NQUADS).unwrap_err(),
        "src",
        "source exceeds",
    );
}

#[test]
fn the_declared_read_gate_and_the_files_own_gate_both_apply_and_their_threads_propagate() {
    let reads = Arc::new(AtomicUsize::new(0));
    let body = Arc::new(Mutex::new(b"* Before\n".to_vec()));
    let reader = reads.clone();
    let data = body.clone();
    let kernel = compose(file(
        DOC,
        file_description().requires(FILE_GATE),
        move |_| {
            reader.fetch_add(1, Ordering::SeqCst);
            Ok(
                Representation::new(ReprType::new("text/plain"), data.lock().unwrap().clone())
                    .cacheable()
                    .depends_on(THREAD),
            )
        },
    ));
    // An IRI reference is not hydrated as document text before invoking the lift.
    let rq = request(LIFT_IRI, &[]).with_arg("src", ArgRef::Reference(Iri::parse(DOC).unwrap()));
    let denied = issue(&kernel, rq.clone(), &Capability::scoped([FILE_GATE])).unwrap_err();
    assert!(matches!(denied, Error::Denied(msg) if msg.contains("urn:cap:fs:read:*")));
    let denied = issue(&kernel, rq.clone(), &Capability::scoped([READ])).unwrap_err();
    assert!(matches!(denied, Error::Denied(msg) if msg.contains(FILE_GATE)));
    assert_eq!(reads.load(Ordering::SeqCst), 0);
    let capable = Capability::scoped([READ, FILE_GATE]);
    let first = issue(&kernel, rq.clone(), &capable).unwrap();
    assert_eq!(first.expiry, Expiry::Never);
    assert!(first
        .threads()
        .iter()
        .any(|thread| thread.to_string() == THREAD));
    assert_eq!(
        first.bytes,
        issue(&kernel, rq.clone(), &capable).unwrap().bytes
    );
    assert_eq!(reads.load(Ordering::SeqCst), 1);
    *body.lock().unwrap() = b"* After\n".to_vec();
    kernel.cut(THREAD);
    let after = issue(&kernel, rq, &capable).unwrap();
    assert_ne!(first.bytes, after.bytes);
    assert_eq!(reads.load(Ordering::SeqCst), 2);
}

#[test]
fn graph_nodes_are_bounded_even_for_a_shallow_document() {
    let link = "[[x]] ".repeat(MAX_NODES);
    let kernel = fixture("a:b", link);
    assert_invalid(
        lift(&kernel, "a:b", TRIG).unwrap_err(),
        "src",
        "graph nodes",
    );
}

#[cfg(not(target_family = "wasm"))]
#[test]
fn depth_refusals_on_a_two_mib_stack() {
    const CHILD: &str = "IKIGAI_ORG_LIFT_DEPTH_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "depth_refusals_on_a_two_mib_stack",
                "--nocapture",
            ])
            .env(CHILD, "1")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "child failed: {:?}\n{}\n{}",
            output.status,
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(String::from_utf8_lossy(&output.stdout).contains("depth assertions ran"));
        return;
    }
    std::thread::Builder::new()
        .stack_size(2 * 1024 * 1024)
        .spawn(|| {
            let deep_heading = format!("{} Too deep\n", "*".repeat(100_000));
            let deep_list = (0..=MAX_DEPTH)
                .map(|i| format!("{}- item\n", " ".repeat(i)))
                .collect::<String>();
            for (src, evidence) in [
                (deep_heading, "at line 1".to_owned()),
                (deep_list, format!("at line {}", MAX_DEPTH + 1)),
            ] {
                let err = lift(&fixture(DOC, src), DOC, NQUADS).unwrap_err();
                assert_invalid(
                    err,
                    "src",
                    &format!("nesting depth exceeds {MAX_DEPTH} {evidence}"),
                );
            }
            let at_limit = format!("{} Accepted\n", "*".repeat(MAX_DEPTH));
            assert!(lift(&fixture(DOC, at_limit), DOC, NQUADS).is_ok());
            println!("depth assertions ran");
        })
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn angle_and_plain_links_leave_prose_punctuation_and_rdf_escapes_round_trip() {
    let source = "See <https://example.test/a>, (https://example.test/b(c)), and mailto:a@example.test.\u{1b}\t";
    let kernel = fixture(DOC, source);
    let nt = lift(&kernel, DOC, NQUADS).unwrap();
    let qs = quads(&nt);
    assert_eq!(qs, quads(&lift(&kernel, DOC, TRIG).unwrap()));
    assert!(
        !nt.bytes.contains(&0x1b),
        "escape terminal controls in RDF literals"
    );
    let paragraph = node(&qs, "Paragraph", "raw", source);
    assert!(text(&qs, paragraph, "text").contains("), and mailto:a@example.test."));
    for href in [
        "https://example.test/a",
        "https://example.test/b(c)",
        "mailto:a@example.test",
    ] {
        assert_eq!(text(&qs, node(&qs, "Link", "href", href), "text"), href);
    }
}

#[test]
fn agenda_mount_does_not_bind_structure() {
    let kernel = Kernel::new(Arc::new(ikigai_org::space(vec![])));
    for iri in [LIFT_IRI, VOCABULARY_IRI] {
        let result = issue(&kernel, request(iri, &[]), &Capability::root());
        assert!(matches!(result, Err(Error::Unresolved(i)) if i.as_str() == iri));
    }
}

fn cut(source: &str, qs: &HashSet<Quad>, block: &NamedOrBlankNode) -> String {
    let start = text(qs, block, "startChar").parse::<usize>().unwrap();
    let end = text(qs, block, "endChar").parse::<usize>().unwrap();
    source.chars().skip(start).take(end - start).collect()
}

#[test]
fn a_bom_before_a_heading_does_not_hide_it() {
    let source = "\u{feff}* First 🦀 :tag:\r\nbody\n* Second\n";
    let qs = quads(&lift(&fixture(DOC, source), DOC, NQUADS).unwrap());
    let first = node(&qs, "Heading", "text", "First 🦀");
    node(&qs, "Tag", "name", "tag");
    assert_eq!(text(&qs, first, "startChar"), "1");
    assert_eq!(cut(source, &qs, first), "* First 🦀 :tag:\r\n");
    let second = node(&qs, "Heading", "text", "Second");
    assert_eq!(cut(source, &qs, second), "* Second\n");
}

#[test]
fn a_bom_before_a_todo_keyword_does_not_hide_it() {
    let source = "\u{feff}#+TODO: NEXT(n) | DONE(d)\n* NEXT First\n";
    let qs = quads(&lift(&fixture(DOC, source), DOC, NQUADS).unwrap());
    let keyword = node(&qs, "Keyword", "key", "TODO");
    assert_eq!(cut(source, &qs, keyword), "#+TODO: NEXT(n) | DONE(d)\n");
    let first = node(&qs, "Heading", "text", "First");
    assert_eq!(text(&qs, first, "todoState"), "NEXT");
}

const ORDINARY_DOC: &str = "urn:orgfile:teams/projects.org";
const ORDINARY_ENTRY: &str = concat!(
    "* TODO Review project XXXX progress with the team :work:\n",
    "SCHEDULED: <2026-12-07 Mon>\n",
    ":PROPERTIES:\n",
    ":ID: project-XXXX\n",
    ":Owner: Project team\n",
    ":END:\n",
    "The weekly [[https://example.test/projects/XXXX][project brief]] has context. Bring a short update and flag any decisions that still need an owner.\n",
    "- [X] Read the brief\n",
    "- [ ] Share the update\n",
    "\n",
);

fn ordinary_source(entries: usize) -> String {
    (0..entries)
        .map(|i| ORDINARY_ENTRY.replace("XXXX", &format!("{i:04}")))
        .collect()
}

#[test]
fn ordinary_files_hit_the_serialized_size_limit_before_other_bounds() {
    use ikigai_org::lift::MAX_GRAPH_BYTES;

    // One document node and eleven nodes per entry in this sample.
    for (face, entries) in [(NQUADS, 1536), (TRIG, 1814)] {
        let source = ordinary_source(entries);
        let answer = lift(&fixture(ORDINARY_DOC, &source), ORDINARY_DOC, face).unwrap();
        assert!(answer.bytes.len() <= MAX_GRAPH_BYTES);
        println!(
            "{face}: {entries} entries, {} source bytes, {} answer bytes",
            source.len(),
            answer.bytes.len()
        );

        let next = ordinary_source(entries + 1);
        assert!(next.len() < MAX_SOURCE_BYTES);
        let nodes = 1 + 11 * (entries + 1);
        assert!(nodes < MAX_NODES);
        let error = match lift(&fixture(ORDINARY_DOC, &next), ORDINARY_DOC, face) {
            Ok(answer) => panic!(
                "{face} returned {} bytes instead of refusing",
                answer.bytes.len()
            ),
            Err(error) => error,
        };
        assert_invalid(error, "src", "serialized graph bytes");
    }
}

#[test]
fn lift_conforms_independently_of_agenda_and_todo() {
    let structure = Arc::new(lift_space());
    let source = file(DOC, file_description(), |_| {
        Ok(
            Representation::new(ReprType::new("text/plain"), FIXTURE.as_bytes().to_vec())
                .cacheable(),
        )
    });
    let root = Arc::new(Fallback::new(vec![structure.clone(), Arc::new(source)]));
    let kernel = Kernel::new(root.clone());
    let report = Suite::new()
        .own_all([LIFT_ID, VOCABULARY_ID])
        .body_space(root)
        .fixture(Fixture::new(LIFT_ID, Verb::Source).arg("src", DOC))
        .vocabulary(VOCABULARY)
        .pure(VOCABULARY_ID)
        .cacheable(LIFT_ID)
        .host_named_space("ikigai_org::lift::lift_space()", structure)
        .run_blocking(&kernel);
    assert!(report.is_clean(), "{report}");
    assert_eq!(&*report.walked, [LIFT_ID, VOCABULARY_ID], "{report}");
    assert_eq!(
        report.checks.skipped().collect::<Vec<_>>(),
        Vec::<Check>::new(),
        "{report}"
    );
}

#[test]
fn planning_preserves_text_ranges_and_unreadable_timestamps() {
    let source = concat!(
        "* Heading\r\n",
        "SCHEDULED: <2026-01-01 Thu> trailing note text\r\n",
        "DEADLINE: <2026-02-30 Mon>\n",
        "\n",
        "Bad time <2026-12-07 Mon 25:00> and bad range <2026-12-07 Mon 09:00-25:00>.\n",
        "Bad end date <2026-12-07 Mon>--<2026-12-32 Thu>.\n",
        "Good repeater <2026-12-07 Mon 09:00 +1w -2d>.\n",
    );
    let qs = quads(&lift(&fixture(DOC, source), DOC, NQUADS).unwrap());
    let planning = node(
        &qs,
        "Planning",
        "raw",
        "SCHEDULED: <2026-01-01 Thu> trailing note text",
    );
    assert!(text(&qs, planning, "text").ends_with("trailing note text"));
    assert_eq!(
        cut(source, &qs, planning),
        "SCHEDULED: <2026-01-01 Thu> trailing note text\r\n"
    );
    for (raw, kind, error) in [
        ("<2026-02-30 Mon>", "deadline", "date"),
        ("<2026-12-07 Mon 25:00>", "plain", "time"),
        ("<2026-12-07 Mon 09:00-25:00>", "plain", "time"),
        ("<2026-12-07 Mon>--<2026-12-32 Thu>", "plain", "date"),
    ] {
        let stamp = node(&qs, "Timestamp", "raw", raw);
        assert_eq!(text(&qs, stamp, "kind"), kind);
        assert!(text(&qs, stamp, "timestampError").contains(error));
        assert!(!qs
            .iter()
            .any(|q| q.subject == *stamp && q.predicate.as_str() == format!("{NS}value")));
    }
    let good = node(&qs, "Timestamp", "raw", "<2026-12-07 Mon 09:00 +1w -2d>");
    typed(&qs, good, "value", "2026-12-07T09:00:00", "dateTime");
}

#[test]
fn an_unescaped_heading_ends_a_delimited_block() {
    let source =
        "#+BEGIN_SRC org\n,* escaped\n* New heading\nbody\n#+BEGIN_EXAMPLE\nunterminated at EOF";
    let qs = quads(&lift(&fixture(DOC, source), DOC, TRIG).unwrap());
    for (name, raw) in [
        ("SRC", "#+BEGIN_SRC org\n,* escaped\n"),
        ("EXAMPLE", "#+BEGIN_EXAMPLE\nunterminated at EOF"),
    ] {
        let b = node(&qs, "DelimitedBlock", "name", name);
        assert_eq!(cut(source, &qs, b), raw);
        assert_eq!(text(&qs, b, "raw"), raw);
    }
    let heading = node(&qs, "Heading", "text", "New heading");
    assert_eq!(cut(source, &qs, heading), "* New heading\n");
    assert_eq!(qs.iter().filter(|q| belongs(q, "Heading")).count(), 1);
}

#[test]
fn all_nonblank_source_characters_are_covered_by_block_ranges() {
    let source = concat!(
        "# Comment 🦀\r\n",
        "#+TITLE: Test\n",
        "before the heading\n\n",
        "* Heading :tag:\n",
        "SCHEDULED: <2026-01-01 Thu> with a note\n",
        ":PROPERTIES:\n:ID: test\n:END:\n",
        "- item with [[target][label]]\n  # nested comment\n  continued\n",
        "  - nested item\n",
        "#+BEGIN_SRC org\nraw\n",
        "** Nested heading\n",
        "DEADLINE: <2026-02-30 Mon>\n",
        "#+BEGIN_EXAMPLE\nraw at the end",
    );
    let qs = quads(&lift(&fixture(DOC, source), DOC, NQUADS).unwrap());
    let chars: Vec<_> = source.chars().collect();
    let mut covered = vec![false; chars.len()];
    for q in qs
        .iter()
        .filter(|q| q.predicate.as_str() == format!("{NS}startChar"))
    {
        let start = value(&q.object).parse::<usize>().unwrap();
        let end = text(&qs, &q.subject, "endChar").parse::<usize>().unwrap();
        assert!(start < end);
        covered[start..end].fill(true);
    }
    for (offset, (&c, covered)) in chars.iter().zip(covered).enumerate() {
        assert!(
            covered || c.is_whitespace(),
            "uncovered character {c:?} at {offset}"
        );
    }
    let comment = node(&qs, "Comment", "raw", "# Comment 🦀");
    assert_eq!(cut(source, &qs, comment), "# Comment 🦀\r\n");
    for name in ["SRC", "EXAMPLE"] {
        let b = node(&qs, "DelimitedBlock", "name", name);
        assert!(text(&qs, b, "blockError").contains("matching #+END_"));
    }
}

#[test]
fn checkbox_and_priority_cookies_follow_org_syntax() {
    let source = "* [#Z9] Not a cookie\n- [-] In progress\n- [X] Done\n- [ ] Open\n* [#27] Numeric\n* [#65] Out of range\n";
    let qs = quads(&lift(&fixture(DOC, source), DOC, NQUADS).unwrap());
    let item = node(&qs, "ListItem", "text", "In progress");
    assert_eq!(text(&qs, item, "checkboxState"), "partial");
    assert!(!qs
        .iter()
        .any(|q| q.subject == *item && q.predicate.as_str() == format!("{NS}checked")));
    node(&qs, "Heading", "text", "[#Z9] Not a cookie");
    node(&qs, "Heading", "text", "[#65] Out of range");
    let heading = node(&qs, "Heading", "text", "Numeric");
    assert_eq!(text(&qs, heading, "priority"), "27");
}

#[test]
fn a_bad_source_iri_only_echoes_a_short_prefix() {
    let src = format!("urn:bad:%{}private-tail", "x".repeat(1000));
    let error = lift(&fixture(DOC, ""), &src, NQUADS).unwrap_err();
    let Error::InvalidArgument { name, detail } = error else {
        panic!("expected a typed refusal for src");
    };
    assert_eq!(name, "src");
    assert!(detail.contains("urn:bad:%") && detail.contains("not a valid IRI"));
    assert!(!detail.contains("private-tail") && detail.chars().count() < 160);
}

#[test]
fn source_lines_are_bounded_even_for_blank_files() {
    use ikigai_org::lift::MAX_SOURCE_LINES;

    let source = "\n".repeat(MAX_SOURCE_BYTES);
    assert_invalid(
        lift(&fixture(DOC, source), DOC, NQUADS).unwrap_err(),
        "src",
        &format!("source exceeds {MAX_SOURCE_LINES} lines"),
    );

    let at_limit = "\n".repeat(MAX_SOURCE_LINES);
    let qs = quads(&lift(&fixture(DOC, at_limit), DOC, NQUADS).unwrap());
    let doc = node(&qs, "Document", "source", DOC);
    assert_eq!(text(&qs, doc, "lineCount"), MAX_SOURCE_LINES.to_string());
    assert_eq!(qs.iter().filter(|q| rdf_type(q)).count(), 1);
}

#[test]
fn stars_alone_are_a_paragraph() {
    let source = "before\n*****\nafter\n\n*Heading\n";
    let qs = quads(&lift(&fixture(DOC, source), DOC, NQUADS).unwrap());
    node(&qs, "Paragraph", "raw", "before\n*****\nafter");
    node(&qs, "Paragraph", "text", "*Heading");
    assert!(!qs.iter().any(|q| belongs(q, "Heading")));
}

#[test]
fn document_by_value_and_piped_content_are_lifted() {
    let kernel = compose(EndpointSpace::new());
    for args in [
        &[("src", "* Inline\n")][..],
        &[("content", "* Inline\n")][..],
    ] {
        let result = issue(&kernel, request(LIFT_IRI, args), &Capability::root()).unwrap();
        let qs = quads(&result);
        node(&qs, "Heading", "text", "Inline");
        assert!(!qs
            .iter()
            .any(|q| q.predicate.as_str() == format!("{NS}source")
                || q.predicate.as_str() == format!("{NS}path")));
        assert!(qs.iter().all(|q| q.graph_name.as_ref()
            == GraphNameRef::NamedNode(NamedNodeRef::new_unchecked("urn:org:doc:anonymous"))));
    }
}

/// A pipe fills the one required input of the Source action, so there must be exactly one.
#[test]
fn a_pipe_has_one_input_to_fill() {
    let kernel = compose(EndpointSpace::new());
    let contract = kernel
        .describe(&ikigai_core::Iri::parse(LIFT_IRI).unwrap())
        .unwrap();
    let required: Vec<_> = contract
        .action_specs()
        .into_iter()
        .filter(|a| a.verb == Verb::Source)
        .flat_map(|a| a.inputs)
        .filter(|i| i.required)
        .map(|i| i.name)
        .collect();
    assert_eq!(required, ["src"]);
}

#[test]
fn content_is_explicitly_by_value_even_when_it_looks_like_an_iri() {
    let kernel = compose(EndpointSpace::new());
    let result = issue(
        &kernel,
        request(LIFT_IRI, &[("content", "urn:example:text")]),
        &Capability::root(),
    )
    .unwrap();
    node(&quads(&result), "Paragraph", "raw", "urn:example:text");
    assert!(matches!(
        issue(
            &kernel,
            request(LIFT_IRI, &[("src", "urn:example:text")]),
            &Capability::root()
        ),
        Err(Error::Unresolved(_))
    ));
}

#[test]
fn action_listing_and_call_depend_on_the_declared_gate() {
    let no_grants = Capability::scoped([] as [&str; 0]);
    let current = compose(EndpointSpace::new());
    let list = |kernel: &Kernel| {
        String::from_utf8(
            issue(kernel, request("urn:kernel:actions", &[]), &no_grants)
                .unwrap()
                .bytes,
        )
        .unwrap()
    };
    assert!(!list(&current).contains(LIFT_IRI));
    assert!(matches!(
        issue(
            &current,
            request(LIFT_IRI, &[("src", "* Inline\n")]),
            &no_grants
        ),
        Err(Error::Denied(_))
    ));

    // Model the same action without its declared gate, to observe kernel selection.
    let unguarded = Kernel::new(Arc::new(
        EndpointSpace::new().bind(
            Exact::new(LIFT_IRI),
            FnEndpoint::new(LIFT_ID, |_: &Invocation<'_>| {
                Ok(Representation::new(ReprType::new("text/plain"), Vec::new()))
            })
            .with_description(
                Description::new(LIFT_ID)
                    .verb(Verb::Source)
                    .input(ikigai_core::ArgSpec::new("src"))
                    .output(NQUADS),
            ),
        ),
    ));
    assert!(list(&unguarded).contains(LIFT_IRI));
    issue(
        &unguarded,
        request(LIFT_IRI, &[("src", "* Inline\n")]),
        &no_grants,
    )
    .unwrap();
}
