# SlopMonster — Anti-AI-Slop Discipline

Eliminate predictable LLM writing tics, hollow filler, synthetic enthusiasm, and generic UI templates across prose, docs, comments, and web interfaces.

## 5 Scored Prose Categories
1. **Vocabulary:** Ban `delve`, `tapestry`, `testament`, `crucial`, `pivotal`, `paramount`, `landscape`, `realm`, `beacon`, `synergy`, `elevate`, `foster`, `nuanced`, `comprehensive`, `leverage` (`use`), `utilize` (`use`), `robust`, `seamless`.
2. **Sentence patterns:** Ban `Moreover,`, `Furthermore,`, `Additionally,`, `It's worth noting that`, `Importantly,`, `In conclusion,`, `To summarize,`, `Great question!`, `Certainly!`, `Let's dive in`, `**Concept:** explanation` bullet spam, and self-answering rhetorical questions.
3. **Punctuation:** Limit `—` (em-dashes) to genuine parentheticals; use periods or commas.
4. **Three-item lists:** Do not force clauses or adjectives into padded triplets just for rhythm.
5. **Unsupported proof (Never invent evidence):** Never fabricate customer counts, metrics, ratings, or benchmarks. If a number is missing, mark `[needs number]` — never publish an unresolved placeholder as fact.

## 4-Step Editorial Pass
1. **Purpose & structure:** Answer the reader's first question early; cut duplicate hooks.
2. **Meaning & evidence:** Every sentence adds new info; state conditions on claims; keep technical facts exact.
3. **Wording & rhythm:** Replace vague phrasing with direct verbs; vary sentence length naturally (never force a quota of fragments).
4. **Compare & verify:** Check links, commands, and facts survived edits untouched.

## UI & Web Design Anti-Slop
When building interfaces (`frontend-design/`), reject generic AI-generated frontend patterns:
- **Banned visual clichés:** Unrequested purple/indigo SaaS neon gradients, gratuitous glassmorphism (`backdrop-blur` on every card), glowing neon borders, pure `#000000` black, and rainbow pill badges.
- **Banned layout clichés:** Repetitive 3-column icon-above-title feature grids, fake metric counters (`99.9% uptime`, `10k+ users` unless backed by real data), and generic hero+3-cards boilerplate.
- **Banned placeholder copy:** Never ship `Acme Corp`, `Elevate your workflow`, `Seamless experience`, `Next-gen`, or `Lorem ipsum` — write real, domain-specific copy.
- **Craft check:** Vary section rhythm to fit content, verify `>=4.5:1` contrast, and test mobile + desktop layouts before reporting done.
