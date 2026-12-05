# Nexus interface rollout

The operator approved implementing the full Nexus mockup in the existing application. The loader in
[the first slice](2026-12-03-nexus-loading-design.md) is part of this rollout. The private mockup is the
design reference for the rail, slate surfaces, restrained lavender, map art, and gold replay cues.
The approved historical fixtures are the [workspace mockups](2026-12-03-nexus-mockups/index.html)
and [interactive setup mockup](2026-12-03-nexus-mockups/setup.html).

| Mockup | Product route and acceptance |
|---|---|
| Session and Direct | Home and Live show the session record, latest replay and live status. All perspective controls, data and links remain usable. |
| Archive and Match | Archive keeps filters, paging, exports and links. Match keeps score and Replay 2D, chat, draft, timeline and all detailed sections. |
| Players and Atlas | Player search, profile, identity, hero and patch detail, maps, hero changes, and all analytics keep their entry points and stable deep links. |
| Chat and analytics | Chat search and match drill-down, compare, records, trends, synergies and leagues use the same dense layered design. Empty, pending and error states stay distinct. |
| Scouting and production | Report, draft, cast and Overlay Builder use the same chrome. The operator preview is distinct from the transparent on-air output. Existing source URLs, settings and transport stay usable. |
| Share | The real PNG and standalone scouting HTML carry the D mark and match the application's typography, color and team encoding. Match name masking and every existing report section and file format remain available. |
| Settings and setup | Settings keep their existing controls. The setup wizard uses the current shipped-language manifest, detects the deployment, and reuses the identity, folder and game-data controls. Import progress stays on Welcome. |
| Download | GitHub Pages uses the same palette and D identity. The Windows download, release metadata and self-hosting links still use their existing inputs. |

The desktop rail and narrow-screen menu share the same links. Stable URLs and locale-independent
navigation IDs survive the change. English and French cover new UI labels under the current catalog
policy. Best-effort locales from the parallel language change can fall back according to that policy.
Motion honours reduced motion. The wizard preserves the setup-completed state for existing users,
keeps direct deep links reachable, and offers a skip at each step.

The gold moment uses detected fights. Select the largest takedown difference, then the largest
total takedowns, then the earliest timestamp. Opening a moment seeks the real 2D replay. The Cast
handoff provides a time and a replay link in the operator workspace. The scene controls still
decide what appears on air. A replay with no detected fight still has its ordinary match link.
The scouting HTML carries localized structural labels with offline system fonts. Names,
imported plan text, and replay data are shown as supplied.

The copy migration updates the prose baseline for replaced canvas colors, the old export
templates and query keys that the scanner now recognizes as wire data.

Verify real public replays across the app, a locally rendered PNG and offline scouting HTML, root
and prefix URLs, Windows setup and startup, and the OBS preview/source contracts. Run the three
release builds and size gates, catalog checks and existing CI. Document manual checks separately.
