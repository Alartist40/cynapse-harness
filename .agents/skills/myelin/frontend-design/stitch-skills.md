# Stitch-Skills — `DESIGN.md` Source of Truth & Taste Rules

Adapted from `google-labs-code/stitch-skills` (`taste-design`, `design-md`, `site-md`) to keep multi-page UIs cohesive and non-generic.

## Rules
1. **`DESIGN.md` & `SITE.md`:** For multi-page UIs, lock color hexes + functional roles, typography stacks, spacing rhythm, radii, and page inventory (`SITE.md`) before generating components.
2. **Atmosphere calibration:** Define **Density** (airy / balanced / cockpit-dense), **Variance** (symmetric / offset asymmetric), and **Motion** (restrained / fluid CSS / choreographed) to match the product.
3. **Color constraints:** Max 1 accent color (<80% saturation) over a consistent neutral base (Zinc/Slate — no warm/cool gray drift). Never use pure `#000000` (use Off-Black / Zinc-950). AI purple/blue neon glows are banned.
4. **Typography constraints:**
   - Creative/brand UIs: ban `Inter` and generic serifs (`Times`, `Georgia`, `Garamond`); prefer distinctive sans (`Geist`, `Outfit`, `Satoshi`, `Cabinet Grotesk`) or modern editorial serif (`Fraunces`, `Instrument Serif`).
   - Dashboards/workbenches: Sans + Mono only (`Geist` + `Geist Mono` or `Satoshi` + `JetBrains Mono`); use monospace for numbers when density is high.
5. **Stitch MCP (when available):** If a Stitch MCP server is configured in the host harness, use it to inspect/generate layouts before translating to minimal native HTML/CSS/React.
