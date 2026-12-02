---
name: frontend-design
description: >
  Intentional UI/web design discipline combining ai-design-skills (Design Brief
  & Visual System), stitch-skills (DESIGN.md source of truth & Stitch MCP bridge),
  and SlopMonster UI anti-slop rules. Auto-activates when building UI/frontend.
---

# Frontend & Design Discipline

**Trigger:** Activate only when building UI, web pages, dashboards, or visual components. Costs 0 tokens on backend/CLI/ops tasks.

## Execution Order
1. **Design Brief (`ai-design-skills.md`):** Clarify audience, primary user action, visual tone, and constraints before writing markup/CSS.
2. **Design Tokens (`stitch-skills.md`):** For multi-page UIs, lock tokens/typography/spacing in `DESIGN.md` (and use Stitch MCP if configured).
3. **Visual System (`ai-design-skills.md`):** Lock typography, spacing rhythm, constrained color palette, contrast (`>=4.5:1`), and purposeful motion.
4. **UI Anti-Slop (`../response-optimiser/slopmonster.md`):** Reject generic AI SaaS templates, fake metrics, and placeholder copy.
5. **Native-First (`../token-optimisation/ponytail.md`):** Use native HTML (`<dialog>`, `<details>`, `<input>`) and modern CSS (`grid`, `flex`, `:has()`, variables) before adding UI libraries.
