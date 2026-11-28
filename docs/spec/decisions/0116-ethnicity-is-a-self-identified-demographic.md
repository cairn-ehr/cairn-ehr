# ADR-0116 — Ethnicity is a self-identified demographic

- **Status:** Accepted
- **Date:** 2026-11-29
- **Spec version at acceptance:** 0.118
- **Refines:** [ADR-0037](0037-demographic-administrative-sex-and-per-field-winner-policy.md) (a third
  winner ordering beside `provenance-first` and `recency-first`), [§4.2](../demographics.md#42-per-field-projection-policy)
- **Issues:** [#1224](https://github.com/cairn-ehr/cairn-ehr/issues/1224) (this decision and its build),
  [#1245](https://github.com/cairn-ehr/cairn-ehr/issues/1245) (gender identity's ordering, filed from it)
- **Errata:** **E1** (2026-11-29), appended by the review in PR
  [#1248](https://github.com/cairn-ehr/cairn-ehr/pull/1248): the no-re-projection consequence, and two
  consequences it left unstated

## Context

Demographics had no field for ethnicity, and none for Indigenous status. An advisory actor needs one
now. ReportTriage holds a limit keyed to it: for a patient who identifies as Aboriginal and/or Torres
Strait Islander, an eGFR of 45 or below is promoted for an early look, where for others the threshold is
30 (CARI; Med J Aust 2023, doi:10.5694/mja2.52114). Nothing supplied the status, so the limit changed no
result. A laboratory message does not reliably carry it; the record is where it is kept.

There is no international standard list of ethnicities (no ISO list; the UN's census recommendations
leave the classification to each country). Every jurisdiction keeps its own, defined differently, and
often allows several answers. Examples, not checked against their current releases: in Australia the
ABS's ASCCEG and the AIHW's Indigenous status data element; in New Zealand the Stats NZ classification;
in the United States the OMB standard; in the United Kingdom the ONS and NHS categories.

## Decision

### 1. One field, `ethnicity`; Indigenous identity is ethnicity (maintainer)

There is no separate Indigenous-status field. "Aboriginal and Torres Strait Islander" is one more
ethnicity, recorded beside any others the patient states, never competing with them.

It rides the existing `demographic.field.asserted` event (`field = 'ethnicity'`), so no new event type
and no new read door: it projects into `patient_demographic`, which an advisory actor (`cairn_agent`)
already reads.

### 2. One assertion is the patient's whole answer

`value` is the answer in plain words, which is also the value-core of the §4.5 legibility twin
(`"Ethnicity (patient-stated): Aboriginal and Torres Strait Islander; Greek"`). `facets.codings` is an
optional array of `{system, code, display}`, one per ethnicity in the answer. Only a newer answer
supersedes an older one.

The alternative, one assertion per ethnicity projected as a set union (as identifiers are), was
rejected. A wrongly recorded value could never be removed, and would go on triggering any rule keyed to
it.

`system`, `code` and `display` are open text. The core holds no jurisdiction's list and checks no value
against one. A rule that keys on ethnicity keys on `system` + `code`, so a site that wants such rules
picks one system and uses it consistently. Free text alone is recordable (principle 4), but it is not
something a rule should key on.

### 3. Non-answers

"Declined to say" is an answer with no codings. It is recorded, and it is distinct from absence. "Not
asked" is absence: no assertion and no row. A reader treats an absent row as "nothing recorded".

### 4. The `self-identified` ordering: patient-stated first (maintainer)

The winner is ordered by `(provenance = 'patient-stated', HLC, provenance rank, origin, value,
content address)`, with origin and value compared `COLLATE "C"`, as in the other two orderings:

- a patient-stated answer beats every other provenance, document-verified and fact-proven included;
- among patient-stated answers, the newest wins, so a patient's later decline displaces their earlier
  answer;
- with no patient-stated answer, the newest of the rest wins.

So a later import or feed saying "Not stated" never displaces what the patient said. The maintainer's
reasoning: self-identification is authoritative, and it is the patient's responsibility to bear the
consequences of risk stratification according to their stated ethnicity.

"Patient-stated" is the exact §4.1 ladder term. Any other spelling ranks with the other sources.

### 5. Matching and visibility

Ethnicity is never evidence for or against a link: the matcher and the veto floor do not read it. It is
shown like other demographics and is not sealed.

### 6. The floor

The floor (`cairn_check_demographic_field`, db/014) checks only the shape. When `codings` is present and
not null, it must be an array. Each element must be an object with a non-empty string `display`, and
`system` and `code` must be non-empty strings when present. Each violation raises its own message naming
`ethnicity`.

## Not guaranteed

- **A node built before this does not project the field.** It carries an ethnicity assertion and shows
  its twin, but holds no `patient_demographic` row for it (the ADR-0012 degrade for an unknown field).
- **It was added by in-place edits of db/013 and db/014 (ADR-0080),** so it brings no schema-generation
  bump and no re-projection. That is safe only because nothing wrote an ethnicity event before this
  build. A later change that has to re-project existing rows needs a generation bump.

  > [!NOTE]
  > **Erratum E1 (2026-11-29) — factual; the decision is unchanged.** *"Nothing wrote an ethnicity event
  > before this build"* is true only of this tree. The floor has accepted any field name since db/011, so
  > another front-end or a newer peer could have written one. Such an event stays unprojected until an
  > operator runs `cairn-node reproject --prefix demographic.field`. Two consequences were also left
  > unstated. The codings check tightens a field name the floor used to leave open, so an ethnicity event
  > with malformed codings, accepted by a node built before this, is refused here when it arrives by sync.
  > And the review in PR [#1248](https://github.com/cairn-ehr/cairn-ehr/pull/1248) made
  > `patient-demographics` refuse a case, spacing or punctuation variant of a ladder term
  > (`Patient-stated`, `patient stated`), because the projection matches `patient-stated` exactly. A term
  > the ladder does not know at all is still accepted and ranks lowest. A raw-SQL writer is not protected
  > by this.
- **No value set is shipped.** A rule keyed to a code is only as good as the site's consistency in
  coding.

## Consequences

- ReportTriage can read a patient's ethnicity (value, codings, provenance and HLC) from
  `patient_demographic`. Absent stays distinguishable from every recorded answer.
- `self-identified` is the third ordering. Gender identity is described in §4.2 as patient-stated
  authoritative, but it is ordered `recency-first`. Whether it should move to `self-identified` needs a
  superseding decision (#1245).
- The registrar's step matches the paper form's single line. The window field is owed by a later slice.
