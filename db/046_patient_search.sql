-- Cairn — §5.8 search-before-create: advisory candidate generation.
--
-- ADVISORY, NOT A FLOOR (ADR-0061, ADR-0014). A missed candidate produces a false
-- SPLIT — §5.2's explicitly safe direction — and ADR-0014 already names the standing
-- backstop: the hub-tier background duplicate sweep. So this function never blocks,
-- never vetoes and never decides; it offers rows to a human.
--
-- SQL rather than a call into the advisory Python tier because a registration path must
-- beat paper (§1.2) and §5.11's latency limb is explicit ("type a few chars and enter, no
-- spinner"). Coupling two services on that path buys no safety.
--
-- DRIFT NOTE: the three blocking keys below (identifier, dob, name) mirror the passes of the
-- same names in matcher/src/cairn_matcher/pipeline/blocking_sql.py's `_GROUPS_SQL`. They are
-- NOT the same query — the sweep blocks all-by-all, this maps query -> set — so only the KEY
-- EXTRACTION is shared. Convergence is tracked as issue #353; if you change a key here, check
-- the matcher.
--
-- UPDATE (#636): search is now DELIBERATELY WIDER than the matcher on the name key — it
-- matches stored token PARTS and 3+ character PREFIXES; the matcher's blocking keys are
-- unchanged. This is safe in exactly one direction and only that one: the invariant this
-- note protects is "a chart the sweep would pair is a chart this search finds"
-- (sweep-paired ⊆ search-found), and widening search preserves it. NARROWING search, or
-- widening the matcher without widening search, would break it. Made executable by
-- crates/cairn-node/tests/patient_search_drift.rs. Widening the matcher to match is a
-- separate question with its own recall/precision and sweep-cost evaluation (#353).
--
-- DELIBERATELY REDUNDANT DEDUPLICATION — read this before "cleaning it up". Each branch
-- carries its own `SELECT DISTINCT` *and* the branches are combined with plain `UNION`
-- (not `UNION ALL`), so every row is de-duplicated twice. That is on purpose and both
-- halves stay:
--
--   * `UNION` alone would suffice — it re-dedups the whole input bag, and because
--     `matched_pass` is a per-branch LITERAL ('identifier'/'dob'/'name'), two rows can only
--     ever collide when they came from the SAME branch. So every possible duplicate is a
--     within-branch duplicate, and the outer UNION already removes it.
--   * The per-branch `DISTINCT` alone would ALSO suffice, for the same reason.
--
-- Keeping both is cheap (the planner sees one dedup opportunity per branch either way) and
-- buys local legibility: each branch reads as "the set of patients this key matches",
-- which is what a reviewer must check it against, without having to hold the combinator
-- three branches below in their head. Dropping either one is safe TODAY and stops being
-- safe the moment a branch gains a non-literal `matched_pass` or a fourth pass is added
-- with an overlapping label — which is exactly the kind of change that would not think to
-- re-derive this argument. The belt and the braces are both one word long.
-- (Recorded here rather than only in the Rust tests, because a "drop the redundant
-- DISTINCT" cleanup would happen in THIS file.)
--
-- UPDATE (#636): the expiry named above has NOT been tripped. It fires when a branch
-- gains a non-literal `matched_pass` or a fourth pass is added with an overlapping label
-- — neither has happened: `matched_pass` is still the single literal 'name' everywhere in
-- pass 3, and the prefix arm added by slice 1b lives INSIDE pass 3 rather than being a new
-- branch. Cross-branch collision is therefore still impossible, and the original mutual-
-- redundancy argument — outer UNION alone suffices, per-branch DISTINCT alone suffices —
-- stands unchanged.
--
-- The one genuinely new fact is narrower: pass 3's lateral combines two token sources, so a
-- single patient_name row can yield the same token twice. That is a duplicate WITHIN pass 3.
--
-- The shape of that duplicate is EXACTLY a punctuated value holding an unpunctuated word:
-- `Smith, John` projects whole {`smith,`, `john`} and parts {`smith`, `john`}, so `john`
-- arrives twice. It is NOT the "unpunctuated single word is its own alphanumeric part" case
-- an earlier draft of this paragraph gave — since #639 an unpunctuated value never reaches
-- the parts branch at all (see the skip guard below), so it cannot overlap with itself.
--
-- UPDATE (#639): that duplicate used to be removed by the lateral's own `UNION` — a third
-- dedup layer, inside the branch. It is now `UNION ALL`, because that layer was the only
-- one of the three that cost anything (a sort per patient_name row, measured at about 30%
-- of pass 3's time WHEN MEASURED ALONE — the skip guard below later removed most of the
-- second arm's rows, so the two gains do not simply add) and it was removing a duplicate
-- the other two already remove. The duplicate token now becomes a duplicate ROW and is
-- collapsed by the branch's own `SELECT DISTINCT` — and by the outer UNION regardless,
-- same as it always would have.
--
-- So the count is back to two, and the original argument is unchanged: each of the two
-- alone would suffice, keeping both is free, and dropping either stops being safe the
-- moment a branch gains a non-literal `matched_pass` or a fourth pass with an overlapping
-- label. What is NO LONGER true is any sentence calling the lateral's combinator a dedup:
-- if a change ever makes the branch `DISTINCT` non-load-bearing, the duplicate rows this
-- now emits reach the caller.
BEGIN;

-- The §5.4 PLACEHOLDER name-use set: the `use` facets (folded to `patient_name.use_key`, db/012)
-- that mark a name as system-generated rather than evidence of identity. Today that is only
-- `callsign`, the John Doe display name minted by `cairn-event::john_doe::CALLSIGN_USE`.
--
-- ONE function, read by BOTH guards in cairn_search_candidates below and by the ranking's own
-- name read (`read_retained_names`, cairn-node `patient/search_rank.rs`) (#640) — the
-- `cairn_node_roles()` shape (db/007, ADR-0074), so the three cannot disagree. It is the SQL
-- mirror of the matcher's `PLACEHOLDER_NAME_USES`, and it is a SET for the matcher's reason: a
-- future placeholder kind joins by adding one member. A member missing here is the UNSAFE
-- direction — names carrying it fragment into parts and prefix-match, so one typed word surfaces
-- every chart carrying it. `matcher/tests/test_placeholder_uses_sync.py` pins this array to the
-- Python set (and that set to the Rust constant), and pins all three readers to this function,
-- so drift fails CI.
--
-- IMMUTABLE and argument-free, so the planner folds the call to a constant array; the parts
-- branch's guard then still references only `pn` and stays a one-time filter (see there).
CREATE OR REPLACE FUNCTION cairn_placeholder_name_uses()
RETURNS TEXT[] LANGUAGE sql IMMUTABLE
SET search_path = public, pg_temp
AS $$
    SELECT ARRAY['callsign'];
$$;
-- cairn_search_candidates is SECURITY INVOKER, and constant-folding runs the call as the
-- invoker, so its caller needs EXECUTE here too — the same grant it holds on the search. The
-- ranking's read runs on that same connection straight after the search, so it is covered too.
REVOKE EXECUTE ON FUNCTION cairn_placeholder_name_uses() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION cairn_placeholder_name_uses() TO cairn_agent;

CREATE OR REPLACE FUNCTION cairn_search_candidates(
    p_name_tokens text[],
    p_birth_date  text,
    p_identifiers jsonb          -- [{"system": "...", "value": "..."}]
) RETURNS TABLE (patient_id uuid, matched_pass text)
LANGUAGE sql STABLE
SET search_path = public, pg_temp
AS $$
    -- Pass 1: shared identifier. Highest precision — the same system and the same
    -- match_key is near-conclusive, which is why it is also a db/016 hard-veto axis.
    --
    -- Matches EITHER match_key (= coalesce(normalized, value), db/010) OR the raw value,
    -- not match_key alone (review-round fix, #344 Important 1). match_key is the
    -- MATERIALISED canonical form when a §4.4 profile produced one (e.g. an NHS number's
    -- digits-only "9434765919"), but a clerk searching types what is PRINTED on the card
    -- ("943 476 5919") — the raw `value`, not its normalisation, which is profile-derived
    -- and this query has no profile to re-derive it with (ADR-0033). Without the OR, a
    -- chart registered with a materialised key is unfindable by anyone who types the
    -- identifier exactly as the original registrar was handed it.
    SELECT DISTINCT pi.patient_id, 'identifier'::text
      FROM patient_identifier pi
      JOIN jsonb_array_elements(COALESCE(p_identifiers, '[]'::jsonb)) q
        ON pi.system = (q ->> 'system')
       AND (pi.match_key = (q ->> 'value') OR pi.value = (q ->> 'value'))
    UNION
    -- Pass 2: exact DOB. No date parsing, no range logic — an exact string compare on the
    -- projected value, matching the deliberately parse-free db/016 discipline.
    SELECT DISTINCT pd.patient_id, 'dob'::text
      FROM patient_demographic pd
     WHERE p_birth_date IS NOT NULL
       AND pd.field = 'dob'
       AND pd.value = p_birth_date
    UNION
    -- Pass 3: shared name token. Culture-neutral: EXACT token equality in ANY position, so
    -- a name typed in a different order still finds the chart, with no name-order model.
    --
    -- KNOWN ASYMMETRY, issue #348 — PARTIALLY CLOSED by #636 slice 1a; kept here (not
    -- deleted) so a contributor triaging #348 lands on an accurate account instead of a
    -- stale one. The structural asymmetry #348 named is still literally true: this side's
    -- WHOLE-token source keeps a token's edge punctuation verbatim (deliberately — it is
    -- copied verbatim from the matcher, see the DRIFT NOTE above, and a callsign needs its
    -- punctuation intact, see the callsign comment below), while `SearchQuery::new` (query
    -- side) TRIMS edge punctuation from its whole token. What #348 originally reported —
    -- that a chart registered as "Smith, John" (the registration-desk convention;
    -- `register_patient` stores it raw and unparsed, by design) holds the whole token
    -- "smith," while a clerk typing the surname alone produces "smith", and the two do not
    -- match — is NO LONGER TRUE. The parts source added by slice 1a splits "smith," on its
    -- trailing punctuation into the alphanumeric part "smith", exactly equal to the
    -- clerk's query token; `SearchQuery::new` independently emits the same whole+parts
    -- split (its own #344 fix), so both sides now converge through the PARTS channel even
    -- though the WHOLE-token channel stays asymmetric by design. What remains open under
    -- #348: a query token that is neither an exact stored whole token NOR an alphanumeric
    -- part of one — e.g. internal punctuation typed differently than it was stored — can
    -- still miss. Narrower than the original report, not eliminated. Still the safe
    -- direction when it happens (a false split, never a false merge). Joint widening of
    -- the WHOLE-token channel, if ever wanted, remains a #353 decision.
    --
    -- READS `patient_name`, NOT `patient_name_current` — DELIBERATE, issue #349. This is
    -- the RETAINED name set, which INCLUDES values later struck by
    -- `identity.repudiate.asserted` (db/025); the `_current` view anti-joins those out for
    -- DISPLAY. That is exactly the right split: a struck name must not head a chart, but a
    -- clerk must still be able to FIND the chart by the alias a fabricated persona presented
    -- under (§5.5(a)) — otherwise repudiation itself manufactures a duplicate for precisely
    -- the patients that subsystem exists for. `search.rs`'s `read_names_ever_asserted` also
    -- depends on this table holding the row. A "surely this should read the _current view"
    -- cleanup would silently reverse both, with no test failing to say so.
    --
    -- ONE CASE MAPPING, WHATEVER THE CLUSTER'S LOCALE (#775). Every `lower()` over a name in this
    -- file — and in the matcher's blocking SQL and search_rank.rs — names the built-in
    -- `pg_unicode_fast` collation (PostgreSQL >= 18, no ICU needed). A bare `lower()` uses the
    -- database's DEFAULT collation, whose case mapping depends on how the cluster was initdb'd:
    -- libc `C.UTF-8` uses SIMPLE mapping (Turkish `İ` -> `i`, Greek `ΣΑΣ` -> `σασ`), while the
    -- typed query is lowercased in Rust under FULL mapping (`İ` -> `i` + U+0307, word-final
    -- `Σ` -> `ς`). The two sides then never met: "İnce" and an all-capitals Greek name typed back
    -- exactly as registered missed their own chart — a false split, the direction that mints a
    -- duplicate. `pg_unicode_fast` IS full mapping, the rule Rust's and Python's `lower()` apply,
    -- and does not depend on the cluster's locale (its Unicode tables move with the PostgreSQL
    -- major version, as Rust's and Python's move with theirs). Two things change under it, both
    -- toward agreeing with the query side: CASE — six BMP code points (İ and five recently-encoded
    -- letters) plus the contextual final-sigma rule lower differently; and the regex CLASSES the
    -- splitters below use, which follow their input's collation — `\s` becomes Unicode
    -- White_Space, so a NO-BREAK SPACE (U+00A0, U+2007, U+202F) or U+0085 now separates words,
    -- exactly as Rust's `split_whitespace` already did on the query side. No chart becomes harder
    -- to find. Pinned by `patient_search_ranking.rs` (both cases, against the real cluster, and
    -- raw capital tokens for the query-side sites), `patient_search_drift.rs` (one fixture per
    -- changed shape), and `patient_search_equivalence.rs` (exactly four collation sites; its
    -- U+0130 row no longer depends on the deployment). Drop the COLLATE from ONE site and the
    -- sides drift apart again.
    --
    -- The tokenising expression is COPIED VERBATIM from matcher/src/cairn_matcher/pipeline/
    -- blocking_sql.py's _NAME_TOKENS_CTE:
    -- `regexp_split_to_table(lower(normalize(value, NFC) COLLATE pg_unicode_fast), '\s+')`,
    -- including its `token <> ''` guard (see below). Same key extraction, so a chart the
    -- sweep would pair is a chart this search finds. NFC normalisation is load-bearing, not
    -- decoration: without it a composed and a decomposed "José" are different tokens and the
    -- chart is silently unfindable.
    --
    -- Exact equality is no longer the whole story (#636 slice 1b added the PREFIX arm
    -- below, via `starts_with`), but the reasoning against `LIKE '%token%'` is unchanged: a
    -- LEADING wildcard cannot use an index at all, and the §1.2 paper-parity budget is 5 s
    -- to find an existing chart. `starts_with(tok, prefix)` is NOT a leading-wildcard match
    -- — it is the same shape as `LIKE 'x%'`, which CAN use an index — so this pass is still,
    -- in principle, indexable.
    --
    -- In practice there is still no index: `patient_name` carries none with `value` as a
    -- LEADING column (`patient_name_pkey` is `btree (patient_id, use_key, value)` — `value`
    -- is indexed only as the PK's trailing column, which cannot serve a prefix scan), and
    -- the tokens this pass matches against are the OUTPUT of a set-returning function
    -- (`regexp_split_to_table`, inside the lateral), not a column — Postgres cannot index a
    -- set-returning function's output without first materialising it into a real token
    -- table (one row per patient per token) and indexing THAT. This pass has always been a
    -- full scan; nothing here changes that. The paragraph above says the door remains open,
    -- not that anyone has walked through it.
    --
    -- Callsigns ARE included here — in the WHOLE-token source only, unlike in the matcher
    -- (which excludes them via `use_key <> ALL(...)`). The parts source and the prefix arm
    -- below each carry their own `cairn_placeholder_name_uses()` guard and exclude them;
    -- see those guards for why. Both stances are right: a callsign is not evidence of identity,
    -- so it must not feed the scorer, and it must not let one typed fragment surface every
    -- John Doe on the node — but a clerk must still be able to find the John Doe in front
    -- of them by typing the callsign back in full, which only the whole-token source needs
    -- to serve.
    --
    -- `tok <> ''` mirrors the matcher's own guard: the §4.2/§4.4 structural floor only
    -- requires a non-BLANK (trimmed) name, so a value with leading/trailing whitespace
    -- (" Smith", "Smith  ") is legitimately admitted and `regexp_split_to_table` on that
    -- value emits an EMPTY string as one of its tokens. Without this guard, a stray empty
    -- element in p_name_tokens (e.g. from a caller's own naive split producing a leading or
    -- trailing blank) would equal that empty projected token and surface a chart with no
    -- typed evidence behind the match at all.
    SELECT DISTINCT pn.patient_id, 'name'::text
      FROM patient_name pn
      CROSS JOIN LATERAL (
            -- The whole whitespace-delimited token, as before: this is what matches a
            -- punctuated name typed back exactly as printed, and an intact callsign.
            SELECT w AS tok
              FROM regexp_split_to_table(lower(normalize(pn.value, NFC) COLLATE pg_unicode_fast), '\s+') AS w
             WHERE w <> ''
            -- `UNION ALL`, NOT `UNION` (#639). The two sources overlap — a punctuated value
            -- holding an unpunctuated word projects that word twice, `Smith, John` giving whole
            -- {`smith,`, `john`} and parts {`smith`, `john`} — and `UNION` paid for a dedup SORT
            -- of that overlap for EVERY `patient_name` row. Dropping the sort measured about -30%
            -- on its own.
            --
            -- Nothing about the answer changes: the duplicate token becomes a duplicate ROW, which
            -- the branch's own `SELECT DISTINCT pn.patient_id, 'name'` collapses. The full argument
            -- — why that leaves TWO dedup layers rather than three, and what stops being true once
            -- the lateral's combinator is no longer one of them — is in the dedup block at the top
            -- of this file. Read it before removing either remaining layer.
            UNION ALL
            -- Its alphanumeric PARTS (#636, slice 1a) — the mirror of what
            -- SearchQuery::new already emits on the query side, so a clerk typing one half
            -- of "Fyodorowksi-Eschenbacher" finds the chart. Single characters are dropped
            -- for the query side's reason: they cannot narrow a search and only inflate the
            -- advisory set.
            --
            -- CALLSIGNS ARE EXCLUDED, and this is not optional. A callsign is
            -- "Unknown-<class>-<site>-<date>-<tail>"; fragmenting it would project parts
            -- like 'unknown' and 'ed', so one typed word would surface every John Doe on
            -- the node. The query side keeps whole words for exactly this reason; this is
            -- the same guard on the other side. Pinned by
            -- `a_stored_callsign_is_not_fragmented_into_common_parts`.
            -- ⚠️ KNOWN DEFECT IN THIS SEPARATOR CLASS, #641 — read it before "improving" the
            -- split. `[^[:alnum:]]+` means "punctuation is whatever is not alphanumeric", which
            -- is a LATIN orthographic model: a Unicode combining mark is not `[:alnum:]`, so a
            -- Devanagari name is cut at its first vowel sign (`अमित` → `अम`) and a Thai name at
            -- its tone marks, projecting truncated tokens that match too many charts. Nothing
            -- becomes UNFINDABLE — the whole-token source above keeps the name intact — so it is
            -- precision, not recall, which is why it was filed rather than fixed inside #639,
            -- whose whole claim was that no candidate set changes. It is the same shape #638
            -- closed one level up, where the GATE encoded a Latin selectivity model.
            SELECT p
              FROM regexp_split_to_table(lower(normalize(pn.value, NFC) COLLATE pg_unicode_fast),
                                         '[^[:alnum:]]+') AS p
             WHERE length(p) > 1
               AND pn.use_key <> ALL (cairn_placeholder_name_uses())
               -- SKIP THIS WHOLE BRANCH FOR A VALUE THAT CARRIES NO PUNCTUATION (#639) — the
               -- second `regexp_split_to_table` per `patient_name` row was the single biggest
               -- cost in pass 3, and for most rows it produces nothing the whole-token source
               -- above has not already produced.
               --
               -- ⚠️ WHY IT IS FAST, WHICH IS A SEPARATE FACT FROM WHY IT IS SAFE, and the more
               -- fragile of the two. This qual references only `pn`, never the set-returning
               -- function's own output `p`, so the planner can mark it PSEUDOCONSTANT for the
               -- scan and gate the whole `Function Scan` behind a one-time filter:
               --
               --     ->  Result
               --           One-Time Filter: ((pn.use_key <> ALL ('{callsign}'::text[])) AND (lower(...) ~ ...))
               --           ->  Function Scan on regexp_split_to_table p
               --
               -- The split is then never executed for a skipped row. An edit that makes this
               -- qual mention `p` — folding it into a combined predicate, say — or that hoists
               -- it into the outer WHERE turns it into an ordinary filter APPLIED AFTER the
               -- split, the `regexp_split_to_table` runs for every row again, and the measured
               -- win silently vanishes WITH EVERY TEST STILL GREEN: the neutrality suite pins
               -- the answer, and the answer does not change. Re-measure with
               -- `scripts/measure_patient_search.py`, exactly as `OFFSET 0` below warns.
               --
               -- The subset argument, which is what makes this neutral rather than a gamble.
               -- Let S be the string the splitters are handed. If S contains nothing outside
               -- `[[:alnum:][:space:]]`, then splitting it on `[^[:alnum:]]+` (this branch) and
               -- on `\s+` (the branch above) yield the SAME tokens: every character of S is
               -- alnum or space, so this branch's separators are exactly S's space characters,
               -- which are exactly the branch above's separators. That reduces the whole claim
               -- to two facts about Postgres's regex classes — `\s` IS `[[:space:]]`, and NO
               -- character is both `[:space:]` and `[:alnum:]` — and both are checked
               -- EXHAUSTIVELY, over every Unicode code point, by
               -- `the_subset_argument_holds_for_every_unicode_code_point`. This branch then
               -- additionally drops length-1 tokens and excludes callsigns, so what it projects
               -- is a SUBSET of what the whole-token source already did. Skipping it removes
               -- nothing.
               --
               -- ⚠️ `lower(normalize(...))`, AND EVERY PART OF THAT IS LOAD-BEARING: the test
               -- must be applied to the string the splitter below actually sees, which is
               -- `lower(normalize(pn.value, NFC))` — S above. Both halves have bitten:
               --
               --   * dropping `normalize` would merely be conservative (a decomposed `e` +
               --     U+0301 reads as non-alnum before NFC and alnum after, so the branch would
               --     run unnecessarily rather than be skipped wrongly), but
               --   * dropping `lower` IS A RECALL BUG, and this guard shipped with it briefly.
               --     `lower` is not class-preserving under full Unicode case mapping: U+0130 `İ`
               --     (LATIN CAPITAL LETTER I WITH DOT ABOVE, ordinary in Turkish names) is
               --     `[:alnum:]`, but lowercases to `i` + U+0307 COMBINING DOT ABOVE, and a
               --     combining mark is NOT `[:alnum:]`. So `İnce` looks unpunctuated before
               --     lowering and carries a separator after it: the parts split projects `nce`,
               --     the whole-token split does not, and skipping the branch loses a token that
               --     found the chart. It is the ONLY such character in Unicode (the exhaustive
               --     test above enumerates them, so this is measured, not asserted), and it fires
               --     only under full case mapping. That used to depend on the deployment (ICU did
               --     it, libc did not); since #775 every site here names `pg_unicode_fast`, so it
               --     fires on every cluster — this guard is what keeps it harmless there.
               --
               -- Pinned three ways: the exhaustive class test named above; a `İnce` chart in
               -- `patient_search_equivalence.rs`, whose `nce` gesture goes red if `lower` is
               -- dropped from this line; and an unpunctuated multi-word name carrying a
               -- SINGLE-CHARACTER word, kept by the whole-token source and dropped by this one,
               -- so a version of this change that skipped the wrong branch loses a chart too.
               AND lower(normalize(pn.value, NFC) COLLATE pg_unicode_fast) ~ '[^[:alnum:][:space:]]'
      ) AS toks
      -- NORMALISE EACH QUERY TOKEN ONCE, NOT ONCE PER COMPARISON (#639). `lower(normalize(t,
      -- NFC))` used to be written out at all THREE sites below — the equality, the byte gate and
      -- the prefix test — and Postgres evaluated it at each of them, for every (stored token x
      -- query token) pair. `normalize`'s cost scales with string length, so a clerk typing a long
      -- compound surname paid for it across the whole scan; that, and not the prefix arm, is what
      -- #637's diagnosis mis-attributed. Hoisting it here measured 3121 ms -> 1896 ms on a 200k-row
      -- `patient_name`.
      --
      -- `OFFSET 0` IS LOAD-BEARING AND IS NOT A LIMIT. It is Postgres's optimisation FENCE: without
      -- it the planner pulls a plain subquery back up and re-inlines the expression at each site,
      -- which measures as no improvement at all. That dead end was measured, not assumed. `OFFSET
      -- 0` changes no row and no order — it skips zero rows — it only stops the pull-up.
      --
      -- Semantically free: `lower` and `normalize` are IMMUTABLE, so one evaluation per query token
      -- yields the same string as one per pair.
      JOIN (SELECT lower(normalize(t, NFC) COLLATE pg_unicode_fast) AS qt
              FROM unnest(COALESCE(p_name_tokens, ARRAY[]::text[])) AS t
             OFFSET 0) AS q
        ON toks.tok = q.qt
        -- PREFIX matching (#636, slice 1b), because a clerk types a fragment and picks from
        -- a list rather than typing a compound surname in full.
        --
        -- `starts_with`, NOT `LIKE lower(...) || '%'`: SearchQuery::new trims only the EDGE
        -- punctuation of a word, so an internal '%' or '_' survives into a query token and
        -- would be read by LIKE as a wildcard. starts_with has no escaping surface and is
        -- what LIKE 'x%' optimises to anyway.
        --
        -- MINIMUM 3 BYTES, and note WHAT it gates: the PREFIX arm only. Exact matching above
        -- has no length rule, so a two-character surname ("Wu", "Ng") stays findable — only a
        -- short prefix OF A LONGER token is refused, which is the unselective case this exists
        -- for. A very short prefix matches a large fraction of any population; worse, if such a
        -- search preceded a registration, that whole candidate list would be written into a
        -- permanent signed attestation (ADR-0061).
        --
        -- BYTES, NOT CHARACTERS, and that word is the whole point (#638). This gate first
        -- counted characters, and "three characters" is a selectivity proxy that holds for
        -- LATIN SCRIPT ONLY. `李小明` is a complete name in three characters and projects
        -- exactly one token — no whitespace to split, no punctuation to split — so a clerk
        -- typing `李小` (surname plus the first given character, the natural narrowing gesture)
        -- was gated at two characters, though `starts_with('李小明','李小')` is true and a
        -- two-character Han prefix is FAR more selective than a three-character Latin one. That
        -- left the failure this pass exists to prevent — zero results, indistinguishable from
        -- *no such patient*, so the clerk creates a duplicate — intact for Han, Kana and
        -- Hangul. ADR-0014 names that shape: one culture's model imposed on every culture.
        --
        -- `octet_length` fixes it without naming a single script, which is why it is preferred
        -- over a Unicode-range test: UTF-8 spends 3 bytes on an ideograph and 1 on a Latin
        -- letter, so byte length is a rough measure of INFORMATION CONTENT, which is what the
        -- threshold was always reaching for. `mi` (2 bytes) stays gated; `mic`, `李` and `李小`
        -- (3, 3 and 6) are admitted. A range test would have to be extended by hand for Thai,
        -- Devanagari and every script after — the same capture, one level down.
        --
        -- HONEST LIMIT: 2-byte scripts (Cyrillic, Greek, Hebrew, Arabic) now admit a
        -- two-CHARACTER prefix, which is looser than intended for them. That error is in the
        -- safe direction — an extra candidate is dismissed, a missed one becomes a duplicate
        -- chart — and it is the direction this whole pass is built to err in.
        --
        -- Pinned by `a_two_character_surname_is_still_found_by_exact_match` (short names stay
        -- findable), `a_two_character_cjk_prefix_finds_the_chart` (the CJK gesture works) and
        -- `a_two_byte_latin_prefix_is_still_gated` (the Latin case did not loosen).
        --
        -- The placeholder-use guard here too, and this half is NOT in the slice-1b design
        -- doc — it surfaced only when this arm was run against the existing test suite.
        -- Without it, the parts source's own callsign guard above stops a callsign's PARTS
        -- from being projected, but the whole-token source above still projects the intact
        -- callsign deliberately, and `starts_with('unknown-ed-site1-...', 'unknown')` is
        -- true: a clerk typing the leading word of any John Doe callsign would prefix-match
        -- every John Doe on the node, exactly the hazard the parts-branch guard exists to
        -- prevent, reopened from the whole-token side. Exact matching is UNAFFECTED — typing
        -- the callsign in full still finds it, because the equality arm above carries no
        -- such restriction. Pinned by `a_stored_callsign_is_not_fragmented_into_common_parts`
        -- (which predates this arm but caught the regression the moment this arm landed).
        OR (pn.use_key <> ALL (cairn_placeholder_name_uses())
            AND octet_length(q.qt) >= 3
            AND starts_with(toks.tok, q.qt))
     WHERE toks.tok <> ''
$$;

REVOKE EXECUTE ON FUNCTION cairn_search_candidates(text[], text, jsonb) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION cairn_search_candidates(text[], text, jsonb) TO cairn_agent;

COMMIT;
