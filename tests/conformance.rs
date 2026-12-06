//! The module recipe as one test: `ikigai-conformance` walks the two endpoints
//! [`ikigai_org::space`] binds — `org-agenda` at `urn:org:agenda` and
//! `org-agenda-period` at `urn:org:agenda:{period}` — and reports every violation at once.
//!
//! ## The fixture is a file space, because the agenda reads through the kernel
//!
//! `urn:org:agenda:*` never opens a file: it `inv.source`s the org-file IRIs the
//! host hands it (the real host binds `urn:orgfile:{path}` to an `ikigai-fs`
//! `FileEndpoint` jailed to the org directory). So the kernel under test is the
//! agenda space over an in-memory [`OrgFile`] at the same grammar, holding one
//! org file with every property the faces render (an `:ID:`, a location, a join
//! link, alerts, a repeater, an all-day stamp), counting its reads. It is walked
//! as a module endpoint too (the suite walks everything bound), so it conforms
//! itself. Two walks, because the host decides how the files are served:
//!
//! - **cacheable** ([`conforms`]): the file is `.cacheable()` under a golden
//!   thread, as `ikigai_fs::cacheable_space` serves one. The agenda inherits
//!   that thread through the sub-resolution and is declared `cacheable`, so the
//!   suite holds it to a real cache hit with a thread besides its own name — the
//!   golden-thread promise the crate docs make. The fixture names the thread of
//!   its STATE (`urn:conformance:store:calendar.org`), not its own IRI: since
//!   core 0.1.73 the kernel hangs every cacheable read on its own name already,
//!   so a Source-only fixture threading only that name is indistinguishable from
//!   one that names nothing, and `CACHEABLE` reports it (conformance 0.5.0).
//!   `ikigai-fs` itself may thread its own IRI because it declares the `Sink` and
//!   `Delete` whose auto-cut fires on that name; the fixture has no write, so its
//!   "watcher" (the tests' `cut`) cuts the state thread instead.
//! - **live** ([`a_live_file_space_leaves_the_agenda_live`]): the file is served
//!   uncacheable, which is what the host mounts today. The effective expiry is
//!   the least cacheable part's, so the agenda is live too — correct, and the
//!   test shows the exact finding `cacheable` would cost over this space.
//!
//! The kernel carries a [`FixedClock`]: a relative period (`today`, `week`) reads
//! the date from the kernel's clock, so the walk over `urn:org:agenda` (bare =
//! week) is deterministic and its `Expiry::At` deadline is honored.
//!
//! ## What the suite cannot hold and this file pins by hand
//!
//! - **Edit + cut recomputes; no cut serves stale**
//!   ([`an_edit_needs_a_cut_and_a_cut_recomputes`]), with the read counter —
//!   the suite's second resolution IS the cache hit, so it never sees a
//!   recomputation (its PENDING #64).
//! - **A relative period is cached until local midnight, an absolute one
//!   outright, and a clockless kernel caches nothing relative**
//!   ([`a_relative_period_expires_at_local_midnight`],
//!   [`a_clockless_kernel_serves_relative_periods_live`]): the clock is core's
//!   thread for time, and the suite has no declaration for "cacheable until".
//! - **Declared outputs are the media types served, both directions, driven
//!   from `as`'s `one_of`** ([`declared_outputs_are_the_media_types_served`]):
//!   the suite compares only RDF faces, and only once they are declared — the
//!   Turtle face went unprobed for six releases because `as=text/turtle` was
//!   served without being an output (PENDING #11/#31/#79).
//! - **The capability gate is the HOST's file space's, not this module's**
//!   ([`the_file_gate_is_the_hosts_and_passes_through_typed`]): both agenda doors
//!   declare no `requires` because it cannot know what the host's file space
//!   enforces (`urn:cap:fs:read:*` for `ikigai-fs`); the gate is reached through
//!   `inv.source`, and the typed `Denied` passes through unwrapped. ENFORCED
//!   cannot see a gate in a sub-resolution (PENDING #21/#29/#32); the test shows
//!   the over-offer finding a gated fixture produces, which is a true statement
//!   about the composed host that this crate alone cannot fix.
//! - **The fixture ids are the description ids**
//!   ([`the_fixture_ids_are_the_description_ids`]): a `Fixture` that matches no
//!   description is silently inert (PENDING #57).
//!
//! ## The space is host-named
//!
//! [`ikigai_org::space`] takes the org-file IRIs it reads, so its doors serve
//! whatever the host handed it: it is instance-built, and only the host knows
//! which instance it passed in. Every walk declares it with
//! `Suite::host_named_space`, and `SPACE-NAME` holds it to claiming no name.
//!
//! ## REQUIRED runs and has nothing to drop
//!
//! Conformance 0.8.0's `REQUIRED` (unchanged through 0.10.0) drops each required BY-VALUE input without a
//! default and expects a typed refusal. Here there is none: `period` and the
//! fixture's `path` are template bindings, `as` carries a default (which makes it
//! optional), and `q` is optional. So the check is vacuous for this crate, not
//! passed, and [`required_has_nothing_to_drop`] says so in a way that goes red
//! the day an action gains such an input, which is when `REQUIRED` starts to hold
//! something and that test should go.
//!
//! ## BODIES compares, BODY-INPUTS has nothing to probe
//!
//! Conformance 0.12.1's `BODIES` invokes each deterministic `Source`'s `invoke`
//! and `invoke_body` directly in the module space, so every walk hands it the
//! very `Arc` the kernel was built from (`Suite::body_space`). Over a cacheable
//! file space it compares the file and the absolute period, and leaves the
//! current week (expires at local midnight) unprobed with its own reason;
//! [`conforms`] pins exactly that. `BODY-INPUTS` probes arguments declared
//! `reads_body`, and no argument here is: the agenda reads its files through
//! `inv.source`, not `content_body`. So no content store is wired.
//!
//! No opt-outs, no module namespace (the Turtle face uses `ical:` and three
//! `ik:` terms `ikigai-vocab` defines), NAMES runs (both agenda ids are kebab-case).
//! No `Suite::own`: this is not a composing host, and the one endpoint beside
//! the module is the test's own fixture, walked on purpose so it conforms too.

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use chrono::{Duration, Local, NaiveDateTime, NaiveTime, TimeZone, Utc};
use ikigai_conformance::{rdf, Check, Fixture, Report, Suite};
use ikigai_core::{
    ArgRef, ArgSpec, Capability, Clock, Description, Endpoint, EndpointSpace, Error, Expiry,
    Fallback, FixedClock, InputSource, Invocation, Iri, Kernel, ReprType, Representation, Request,
    Result, Scope, Time, UriTemplate, Verb,
};

/// The default-week agenda's description id.
const AGENDA: &str = "org-agenda";
/// The explicit-period agenda's description id.
const AGENDA_PERIOD: &str = "org-agenda-period";
/// The fixture file space's description id.
const ORGFILE: &str = "orgfile";

/// The one org file the fixture serves, and the IRI the agenda reads it at.
const FILE: &str = "calendar.org";
const FILE_IRI: &str = "urn:orgfile:calendar.org";
/// The golden thread a cacheable read of the file declares: its state's, which
/// is what a watcher cuts when the file changes on disk.
const FILE_STATE: &str = "urn:conformance:store:calendar.org";

/// An absolute period covering the fixture's events: a function of the file
/// alone, so the walk over the template entry does not depend on the clock.
const ABSOLUTE: &str = "2026-07";

const AGENDA_IRI: &str = "urn:org:agenda";
const ABSOLUTE_IRI: &str = "urn:org:agenda:2026-07";
const TODAY_IRI: &str = "urn:org:agenda:today";

/// What the real host's file space enforces (`ikigai-fs`'s read scope), for the
/// gated variant of the fixture.
const FS_READ: &str = "urn:cap:fs:read:*";

const XSD_STRING: &str = "http://www.w3.org/2001/XMLSchema#string";
const ICAL: &str = "http://www.w3.org/2002/12/cal/ical#";
const IK: &str = "https://ikigai-rs.dev/ns#";

/// The fixture org file: every property the faces render, in both drawer
/// positions Emacs produces.
const ORG: &str = "\
#+TITLE: Calendar

* Dinner with the Hendersons
  :PROPERTIES:
  :ID:       dinner-2026-07-11
  :LOCATION: Chez Panisse
  :END:
  :ALERT: 1h 1d
  <2026-07-11 Sat 19:00-21:00>

* Trash & recycling out
  <2026-07-03 Fri 07:00 +1w>

* Standup
  SCHEDULED: <2026-07-15 Wed 09:00-09:15>
  :PROPERTIES:
  :URL: https://us06web.zoom.us/j/1234
  :END:

* Independence Day
  <2026-07-04 Sat>
";

/// The entry an edit appends, to prove recomputation by content.
const EDIT: &str = "\n* Board game night\n  <2026-07-20 Mon 19:00-22:00>\n";

/// The kernel's instant for every clocked test: noon UTC on a Wednesday inside
/// the fixture's month, so the local date is 2026-07-15 in every zone within
/// twelve hours of UTC and `week` lands on the fixture's events.
fn noon() -> u64 {
    u64::try_from(
        Utc.with_ymd_and_hms(2026, 7, 15, 12, 0, 0)
            .single()
            .expect("a real instant")
            .timestamp_millis(),
    )
    .expect("after the epoch")
}

/// An in-memory org file at `urn:orgfile:{path}`: what the host's `ikigai-fs`
/// mount serves, without a filesystem. `cacheable` selects between the two ways
/// a host can mount it; `gate` adds the read scope the real mount declares, so
/// the kernel refuses an ungranted reader before this endpoint runs.
struct OrgFile {
    text: Mutex<String>,
    reads: AtomicUsize,
    cacheable: bool,
    gate: Option<&'static str>,
}

impl OrgFile {
    fn new(cacheable: bool, gate: Option<&'static str>) -> Arc<OrgFile> {
        Arc::new(OrgFile {
            text: Mutex::new(ORG.to_string()),
            reads: AtomicUsize::new(0),
            cacheable,
            gate,
        })
    }

    fn reads(&self) -> usize {
        self.reads.load(Ordering::SeqCst)
    }

    fn append(&self, text: &str) {
        self.text.lock().expect("text lock").push_str(text);
    }
}

#[async_trait::async_trait]
impl Endpoint for OrgFile {
    async fn invoke(&self, inv: &Invocation<'_>) -> Result<Representation> {
        let path = inv.bindings.get("path").unwrap_or_default();
        if path != FILE {
            return Err(Error::NotFound(format!("urn:orgfile:{path}")));
        }
        self.reads.fetch_add(1, Ordering::SeqCst);
        let text = self.text.lock().expect("text lock").clone();
        let repr = Representation::new(ReprType::new("text/plain"), text.into_bytes());
        Ok(if self.cacheable {
            repr.cacheable().depends_on(FILE_STATE)
        } else {
            repr
        })
    }

    fn name(&self) -> &str {
        ORGFILE
    }

    fn describe(&self) -> Description {
        let description = Description::new(ORGFILE)
            .summary("an org file, in memory (the conformance fixture)")
            .verb(Verb::Source)
            .input(ArgSpec::new("path").binding().class(XSD_STRING))
            .output("text/plain");
        match self.gate {
            Some(scope) => description.requires(scope),
            None => description,
        }
    }
}

/// The kernel under test: the agenda space over one fixture file, with or
/// without a clock. `org` is the very space the kernel serves, kept so the
/// suite can declare it host-named; `root` is the very `Arc` the kernel was
/// built from, kept so `BODIES` can invoke the endpoints in it directly.
struct Agenda {
    kernel: Kernel,
    file: Arc<OrgFile>,
    org: Arc<EndpointSpace>,
    root: Arc<Fallback>,
}

impl Agenda {
    fn new(file: Arc<OrgFile>, clock: Option<u64>) -> Agenda {
        let files = EndpointSpace::new().bind_arc(
            UriTemplate::parse("urn:orgfile:{path}").expect("a valid template"),
            file.clone(),
        );
        let org = Arc::new(ikigai_org::space(vec![FILE_IRI.to_string()]));
        let root = Arc::new(Fallback::new(vec![Arc::new(files), org.clone()]));
        let mut kernel = Kernel::new(root.clone());
        if let Some(millis) = clock {
            kernel = kernel.with_clock(Arc::new(FixedClock::at(millis)));
        }
        Agenda {
            kernel,
            file,
            org,
            root,
        }
    }

    /// The host's golden-thread-ready shape: a cacheable file space and a clock.
    fn cacheable() -> Agenda {
        Agenda::new(OrgFile::new(true, None), Some(noon()))
    }

    fn issue(&self, request: Request, capability: &Capability) -> Result<Representation> {
        futures::executor::block_on(self.kernel.issue(request, capability))
    }

    fn resolve(&self, request: Request) -> Representation {
        self.issue(request, &Capability::root())
            .unwrap_or_else(|e| panic!("resolution failed: {e}"))
    }

    fn text(&self, request: Request) -> String {
        String::from_utf8(self.resolve(request).bytes).expect("UTF-8")
    }

    fn is_cached(&self, request: &Request) -> bool {
        self.kernel.is_cached(request, &Capability::root())
    }
}

fn request(verb: Verb, iri: &str, args: &[(&str, &str)]) -> Request {
    let mut request = Request::new(verb, Iri::parse(iri).expect("a valid IRI"));
    for (name, value) in args {
        request = request.with_arg(*name, ArgRef::Inline(value.as_bytes().to_vec()));
    }
    request
}

fn source(iri: &str) -> Request {
    request(Verb::Source, iri, &[])
}

/// The suite, configured for this module: the fixture file bound by name (the
/// derived `x` names no file), an absolute period for the template entry, and
/// the agenda's space declared host-named (it is built from the files it is
/// handed), and the kernel's own root for `BODIES` (without it every action
/// is unprobed, not compared).
fn suite(agenda: &Agenda) -> Suite {
    Suite::new()
        .body_space(agenda.root.clone())
        .fixture(Fixture::new(ORGFILE, Verb::Source).binding("path", FILE))
        .fixture(Fixture::new(AGENDA_PERIOD, Verb::Source).binding("period", ABSOLUTE))
        .host_named_space("ikigai_org::space(files)", agenda.org.clone())
}

/// The walk saw the agenda and the fixture, three actions (the agenda's two
/// entries, the file's one), and skipped no checks, including `DATATYPES`
/// and `FAILURES` (enabled by default in 0.11.0). A second endpoint bound by
/// `space()` without a line here would be held to a weaker standard.
fn assert_shape(report: &Report) {
    assert_eq!(
        report.endpoints, 3,
        "two agenda doors + the fixture file: {report}"
    );
    assert_eq!(
        report.actions, 3,
        "Source at urn:org:agenda, at urn:org:agenda:{{period}}, and on the file: {report}"
    );
    assert_eq!(
        report.checks.skipped().collect::<Vec<_>>(),
        Vec::<Check>::new(),
        "every check runs, including DATATYPES and FAILURES: {report}"
    );
}

/// The findings as (endpoint, verb, check), for pinning exact lists.
fn findings(report: &Report) -> Vec<(&str, Option<Verb>, Check)> {
    report
        .findings
        .iter()
        .map(|f| (f.endpoint.as_str(), f.verb, f.check))
        .collect()
}

#[test]
fn conforms() {
    let agenda = Agenda::cacheable();
    let report = suite(&agenda)
        .cacheable(AGENDA)
        .cacheable(AGENDA_PERIOD)
        .cacheable(ORGFILE)
        .run_blocking(&agenda.kernel);
    // Printed even when clean (`--nocapture`): the report is the record.
    eprintln!("[cacheable file space]\n{report}");
    assert!(report.is_clean(), "{report}");
    assert_shape(&report);
    // BODIES compares every deterministic answer over a cacheable file space.
    // The one it leaves is `urn:org:agenda`'s current-week answer, which
    // expires at local midnight (`Expiry::At`): two independent calls cannot
    // prove agreement across that boundary, so the suite reports it unprobed
    // with its own reason. Pinned exactly, so the absolute period and the file
    // stay compared, and if `body_space` falls off `suite()` this goes red
    // (three unprobed, "module space is unavailable") instead of staying green.
    assert_eq!(
        report
            .unprobed
            .iter()
            .map(|u| (u.endpoint.as_str(), u.verb, u.check))
            .collect::<Vec<_>>(),
        [(AGENDA, Verb::Source, Check::Bodies)],
        "{report}"
    );
    assert!(
        report.unprobed[0].reason.contains("time-varying"),
        "{report}"
    );

    // The footprint: the file was read under root once (the cache probe's first
    // resolution; its second was the hit) and once under ENFORCED's no-grants
    // capability (a different cache key). Both agenda entries — each resolved
    // twice under root and once under no grants — hit the cached file every
    // time. Six agenda resolutions, zero file reads: that is the golden thread
    // working, and this number is what changes if it stops. Conformance 0.9.0's
    // RECOMPUTE cuts the declared threads and re-resolves 24 times per action
    // (it recomputes on purpose), which adds 52 reads: 2 + 52 = 54.
    // Conformance 0.12.1's BODIES keeps the baseline authority for bounded
    // requests. It adds the file's two direct calls and one file re-read after
    // cutting the cached file before the bounded probe: 54 + 3 = 57.
    assert_eq!(
        agenda.file.reads(),
        57,
        "2 reads from the cache and ENFORCED probes (one under root, one under no grants), 52 from RECOMPUTE's deliberate cuts, and 3 from BODIES' direct calls and bounded requests"
    );
}

/// The host's current mount: `urn:orgfile:{path}` on an `ikigai-fs`
/// `FileEndpoint` that is NOT `.cacheable()`. The walk is clean without a
/// declaration — the agenda's effective expiry is the file's, `Always` — and
/// declaring `cacheable` over this space is exactly the red line the suite
/// exists for (README: "that silent downgrade ... declared, it is a red test").
#[test]
fn a_live_file_space_leaves_the_agenda_live() {
    let agenda = Agenda::new(OrgFile::new(false, None), Some(noon()));
    let report = suite(&agenda).run_blocking(&agenda.kernel);
    eprintln!("[live file space]\n{report}");
    assert!(report.is_clean(), "{report}");
    assert_shape(&report);

    let before = agenda.file.reads();
    let first = agenda.resolve(source(ABSOLUTE_IRI));
    let second = agenda.resolve(source(ABSOLUTE_IRI));
    assert_eq!(first.expiry, Expiry::Always, "live file, live agenda");
    assert_eq!(first.bytes, second.bytes);
    assert!(!agenda.is_cached(&source(ABSOLUTE_IRI)));
    assert_eq!(
        agenda.file.reads(),
        before + 2,
        "every agenda read re-reads a live file"
    );

    // Declared cacheable over a live file space: one finding per agenda entry,
    // naming the declaration, and nothing else.
    let report = suite(&agenda)
        .cacheable(AGENDA)
        .cacheable(AGENDA_PERIOD)
        .run_blocking(&agenda.kernel);
    eprintln!("[live file space, org-agenda declared cacheable]\n{report}");
    assert_eq!(
        findings(&report),
        [
            (AGENDA, Some(Verb::Source), Check::Cacheable),
            (AGENDA_PERIOD, Some(Verb::Source), Check::Cacheable),
        ],
        "{report}"
    );
    assert!(
        report
            .findings
            .iter()
            .all(|f| f.detail.contains("declared cacheable")),
        "{report}"
    );
}

/// The cache contract, with the read counter the suite lacks: an absolute
/// period is served from the cache under the file's thread (and its own name's,
/// nothing foreign); editing the
/// file without cutting serves the OLD agenda (stale by design — a host that
/// caches its files must cut on change, as `ikigai-fs`'s Sink and the
/// filesystem watcher do); cutting recomputes from the edited file.
#[test]
fn an_edit_needs_a_cut_and_a_cut_recomputes() {
    let agenda = Agenda::cacheable();

    let first = agenda.resolve(source(ABSOLUTE_IRI));
    let text = String::from_utf8(first.bytes.clone()).expect("UTF-8");
    assert!(text.contains("Dinner with the Hendersons"), "{text}");
    assert!(!text.contains("Board game night"), "{text}");
    assert_eq!(
        first.expiry,
        Expiry::Never,
        "absolute: a function of the file"
    );
    // Since core 0.1.73 a cacheable answer also hangs on its own name's thread,
    // so that one is set aside. What remains is the file's: its state thread and
    // the file read's own name, which the kernel hung it on and the
    // sub-resolution carried up. Anything else is foreign.
    let threads: BTreeSet<String> = first
        .threads()
        .iter()
        .map(|t| t.to_string())
        .filter(|t| t != ABSOLUTE_IRI)
        .collect();
    assert_eq!(
        threads,
        BTreeSet::from([FILE_STATE.to_string(), FILE_IRI.to_string()]),
        "cached under the file's threads and its own name's, no other"
    );
    assert!(agenda.is_cached(&source(ABSOLUTE_IRI)));
    assert_eq!(agenda.file.reads(), 1);

    // Edit without a cut: the cache answers, the file is not read, the new
    // event is not there.
    agenda.file.append(EDIT);
    let stale = agenda.resolve(source(ABSOLUTE_IRI));
    assert_eq!(
        stale.bytes, first.bytes,
        "no cut: the cached agenda is served"
    );
    assert_eq!(agenda.file.reads(), 1, "no cut: the file was not re-read");

    // Cut the file's state thread (what a watcher does when the file changes):
    // the next read recomputes from the edited file.
    agenda.kernel.cut(FILE_STATE);
    assert!(
        !agenda.is_cached(&source(ABSOLUTE_IRI)),
        "the cut evicted it"
    );
    let fresh = agenda.text(source(ABSOLUTE_IRI));
    assert!(fresh.contains("Board game night"), "{fresh}");
    assert_eq!(agenda.file.reads(), 2, "the cut forced one recomputation");
    assert!(
        agenda.is_cached(&source(ABSOLUTE_IRI)),
        "and it is cached again"
    );

    // The Turtle face is a separate request identity, computed on its own under
    // the same thread, and sees the edit too — from the file the recomputation
    // just re-cached, not from a third read.
    let ttl = agenda.text(request(
        Verb::Source,
        ABSOLUTE_IRI,
        &[("as", "text/turtle")],
    ));
    assert!(ttl.contains("Board game night"), "{ttl}");
    assert_eq!(
        agenda.file.reads(),
        2,
        "the file was cached again by the recomputation"
    );
}

/// A relative period is a function of today as well as the file, and today is
/// the KERNEL's clock: under a fixed clock the window is that clock's local
/// date, and the result is cacheable until the next local midnight — the
/// instant every relative window computed from that date stops being true.
#[test]
fn a_relative_period_expires_at_local_midnight() {
    struct TestClock(AtomicU64);

    impl Clock for TestClock {
        fn now(&self) -> Time {
            Time::from_millis(self.0.load(Ordering::SeqCst))
        }
    }

    let clock = Arc::new(TestClock(AtomicU64::new(noon())));
    let mut agenda = Agenda::new(OrgFile::new(true, None), None);
    agenda.kernel = agenda.kernel.with_clock(clock.clone());
    let today = Local
        .timestamp_millis_opt(i64::try_from(noon()).expect("fits"))
        .single()
        .expect("a real instant")
        .date_naive();
    let midnight = Local
        .from_local_datetime(&NaiveDateTime::new(
            today + Duration::days(1),
            NaiveTime::from_hms_opt(0, 0, 0).expect("midnight"),
        ))
        .earliest()
        .expect("this zone has a midnight tomorrow");
    let deadline = Time::from_millis(u64::try_from(midnight.timestamp_millis()).expect("fits"));

    let text = agenda.text(source(TODAY_IRI));
    assert!(
        text.starts_with(&format!("org agenda — {today}\n")),
        "today is the kernel clock's local date: {text}"
    );
    let repr = agenda.resolve(source(TODAY_IRI));
    assert_eq!(
        repr.expiry,
        Expiry::At(deadline),
        "cacheable until the next local midnight, and no later"
    );
    assert!(
        repr.threads().iter().any(|t| t.to_string() == FILE_STATE),
        "and still under the file's state thread"
    );
    assert!(
        agenda.is_cached(&source(TODAY_IRI)),
        "the clock is before the deadline"
    );

    // Bare = week: relative too, same deadline.
    let week = agenda.resolve(source(AGENDA_IRI));
    assert_eq!(week.expiry, Expiry::At(deadline));
    let text = String::from_utf8(week.bytes).expect("UTF-8");
    assert!(text.contains("Standup"), "the week of the clock: {text}");

    // A month NAME is relative (July of the clock's year); YYYY-MM is not.
    assert_eq!(
        agenda.resolve(source("urn:org:agenda:july")).expiry,
        Expiry::At(deadline)
    );
    assert_eq!(agenda.resolve(source(ABSOLUTE_IRI)).expiry, Expiry::Never);
    assert_eq!(
        agenda
            .resolve(source("urn:org:agenda:2026-07-01..2026-07-31"))
            .expiry,
        Expiry::Never
    );

    let request = source(TODAY_IRI);
    clock.0.store(deadline.as_millis() - 1, Ordering::SeqCst);
    assert!(agenda.is_cached(&request));
    assert_eq!(agenda.resolve(request.clone()).bytes, repr.bytes);

    clock.0.store(deadline.as_millis() + 1, Ordering::SeqCst);
    assert!(!agenda.is_cached(&request));
    let after = agenda.text(request.clone());
    let tomorrow = today + Duration::days(1);
    assert!(after.starts_with(&format!("org agenda — {tomorrow}\n")));
    assert!(agenda.is_cached(&request));
    assert!(agenda.is_cached(&source(ABSOLUTE_IRI)));
}

#[test]
fn a_pinned_today_is_cached_even_after_its_local_midnight() {
    let pinned = noon();
    // The kernel judges expiry a week after the pinned day's midnight.
    let agenda = Agenda::new(OrgFile::new(true, None), Some(pinned + 7 * 86_400_000));
    let scope = Scope::empty().with_named_at(
        Iri::parse("urn:test:as-of").unwrap(),
        Arc::new(EndpointSpace::new()),
        Arc::new(FixedClock::at(pinned)),
    );
    let cap = Capability::root();
    let request = source(TODAY_IRI);
    let read = || {
        futures::executor::block_on(agenda.kernel.issue_in(request.clone(), &cap, scope.clone()))
            .unwrap()
    };
    let today = Local
        .timestamp_millis_opt(i64::try_from(pinned).unwrap())
        .single()
        .unwrap()
        .date_naive();

    let first = read();
    assert!(first
        .bytes
        .starts_with(format!("org agenda — {today}\n").as_bytes()));
    assert_eq!(first.expiry, Expiry::Never);
    assert!(agenda.kernel.is_cached_in(&request, &cap, &scope));
    assert_eq!(read().bytes, first.bytes);
}

/// Without a kernel clock the date comes from the wall clock, and a relative
/// result is not cached at all: there is no clock to expire it against, and a
/// wall-clock window cached forever would be wrong tomorrow. Absolute periods
/// need no clock and cache as before.
#[test]
fn a_clockless_kernel_serves_relative_periods_live() {
    let agenda = Agenda::new(OrgFile::new(true, None), None);

    let before = agenda.file.reads();
    let first = agenda.resolve(source(TODAY_IRI));
    assert!(String::from_utf8(first.bytes)
        .expect("UTF-8")
        .starts_with("org agenda — "));
    assert_eq!(first.expiry, Expiry::Always, "no clock: not cached");
    agenda.resolve(source(TODAY_IRI));
    assert!(!agenda.is_cached(&source(TODAY_IRI)));
    assert_eq!(
        agenda.file.reads(),
        before + 1,
        "the file itself is cached under its thread (`Never` needs no clock); only the \
         agenda recomputes"
    );

    let absolute = agenda.resolve(source(ABSOLUTE_IRI));
    assert_eq!(absolute.expiry, Expiry::Never, "absolute: no clock needed");
    assert!(agenda.is_cached(&source(ABSOLUTE_IRI)));
}

/// What `ikigai-conformance` 0.1.0 does not check (PENDING #11/#31/#79): a
/// declared output that is not an RDF face is never compared with what the
/// action serves, and a face served only under `as=` is never probed unless
/// declared. Both directions, by hand, at both patterns: with `as` omitted the
/// served type is a declared output, and `as`'s `one_of` IS the list of faces —
/// every value serves its own type, and every declared output is one of them.
#[test]
fn declared_outputs_are_the_media_types_served() {
    let agenda = Agenda::cacheable();
    for iri in [AGENDA_IRI, ABSOLUTE_IRI] {
        let description = agenda
            .kernel
            .describe(&Iri::parse(iri).expect("a valid IRI"))
            .unwrap_or_else(|| panic!("{iri} describes itself"));
        let spec = description
            .action_specs()
            .into_iter()
            .find(|a| a.verb == Verb::Source)
            .expect("Source is declared");
        let declared: BTreeSet<String> = spec
            .outputs
            .iter()
            .map(|o| rdf::bare_media_type(o))
            .collect();
        let faces: BTreeSet<String> = spec
            .inputs
            .iter()
            .find(|i| i.name == "as")
            .expect("`as` is declared")
            .one_of
            .iter()
            .cloned()
            .collect();
        assert_eq!(faces, declared, "{iri}: `as` lists exactly the outputs");

        let served = agenda.resolve(source(iri));
        let got = rdf::bare_media_type(&served.repr_type.media_type);
        assert_eq!(got, "text/plain", "{iri}: the default face");
        assert!(declared.contains(&got));

        for face in &faces {
            let served = agenda.resolve(request(Verb::Source, iri, &[("as", face)]));
            assert_eq!(
                rdf::bare_media_type(&served.repr_type.media_type),
                *face,
                "{iri} as={face}"
            );
        }
    }
}

/// The Turtle face, by hand and in full: parses, skolemized under
/// `urn:event:{uid}`, every term either `ical:` or one of the three `ik:`
/// properties `ikigai-vocab` defines, and every property the fixture carries
/// is on the graph. The suite's SKOLEM-RDF and VOCABULARY hold the first three
/// over the walk's minimal call; this pins the fourth.
#[test]
fn the_turtle_face_is_the_calendar_event_graph() {
    let agenda = Agenda::cacheable();
    let repr = agenda.resolve(request(
        Verb::Source,
        ABSOLUTE_IRI,
        &[("as", "text/turtle")],
    ));
    let ttl = String::from_utf8(repr.bytes.clone()).expect("UTF-8");
    let triples = rdf::parse(&repr.repr_type.media_type, &repr.bytes)
        .unwrap_or_else(|e| panic!("the Turtle face parses: {e}\n{ttl}"));
    assert!(
        triples.len() > 20,
        "a real graph, not an empty one (PENDING #26)"
    );
    assert!(rdf::blank_nodes(&triples).is_empty(), "skolemized:\n{ttl}");
    for triple in &triples {
        let subject = triple.subject.to_string();
        assert!(
            subject.starts_with("<urn:event:"),
            "every subject is a skolem event IRI: {subject}"
        );
    }
    let terms = rdf::terms(&triples);
    for term in &terms {
        assert!(rdf::is_defined(term, &[]), "`{term}` is nobody's");
        assert!(
            term.starts_with(ICAL) || term.starts_with(IK) || term.ends_with("#type"),
            "the calendar vocabulary only: {term}"
        );
    }
    for ik in ["calendar", "allDay", "alert"] {
        assert!(
            terms.contains(&format!("{IK}{ik}")),
            "ik:{ik} is on the graph"
        );
    }

    // The properties, as urn:personal:calendar reads them back.
    assert!(
        ttl.contains("<urn:event:dinner-2026-07-11> a ical:Vevent"),
        "{ttl}"
    );
    assert!(ttl.contains("ical:location \"Chez Panisse\""), "{ttl}");
    assert!(
        ttl.contains("ik:alert 60") && ttl.contains("ik:alert 1440"),
        "{ttl}"
    );
    assert!(ttl.contains("ik:allDay true"), "{ttl}");
    assert!(
        ttl.contains("ical:description \"https://us06web.zoom.us/j/1234\""),
        "the :URL: below SCHEDULED: is the entry's:\n{ttl}"
    );
    assert!(ttl.contains("ik:calendar \"calendar.org\""), "{ttl}");
    assert!(
        ttl.contains("<urn:event:org-") && ttl.contains("-2026-07-10>"),
        "a repeater occurrence is date-suffixed:\n{ttl}"
    );
}

/// The capability gate is the host's file space's, reached through
/// `inv.source`. Neither agenda door declares a scope of its own (it cannot name what
/// the host mounts), so under no grants against a gated file space the refusal
/// is the FILE's — and it reaches the caller as the typed `Denied` the kernel
/// raised, never flattened into an endpoint error. The suite cannot see a gate
/// in a sub-resolution; walked over a gated fixture it reports the over-offer,
/// which is the true shape of the composed host and is recorded here rather
/// than declared away (this crate cannot know the scope to declare).
#[test]
fn the_file_gate_is_the_hosts_and_passes_through_typed() {
    let agenda = Agenda::new(OrgFile::new(true, Some(FS_READ)), Some(noon()));
    let none = Capability::scoped(Vec::<String>::new());
    match agenda.issue(source(ABSOLUTE_IRI), &none) {
        Err(Error::Denied(msg)) => assert!(msg.contains(FS_READ), "the file's scope: {msg}"),
        other => panic!("expected the file space's typed Denied, got {other:?}"),
    }
    assert_eq!(
        agenda.file.reads(),
        0,
        "refused before the file endpoint ran"
    );
    let granted = Capability::scoped([FS_READ]);
    let text = String::from_utf8(
        agenda
            .issue(source(ABSOLUTE_IRI), &granted)
            .expect("a reader with the file scope")
            .bytes,
    )
    .expect("UTF-8");
    assert!(text.contains("Dinner with the Hendersons"), "{text}");

    let report = suite(&agenda).run_blocking(&agenda.kernel);
    eprintln!("[gated file space]\n{report}");
    assert_eq!(
        findings(&report),
        [
            (AGENDA, Some(Verb::Source), Check::Enforced),
            (AGENDA_PERIOD, Some(Verb::Source), Check::Enforced),
        ],
        "the agenda over-offers by exactly the file's scope, at both patterns, and BODIES retains root authority: {report}"
    );
    assert!(
        report
            .findings
            .iter()
            .all(|f| f.detail.contains("declares no capability") && f.detail.contains(FS_READ)),
        "{report}"
    );
    // Since conformance 0.12.1, bounded BODIES probes retain the baseline's
    // root authority, so they reach the budget without an unrelated file denial.
}

/// `Fixture::new(id, …)` is looked up by description id; an id that matches no
/// description is silently unused. The ids this file uses are held to what the
/// kernel serves at every pattern.
#[test]
fn the_fixture_ids_are_the_description_ids() {
    let agenda = Agenda::cacheable();
    for (iri, id) in [
        (AGENDA_IRI, AGENDA),
        (ABSOLUTE_IRI, AGENDA_PERIOD),
        (FILE_IRI, ORGFILE),
    ] {
        let description = agenda
            .kernel
            .describe(&Iri::parse(iri).expect("a valid IRI"))
            .unwrap_or_else(|| panic!("{iri} describes itself"));
        assert_eq!(description.id, id, "{iri}");
    }
}

/// `REQUIRED` is vacuous here, and this pins why rather than letting a clean
/// report imply it held something: no action the walk reaches declares a
/// required by-value input without a default (the inputs it would drop). When
/// one is added, this goes red, and the right fix is to delete this test, since
/// `REQUIRED` in [`conforms`] then holds the new input to a typed refusal.
#[test]
fn required_has_nothing_to_drop() {
    let agenda = Agenda::cacheable();
    for iri in [AGENDA_IRI, ABSOLUTE_IRI, FILE_IRI] {
        let description = agenda
            .kernel
            .describe(&Iri::parse(iri).expect("a valid IRI"))
            .unwrap_or_else(|| panic!("{iri} describes itself"));
        for spec in description.action_specs() {
            let droppable: Vec<&str> = spec
                .inputs
                .iter()
                .filter(|i| i.required && i.source == InputSource::Argument && i.default.is_none())
                .map(|i| i.name.as_str())
                .collect();
            assert!(
                droppable.is_empty(),
                "{iri} {:?} declares required by-value input(s) {droppable:?}: REQUIRED now \
                 probes them, so delete this test",
                spec.verb
            );
        }
    }
}

/// Each agenda door must be independently selectable in an arrangement.
#[test]
fn agenda_doors_have_distinct_stable_ids() {
    let agenda = Agenda::cacheable();
    let mut ids = BTreeSet::new();
    for (iri, expected) in [
        (AGENDA_IRI, "org-agenda"),
        (ABSOLUTE_IRI, "org-agenda-period"),
        (TODAY_IRI, "org-agenda-period"),
    ] {
        let description = agenda.kernel.describe(&Iri::parse(iri).unwrap()).unwrap();
        assert_eq!(description.id, expected, "{iri}");
        description.validate().expect("an IRI-safe endpoint id");
        ids.insert(description.id);
    }
    assert_eq!(
        ids.len(),
        2,
        "the two doors bound in one kernel have distinct ids"
    );
}
