# Changelog

## Unreleased

- Treat lines consisting only of stars as paragraph text in the Org lift.
- Accept Org documents by value in `src`, piped or named, and in `content`; name anonymous
  graphs `urn:org:doc:anonymous`. The existing file-read capability declaration
  remains in place pending the action-listing question.
- Document the serialized graph size and node-count limits with a 1 MiB sample.

## 0.7.1

- Added `urn:org:lift` for structural Org document graphs as N-Quads or TriG, and
  `urn:org:vocabulary` for the graph terms as Turtle. Mount both with `ikigai_org::lift::lift_space()`.
  The agenda mount, `ikigai_org::space(files)`, keeps its existing bindings.

## 0.7.0

- Moved to ikigai-core 0.5.7.
