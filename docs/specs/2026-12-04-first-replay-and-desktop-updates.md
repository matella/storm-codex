# First replay, review, and desktop updates

The operator approved the follow-up to the Nexus redesign on 2026-12-04. Work starts from
the Nexus review branch. Use the committed public replay fixtures and a disposable database
to validate the journey.

- The download page offers the newest published stable desktop release and shows a real
  Replay 2D example, Windows x64 requirements, and a route to self-hosting and the example
  for Mac readers. The sample is accessible without installation and uses public fixture data.
- Setup and Welcome offer a review link as soon as a replay is indexed. The remaining import
  continues in the background. Empty libraries explain how to add a folder and offer the sample.
  Rejects and duplicates are not counted as successful imports by the link.
- The desktop updater reports download and signature-verification phases. An operator can
  defer the restart, retry a failed download, and inspect release notes. The signed installer
  flow and shutdown safety remain authoritative. Pages publishes a desktop-only copy of the
  signed updater manifest. Newly built clients try it before the legacy GitHub URL, which
  must continue to resolve to the stable desktop release for already installed clients.
- Replay 2D can jump between real fights, objectives, and mercenary camps, and copy the
  current timestamp's URL. A match can return to the archive's most recent filters in the
  same tab, with versioned URL parameters remaining the source of truth.
- The OBS editor owns the preview iframe's scale. It keeps a 1920 × 1080 source, scales it
  to the measured canvas, and verifies visible content on saved-layout reload and resize.
  Test at both app URL bases. Actual broadcast sources keep their existing layout protocol.

Verify fresh startup with replays, an empty folder, and a rejected replay. Exercise upgrade
progress, retry and deferral, and download selection alongside a server release. Check
desktop and mobile download layouts, keyboard replay controls, and the OBS browser
regression. Signed production installation and on-air acceptance require the real clients.
