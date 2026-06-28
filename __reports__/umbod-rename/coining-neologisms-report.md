# Coining the project name: `working-async` / `wkas` → `umbod`

*Output of the `/coining-neologisms` skill. Permanent trace of the naming
decision: the concept, the languages mined, the candidates, and why `umbod`
won.*

---

## 1. Concept Mapping

**Phenomenon.** A framework for asynchronous delegated work between a human
**principal** (the PI) and an **LLM agent** who never share a moment in time.
One sets intent and reviews; the other executes in discrete, bounded cycles,
packaging state for the next session.

The first framing of the request — "a temporally dissymmetric working
relationship between two agents" — under-described the system. Reading the
actual conceptual surface (`cycle-protocol.md`, `honesty-contract.md`,
`verifier-mandate.md`, the `wkas` CLI), the system instruments far more than a
handoff:

| Pattern | Where it lives | What it is |
|---|---|---|
| Asymmetric two-role pairing | `wkas.pi.branch` vs `wkas.agent.*`; "asymmetric human-LLM async work cycles" | a *principal* who sets intent ↔ an *executor* who acts — not two peers |
| Intent as governing signal | `INTENT.md`; verifier "intent-tracking" axis | the executor advances an *absent* principal's stated intent; **silent drift** is the #1 failure |
| Good faith / traceability | honesty contract; `finish-cycle` L3 gate | every artifact→commit, every claim→source; "work the PI cannot retrace ≡ fabrication" |
| Hand-over of results | `HANDOFF.md`; `close` merges `topic/<slug>`→PI branch | the executor returns the fruits of action to the principal |
| Bounded execution | bounds discipline (~50 calls/30 min); FSM rejects out-of-order | the executor "keeps within the limits of the charge" |
| Continuity across discontinuous time | cycles, sessions, `wake`→`finish-cycle` | one work-thread sustained across gaps of presence |
| Governance / legal FSM | the topic state machine; `wkas` as "structural enforcer" | the relationship is *ruled*, not freeform |
| Accountability / review | verifier sub-agent; `needs-pi-review`; stall brake | fidelity is *checked* before it reaches the principal |

**The distilled core relation a name must carry:**

> A faithful executor advances an **absent principal's intent** across time, in
> **good faith**, kept **within bounds**, and is **held to account** for the
> result.

This is the legal/social concept of **delegated faithful agency** (stewardship,
trusteeship, acting-on-behalf-of-an-absent-principal). The two named failure
modes the framework exists to prevent — *drift from stated intent* and *work the
PI cannot retrace* — are precisely the two failure modes of *unfaithful agency*.

A name carries the **core relation**, not every feature; it cannot enumerate the
FSM, the stall brake, and the verifier. So candidates were ranked by **mapping
fidelity to this core**, then by configured design dimensions (ergonomics,
register, baggage).

---

## 2. Root Sources

A first pass leaned on classical roots (Greek *diadochē* "relieve the watch";
*diadosis* "hand across"; Sanskrit *paramparā* "unbroken succession"). The PI
rightly challenged the Greek/Sanskrit reflex — which the skill itself warns
against. The corrected approach: treat the concept as a query into the **whole
set of human languages**, dispatching a fan-out of six research subagents, one
per world region, each scoring finds against the same seven axes and prizing
minority/indigenous/low-resource languages as first-class.

**The striking result: independent traditions converged on two framings of the
exact relation** — strong evidence the concept is real and well-located.

**Framing A — "the agent *is* the principal":**
- Hebrew **שָׁלִיחַ *shaliaḥ*** / *shlichut* — the law of agency: *"a person's
  shaliaḥ is as himself"* (Kiddushin 41b); the agent legally embodies the
  principal. ([Shaliah, Wikipedia](https://en.wikipedia.org/wiki/Shaliah),
  [Jewish Encyclopedia: Agency](https://www.jewishencyclopedia.com/articles/894-agency-law-of))
- Amharic **እንደራሴ *enderase*** — literally *"as myself"* (*ənde-* "as" + *ras*
  "self/head"); the regent who governs as the absent sovereign's very self.
  ([Ethiopian court titles](https://en.wikipedia.org/wiki/Ethiopian_aristocratic_and_court_titles))
- Russian **наместник *namestnik*** "one set in another's place"; Sanskrit
  **प्रतिनिधि *pratinidhi*** "in the stead of" (Maratha office acting for an
  absent sovereign); Igbo *nnọchi anya* "stand in place of the eyes."

**Framing B — "entrusted with a scoped charge, answerable for it":**
- Akkadian **qēpu** — from *qiāpu* "to entrust"; the royal delegate without whom
  the king's sealed letter could not be opened.
  ([Dubovsky, Neo-Assyrian Qēpu](https://ub01.uni-tuebingen.de/xmlui/bitstream/handle/10900/153680/Dubovsky_038.pdf))
- Old Norse **umboð** (alive today in Icelandic) — *um-* "about, concerning" +
  *boð* "bidding, commission"; "mandate / legal authority to act on someone's
  behalf." In modern Icelandic *umboð* is the everyday legal term for authority
  or power of attorney to act for another, and the mandate-holder is an
  *umboðsmaður*.
  ([Wiktionary: umboð](https://en.wiktionary.org/wiki/umbo%C3%B0),
  [Wiktionary: boð](https://en.wiktionary.org/wiki/bo%C3%B0),
  [Ísland.is power of attorney](https://island.is/en/power-of-attorney))
- German **Treuhänder** "faithful hand" (trustee); Quechua **kamayuq** "one
  charged with an office; responsible" (the *khipu kamayuq* kept the
  knotted-cord state records across generations —
  [Quipu, Wikipedia](https://en.wikipedia.org/wiki/Quipu)); Sinitic **託 *taku***
  "entrust a charge to one who carries it across your absence"
  ([Wiktionary: 託](https://en.wiktionary.org/wiki/%E8%A8%97)); Persian
  **سپردن *separ/sepordan*** "entrust and hand over"
  ([Wiktionary: سپردن](https://en.wiktionary.org/wiki/%D8%B3%D9%BE%D8%B1%D8%AF%D9%86));
  Malay **amanah** "faithful sacred trust"; Tagalog **katiwala** "steward of an
  absent owner."

**Prior anchors (the bar to beat):** Arabic **wakāla / wakīl** — agency contract
explicitly for when the principal is "hindered by distance… unable to act
personally" ([AIMS](https://aims.education/study-online/wakala-islamic-finance/));
Greek **epitropos** — steward of an absent master, bound to give account
([Strong's G2012](https://biblehub.com/greek/2012.htm)); Latin **mandatum** —
mandator commissions, mandatarius executes within limits in *bona fides* and
hands over results ([Smith's Dictionary](https://penelope.uchicago.edu/Thayer/E/Roman/Texts/secondary/SMIGRA*/Mandatum.html)).

---

## 3. Candidates

Scored against the system's seven axes (✓✓ strong · ✓ partial · — weak):

| Candidate (lang) | Asym. | Intent-fid. | Good-faith/acct. | Hand-over | Bounds | Continuity | CLI | Baggage |
|---|---|---|---|---|---|---|---|---|
| **umbod** · umboð (Old Norse) | ✓✓ | ✓✓ | ✓ | ✓ | ✓✓ | ✓✓ | ✓✓ | living legal term (power of attorney) |
| qepu · qēpu (Akkadian) | ✓✓ | ✓ | ✓✓ | ✓ | ✓ | ✓✓ | ✓✓ | none, but dead-lang opaque |
| wakala · wakīl (Arabic) | ✓✓ | ✓ | ✓ | ✓ | ✓ | ✓✓ | ✓✓ | mild Islamic-finance |
| kamay · kamayuq (Quechua) | ✓✓ | ✓✓ | ✓✓ | ✓ | ✓✓ | ✓✓ | ✓ | mild (living culture) |
| shlichut · shaliaḥ (Hebrew) | ✓✓ | ✓✓ | ✓ | ✓ | ✓✓ | — | ✓ | religious (apostle/Chabad) |
| enderase (Amharic "as myself") | ✓✓ | ✓✓ | ✓ | ✓ | ✓ | ✓✓ | ✓ (8 ch) | none, archaic-imperial |
| taku · 託 (Sinitic) | ✓✓ | ✓ | ✓ | ✓ | ✓ | ✓✓ | ✓✓ | none |
| separ (Persian) | ✓ | ✓✓ | ✓✓ | ✓✓ | ✓ | ✓ | ✓✓ | none (*sipar*="shield") |
| epitrope (Greek) | ✓✓ | ✓ | ✓✓ | ✓ | — | ✓ | — opaque | classical-prestige |
| mandatum (Latin) | ✓✓ | ✓✓ | ✓✓ | ✓✓ | ✓✓ | ✓ | ✓ | *mandatary*/*mandatory* clash |

**Gain/loss of the front-runners.**
- **umbod** — *gains:* morphemes carry the two hardest axes (fidelity + bounds);
  a living, secular legal term — Icelandic *umboð* = "power of attorney to act on
  another's behalf"; ASCII, 5 chars. *Loses:* slightly less "complete" than
  mandatum/qepu on paper.
- **qepu** — *gains:* most complete semantic fusion, 4-char command. *Loses:*
  obscure dead language; ships only with a definition.
- **wakala** — *gains:* full agency contract, clean roles (muwakkil/wakil).
  *Loses:* mild Islamic-finance halo; opaque to many.
- **kamay** — *gains:* the *khipu kamayuq* record-keeper-across-generations is
  this framework's purpose made flesh. *Loses:* living-culture attribution
  caution; `-yuq` coda less English-pronounceable.

---

## 4. Morphological Family (leading candidate: `umbod`)

| Form | Word | Use |
|---|---|---|
| Framework / relation | **umbod** | the skill, the CLI, the mandate-relationship |
| Agent (executor) | **umbodsman** | the LLM agent holding the mandate |
| Principal (grantor) | **PI** (kept) / *grantor* | the human who issues the *boð* |
| The bidding/charge | **boð** | the principal's stated intent (cf. `INTENT.md`) |
| CLI command | `umbod` | replaces `wkas` |
| Commit scope | `umbod-<topic>` | replaces `wkas-<topic>` |
| Adjective slot | "umbod cycle", "the umbod protocol" | descriptive |

The **PI** term is retained — "principal investigator" is load-bearing in the
research setting and reads correctly as the grantor. Adopting *umbodsman* in
agent-facing prose is optional follow-up polish.

---

## 5. Recommendation

**`umbod`.** Among candidates that map the *whole* system (not just handoff),
it is the one that is simultaneously **high-fidelity, ergonomic, and a living,
verified legal term**:

1. **Mapping fidelity.** *boð* lexicalizes "the principal's stated bidding"
   (intent-fidelity / anti-drift) and *um-* lexicalizes "scoped to the matter"
   (bounds) — the two axes most other candidates leave to context.
2. **A living, verified legal term.** Modern Icelandic *umboð* denotes exactly
   "authority / power of attorney to act on someone's behalf" (the mandate-holder
   is an *umboðsmaður*) — confirmed against the dictionary and live government
   usage. The word already names the relation, in current use, with no coinage
   stretch.
3. **Secular, available, clean.** A real present-day legal term, free of
   religious or political baggage, with no PATH or package-name collision.

Runners-up by intent: **wakala** (the PI's standing favorite; pick for full
agency-contract framing), **qepu** (pick for maximal completeness + shortest
command, accepting obscurity), **kamay** (pick for the record-keeper-across-time
poetry, accepting attribution caution).

---

## 6. Pronunciation & Orthography

- **umbod** — "UM-bod", two syllables.
- Native orthography *umboð*; the *eth* (ð) romanizes to `d` → **`umbod`**,
  ASCII-identifier-clean, no diacritics.
- Agent noun **umbodsman** ("UM-bods-man"), from Icelandic *umboðsmaður*
  "representative / mandate-holder".

---

## 7. Provenance & validation flags

**Sources consulted:** the per-region links in §2 (Wiktionary, Strong's,
academic PDFs, Ísland.is), plus the prior-anchor sources for wakāla, epitropos,
mandatum.

**Step-5 validation performed:**
- *Collision / PATH:* no `umbod` (or `umbodsman`) binary on the local PATH.
- *Package namespace:* `crates.io/umbod` returns HTTP 404 — name is available.
- *Orthography:* ASCII-clean; romanization (`umbod`) recognizably points back to
  *umboð*.
- *Baggage:* no charged religious, political, or offensive association in the
  source language or English. (*umboð*'s core legal meaning — authority to act on
  another's behalf — was confirmed against the dictionary and Icelandic
  government usage.)

**Flag — breaking change handled downstream:** renaming the `wkas.*` git config
namespace, the `.wkas/` state dir, and the `refs/wkas/` snapshot refs breaks
already-initialized repos. This is resolved by a dedicated, self-retiring
`migrating-to-umbod` skill run across the four managed repos (see the rename
plan), not by this report.
