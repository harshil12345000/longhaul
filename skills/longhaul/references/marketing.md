# Marketing work

## Purpose

This file says when and how Longhaul uses marketing skills (the marketingskills collection), and what it must never do on its own. Load it when a unit is tagged `marketing` or the charter names SEO, copy, conversion, positioning or launch pages.

**Assumption this encodes:** a marketing skill gives better drafts than an unguided agent, as long as it reads true facts about the product first and cannot act outside the repo. If outward actions ever get safe undo, loosen section 4.

## 1. When to load a marketing skill

Load one only for marketing tasks:

- SEO: audits, schema, site structure, AI search visibility.
- Copy: pages, emails, ad text, microcopy, editing.
- CRO: signup, onboarding, pricing page, forms.
- Positioning and launch: comparison pages, launch plans.

Do not load them for ordinary product code or app UI. Install only a subset and pin a version (see `skill-chain.md`). If no marketing skill is installed, do the work with the copy rules and the taste checks in `taste.md`, and say that no marketing skill was used.

Routing:

- SEO bad or unknown: SEO audit first, then schema and site architecture.
- New or rewritten text: copywriting, then copy-editing.
- Funnel or conversion: CRO, with signup and onboarding.
- Launch or comparison pages: launch and competitors.

## 2. The shared product marketing context file

Every marketing skill reads one context file first. It holds the product, audience, problems, competitors, differentiation, objections, customer language, brand voice, proof points and goals. In the collection it lives at `.agents/product-marketing.md`. Check the install for the exact location it uses.

At intake for a marketing task:

1. If the file exists, read it. Ask only for what is missing.
2. If it does not exist, **auto draft it from the repo** (README, docs, the product's own pages) and mark every guess as `assumption`.
3. Never invent facts. No made up statistics, reviews, customer names, awards or prices. A claim with no source is written as a placeholder and parked, with the evidence that would unlock it.
4. Record it in the run evidence and the report. Version it and keep a short change log in the file.
5. A wrong context file spreads errors into every skill, so the plan reviewer checks it.

Learnings (what worked, what did not) are proposed as rows. The user approves them. The agent does not add active rules by itself.

## 3. Writing rules for marketing copy

- Truth first. Every claim is supportable from the repo or a cited source.
- No placeholders in built pages. A call to action points to a real destination, or the unit is parked.
- The repo's writing rules and the stricter of the two dash rules apply (see `skill-chain.md`, copy order).
- Check each headline against three questions: can you picture it, can you prove it, could a competitor say the same? If a competitor could, rewrite it.
- Cover every state (empty, error, success) and every page in scope. Run the copy lint on all of it.

## 4. Outward actions are always held, drafts only

Anything that leaves the repo or touches the outside world is **held**, at every autonomy level, whatever the marketing skill suggests:

- Publishing a page, post or ad.
- Spending money (ads, tools, domains, promotions).
- Sending anything (email, SMS, social, outreach, directory or press submissions).
- Changing settings in an external system (analytics, a CMS, an ad account).

What Longhaul does instead:

1. Write the draft into `RUN_DIR/evidence/outward/<unit>-<n>.md` (for a page, the built branch in the repo is the draft).
2. Add a row to `decisions.tsv` with class `user_challenge`, `default_taken: held`, and how to approve it.
3. List it under "Held outward actions" in the report.
4. The user performs or approves it. Even a yes in the morning is a human action, not a Longhaul one. Longhaul does not push the send button.

Marketing loops (recurring agent jobs) are not set up by Longhaul. If asked, write the plan as a draft and park it. Anything with a spend or send cap, an escalation list or a kill switch needs a human to own it.
