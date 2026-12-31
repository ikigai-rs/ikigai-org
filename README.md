# ikigai-org

The org-mode agenda, [TODO entries](#todo-entries), and [document structure](#document-structure) as ikigai ROC resources. `urn:org:agenda:{period}` (today ·
tomorrow · week · month · year · month names · `YYYY-MM` · `YYYY-MM-DD` · an
end-inclusive range `YYYY-MM-DD..YYYY-MM-DD`; bare = week) reads **date-fixed
events** — headlines with active `<…>` timestamps, repeaters
(`+1w`, `+1y`, …) expanded into the window, and `<start>--<end>` ranges as
ONE spanning event (all-day across days, or a continuous timed block; a
range straddling the window edge is kept) — from org files, and serves them as
text or as the **same skolemized Turtle event graph** `urn:personal:calendar`
speaks (`urn:event:{uid}`, `ical:` vocabulary, `ik:calendar` provenance, no
blank nodes) — so org and native calendars **union and diff as graphs**.

The org files are read **through the kernel**: the host binds them (e.g. an
`ikigai-fs` space jailed to the org directory at `urn:orgfile:{path}`) and hands
this space their IRIs — capability-gated, wasm-clean, golden-thread-ready.
Because its doors serve whatever files it was handed, `space(files)` claims no
name (no `urn:iki:space:org`): the host names the instance it built.

Endpoint ids (for arrangement `door` declarations):

| Pattern | Stable id |
| --- | --- |
| `urn:org:agenda` (default week) | `org-agenda` |
| `urn:org:agenda:{period}` | `org-agenda-period` |
| `urn:org:lift` | `org-lift` |
| `urn:org:vocabulary` | `org-vocabulary` |

In 0.3.0, the explicit-period door changes from `org-agenda` to
`org-agenda-period`; update arrangements selecting that door. Both ids follow
core's IRI-safety requirements and kebab-case convention, and each selects exactly one door.
The host supplies `urn:orgfile:{path}`; this crate does not bind a file endpoint.
Give that host mount the id `orgfile` (rather than `file`, which belongs to
ikigai-fs's `urn:file:{path}` door) when composing both mounts in one kernel.

Caching follows the files and the clock. An absolute period (`YYYY-MM`,
`YYYY-MM-DD`, a range) is a function of the org files alone, so it is cached
under their golden threads whenever the host's file space is cacheable (an edit
that cuts a file's thread recomputes it; over a live file space it is live too).
A relative period (`today`, `week`, a month name) also depends on the date,
which comes from the pinned instant in a temporal corridor, with no clock
deadline. Outside a corridor it comes from the kernel's clock and is cached
only until the next local midnight. With neither clock, the agenda uses the
wall clock and does not cache relative periods.

Event identity: an org `:ID:` property wins; otherwise a stable FNV-1a of
`title|timestamp`, with repeater occurrences date-suffixed (`…-2026-07-03`).

Todo states: an open `TODO` headline stays on the calendar, keyword and all
(the reminder is deliberate); `DONE` keeps the event under its clean name —
the calendar records that it happens, org records that it's complete;
`CANCELLED` events leave the calendar on the next derive.

Alarms: an `:ALERT:` line in a headline's section (`:ALERT: 1h 1d` — space or
comma separated, `m`/`h`/`d` suffixes, bare numbers are minutes) or an org
`:APPT_WARNTIME:` property becomes multi-valued `ik:alert` (minutes before
start) on the event — the same property `urn:personal:calendar` reads and
writes, so alarms survive the graph round-trip onto a derived calendar.

Conformance: `tests/conformance.rs` runs
[`ikigai-conformance`](https://github.com/ikigai-rs/ikigai-conformance) over a
fixture kernel (an in-memory org file space at `urn:orgfile:{path}`) and passes
with no opt-outs — typed inputs, the declared `text/turtle` face skolemized
under `urn:event:{uid}` with only `ical:` and `ik:` terms the vocabulary
defines, and the cache contract above pinned by hand: edit + cut recomputes, no
cut serves stale, a relative period expires at midnight, a live file space
leaves the agenda live. The space is declared host-named, and `SPACE-NAME`
holds it to claiming nothing. `REQUIRED` (0.8.0) runs and has nothing to
drop: every input is a binding, defaulted, or optional, and a test pins that.
`BODIES` (0.12.1) compares `invoke` with `invoke_body` over the kernel's own
root space; `BODY-INPUTS` has nothing to probe, since no argument reads a body.
`tests/todo.rs` walks the TODO doors over the real `ikigai-fs` endpoint, with no
opt-outs, and pins the round trip, the conflicts and the capabilities by hand.

## Document structure

`urn:org:lift` lifts an Org file into RDF without assigning domain meaning. Mount it
and its vocabulary with `ikigai_org::lift::lift_space()`. Hosts can compose that
space with the agenda and TODO spaces. `ikigai_org::space(files)` still mounts
only the agenda.

```text
source urn:org:lift src=urn:orgfile:projects.org
source urn:org:lift src=urn:orgfile:projects.org as=application/trig
source urn:org:vocabulary
```

`src` accepts a UTF-8 resource IRI or an Org document by value. A single token
with a URI scheme and no whitespace is treated as an IRI, as in `ikigai-markdown`;
other values are documents. Use `content` for an explicitly by-value document,
including a pipe, when its whole text looks like an IRI. `src` takes precedence.
For a referenced resource the graph and document node use its IRI. A by-value
document uses `urn:org:doc:anonymous` for both; different anonymous documents
therefore share node names and should not be combined as though they were distinct
sources. Anonymous documents have no `org:source` or `org:path` claim.

The lift declares `urn:cap:fs:read:*`, including for by-value input. A resource
is read through the kernel under the caller's capability; its own access checks,
golden threads, and expiry still apply. Without the declaration a caller with no
grants would see the lift in `urn:kernel:actions` and could call it with a document,
although an IRI read would still face the source's gate. Whether the action should
be advertised to such callers remains open; the declaration is unchanged. Links
in the file are never followed. The default is `application/n-quads`;
`application/trig` serves the same graph in another syntax. `urn:org:vocabulary`
serves the `org:` terms as Turtle. Pass the graph to a separate mapping to
interpret what a document is about.

The graph includes text before the first heading, `#+KEY: value` lines, heading
sections, paragraphs, comment and planning lines, nested list items, links, and
property drawers. It marks
ancestor and `FILETAGS` tags as inherited unless the heading itself carries that
tag. It preserves TODO keywords, priority cookies, and all three checkbox states,
including a partial checkbox (`[-]`). A heading's planning
timestamps and plain timestamps in text are `xsd:date` or local `xsd:dateTime`
literals. The graph preserves the written timestamps and any explicit range
without expanding repeaters, assigning time zones, or interpreting the dates.
An unreadable date or time keeps its original text and a `timestampError`
instead of a typed value. Planning lines keep trailing text and their own ranges.
Delimited blocks preserve their source. An unescaped heading line ends a block
and starts a section. Write `,*` for a literal leading star in a source block.
A block without a matching end line has a `blockError`. Bracket links and angle links retain
their targets without resolving them. An unlabeled link uses its target as
its text. Common plain links are recognized as well.

Every node has an IRI, `urn:org:node:document:{document}:path:{path}`, where the
document is the source IRI, percent-encoded. For its path, a heading uses the first nonempty `ID` in the drawer
directly after its heading or planning lines, falling back to `CUSTOM_ID`.
Distinct source IRIs never share node IRIs. A repeated explicit address gets a
position-based IRI and an `addressError` rather than merging two headings. Other
nodes use their positions, so inserting an earlier sibling can change their
IRIs. `startChar` and `endChar` are zero-based Unicode scalar offsets into the
original file, with the end exclusive and the line ending included, if present.
An initial UTF-8 byte order mark counts as one character but is not Org syntax.
A heading's range covers its title line, not its entire section. A list item's
range also covers its nested content. A line of only stars is paragraph text. A heading-like line with stars followed
by whitespace other than a space is retained with a `headingError`, its original
text, and its range; `*Heading` remains text.

The lift refuses a source over 1 MiB or 65,536 lines, nesting over 64 (heading
level plus list nesting), a graph over 25,000 nodes, or a serialized answer over
32 MiB. It checks lines and nesting iteratively before collecting parser rows
and never returns a partial graph.

The answer can hit its limit before the source does. The
`ordinary_files_hit_the_serialized_size_limit_before_other_bounds` test uses
`urn:orgfile:teams/projects.org` and 336-byte entries with a TODO heading, tag,
scheduled date, two drawer properties, a linked paragraph, and two checkboxes.
For that sample, one more entry than shown below exceeds the answer limit on
each face. Different source IRIs and content change these thresholds.

| Face | Largest sample (entries) | Source bytes | Answer bytes |
| --- | ---: | ---: | ---: |
| N-Quads | 1,536 | 516,096 | 33,533,607 |
| TriG | 1,814 | 609,504 | 33,553,225 |

For a size experiment, the same fixture was extended to 3,120 entries and padded
to exactly 1,048,576 bytes. With the node and answer limits temporarily raised
for the experiment, it produced 34,321 nodes and 336,964 statements: N-Quads
was 68,255,829 bytes and TriG 57,809,982 bytes. In N-Quads, subjects took
26,201,192 bytes, predicates 12,913,841, objects 16,336,164, repeated graph names
10,782,848, and separators 2,021,784. Long repeated node IRIs and vocabulary
IRIs account for much of the expansion. Results depend on content and source IRI.

For this sample, the smallest straightforward change is to raise **both** limits:
25,000 nodes is also too small. For example, 35,000 nodes and 66 MiB serialized
bytes admit this fixture in both faces; they do not guarantee every 1 MiB Org
file will fit. The current bounds are unchanged. An experimental debug test run
with 40,000 nodes and 80 MiB answer bounds peaked at 86,036 KiB RSS while producing
both faces sequentially (`/usr/bin/time -v`, Linux); that is a whole-process peak,
not a per-request allocation guarantee. The output buffer alone must hold about
65.1 MiB for this N-Quads sample, versus the present 32 MiB ceiling; allocator
growth, parser data, concurrent requests and cached answers can cost more.


## TODO entries

`ikigai_org::todo_space(files)` serves the headlines with a TODO keyword, from files
the host binds by name (`TodoFile::new("queue", "urn:orgfile:queue.org")`). The file
is the only state: a state changed in Emacs is the next read's answer.

| Pattern | Stable id | Verb | Requires | Answers |
| --- | --- | --- | --- | --- |
| `urn:org:todo` | `org-todo` | Source | `urn:cap:fs:read:*` | every entry |
| `urn:org:todo:id:{id}` | `org-todo-id` | Source | `urn:cap:fs:read:*` | one entry, or `NotFound` |
| `urn:org:todo:state:{state}` | `org-todo-state` | Source | `urn:cap:fs:read:*` | the entries in that state |
| `urn:org:todo:tag:{tag}` | `org-todo-tag` | Source | `urn:cap:fs:read:*` | the entries with that tag |
| `urn:org:todo:file:{name}` | `org-todo-file` | Sink | `urn:cap:fs:read:*`, `urn:cap:fs:write:*` | appends one entry |

The Sink needs read as well as write because it reads the file, as the caller, to
find the version it writes against. The file space's own path rules still judge the
grant.

**Reading.** The keywords are the file's own `#+TODO:` line (`TODO NEXT | DONE`,
fast-access marks ignored), defaulting to `TODO | DONE`. As in Emacs, a headline
starts at column zero, and an entry's metadata is the planning lines and drawers
directly under it, so a `:ID:` in the body is text. An entry with no `:ID:` gets a
stable FNV-1a id of its file and title, which survives a state change but not a
retitling. Tags are the headline's own: no inheritance, no `#+FILETAGS:`. A child
headline is its own entry, not part of its parent's body. Every read is cacheable
under the files' threads, and live over a live file space.

The list is one line per entry, and an id read is one labeled line per field with the
body last and verbatim:

```text
org todo — all entries

  NEXT  Read the draft  :ID: draft-1  tags: review, hub

org todo — draft-1

state: NEXT
title: Read the draft
tags: review, hub
file: queue
closed: (none)
logbook: (none)
body:
See [[https://example.com/draft][the draft]].
```

`as=text/turtle` gives `ical:Vtodo` nodes at `urn:org:todo:id:{id}`, no blank nodes:
`ical:uid`, `ical:summary`, `ical:status`, `ical:categories`, `ical:completed`,
`ical:description` and `ik:calendar`. The vocabulary has two gaps: nothing holds an
org keyword, so `ical:status` carries `NEXT` where iCalendar expects its own closed
list (nothing says which keywords are done), and nothing holds a logbook note, so
notes are on the text face only.

**Appending.** A Sink at `urn:org:todo:file:{name}` takes `id` and `title`, and
optionally `state` (default: the file's first open keyword), `tags`, `under` (a
top-level heading to file it beneath as a child) and `content` (the body). The new
text is the old bytes with one entry spliced in, nothing else, at the end of the file
or of that subtree. It refuses:

- `Conflict`: the file changed since the read, the `id` already exists in any bound
  file, or `under` names no heading or several. Nothing was written. Read again, and
  decide again.
- `InvalidArgument`: a `state` not among the file's keywords, a title ending in what
  org reads as tags, or a body that would change how the file reads (a headline at
  column zero, a live `#+TODO:` line).
- `Unsupported`: the file space does not declare `if-match`. Nothing was written.

**This needs `ikigai-fs` 0.4.1 or later.** Earlier versions
ignore `if-match`, which would make the write a blind overwrite, so the Sink asks
`urn:kernel:validate` first and refuses them.

**What it does not promise.** The comparison and the rename are one operation only to
writers through `ikigai-fs`. Emacs saving or Dropbox syncing takes no lock, so a save
landing in the instant between the comparison and the rename is lost. Any other edit
since the read is a `Conflict`, and the entry is what is refused, never the edit. The
window cannot be closed from this crate. Unsaved text in an Emacs buffer is Emacs's to
keep: it warns on saving over a file changed on disk.

On a cacheable mount, a read cached across an edit gives a stale version, so the Sink
answers `Conflict` until the host's watcher cuts the file's thread. That is safe, but
such a mount needs the watcher for appends to go through at all.

## Accessibility

The agenda and TODO text this crate writes, the rules it follows, how it is tested and its known limitations are in [ACCESSIBILITY.md](ACCESSIBILITY.md). Report a barrier with an issue carrying the `accessibility` label.
