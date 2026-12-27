# Design drafts

Name, logo and UI drafts for Kalibri (name and logo decided 2026-12-27). The other two concepts document the
choice. Nothing here is code of the app. All data in the mockups is invented; serial numbers are placeholders (`XYZ12345`).

## Files

| File | Content |
|------|---------|
| `names.md` | 15 name candidates, the top 3, the choice (Kalibri) and the colour palette of each logo concept |
| `logo-kalibri-light.svg`, `-dark.svg`, `-icon.svg` | Chosen concept: hummingbird |
| `logo-lagerfeuer-light.svg`, `-dark.svg`, `-icon.svg` | Alternative: flame over a storage box |
| `logo-schuss-und-haben-light.svg`, `-dark.svg`, `-icon.svg` | Alternative: T-account with target ring and tally marks |
| `mockups.html` | All screens in one file, with the chosen name and logo. Open it in a browser; no network needed |

Logo files: `light` is for light backgrounds, `dark` for dark ones (same shapes, lighter colours), both with a
transparent background, 64 × 64 viewBox like the Gefuel logo. `icon` is the simplified mark on a filled, rounded
tile for favicon and PWA use. For a maskable PWA icon the tile has to be exported without rounded corners and with
the mark scaled to the inner 80 %.

## Screens in `mockups.html`

1. Sign-in (local account, optional SSO button, language switch) and dashboard, phone and desktop
2. Inventory: desktop list with detail panel, phone detail with accessories
3. Ammunition: boxes grouped by brand + calibre, and the form "purchase of N boxes"
4. Range session on the phone: lines with weapon, ammunition and counter, and the ammunition picker
5. Event settlement: desktop matrix and phone summary per person

The two buttons at the top of the page switch the appearance (auto, light, dark) and hide or show sensitive values.
The eye buttons inside the frames do the same. Nothing else is interactive.

## Design decisions

**Phone first for logging, desktop for tables.** The phone has a bottom tab bar with five entries; the middle one
is the round "Schiessen" button, because logging a session is the action done under the worst conditions (one
hand, standing, poor reception). The desktop has a side bar and uses tables, with a detail panel next to the list.

**Hide sensitive values.** Serial numbers, prices and amounts are marked as sensitive and are replaced by a grey
block while the switch is on. The mockups start with it on, which is the proposed default. On the detail page a
single serial number can be revealed without revealing everything. In the mockup the values are only covered by
CSS; in the app the server should not send them while they are hidden.

**Boxes keep their numbers.** Ammunition is shown the way the boxes are labelled: grouped by brand + calibre,
numbered upwards inside the group. Empty boxes stay visible (greyed) and can be filtered out. The purchase form
says which numbers it will create, so they can be written on the boxes.

**Oldest box first.** The session form proposes the oldest box that still has rounds, in the calibre of the chosen
weapon. If the count is larger than what is left, the rest is taken from the next box and the split is shown before
saving. Foreign ammunition counts for the weapon but is not deducted.

**Settlement with a visible checksum.** Every row shows the difference between the cost and the sum of the shares,
as in the current spreadsheet, and the header shows one badge for the whole settlement. Splitting by round share
can leave a rounding rest of one or two Rappen; it is given to the shares with the largest remainder and the row
says so. The numbers in the mockup are an invented event with three participants and add up.

**Typography.** System font stack (`system-ui, -apple-system, "Segoe UI", Roboto, …`): no font files, no requests
to other servers, and the app looks native on each device. Tabular figures for all numbers so columns line up.
Sizes: 16 px body, 13 px secondary, 12 px for badges and table headers; inputs are 16 px so iOS does not zoom.

**Spacing and sizes.** 4 px grid; cards with 14–16 px padding and 14 px radius; touch targets at least 44 px
(buttons 44–52 px, counter buttons 64 px, list rows 52 px). The phone frame is 390 px wide.

**Icons.** Inline SVG from one sprite in the page (`<symbol>` + `<use>`), 24 px grid, 2 px stroke, `currentColor`.
No icon font and no external file. Ammunition uses two neutral cartridge outlines; there is no weapon pictogram.

**Colour.** One hue for quantities (bars are always the primary colour), brass only for "low", red only for
"empty" and errors, green badges for "OK/active/paid". Each state also has a word and, where it warns, an icon, so
no state is shown by colour alone. Text colours meet WCAG AA in both modes; the ratios are in `names.md`. Dark mode
follows the system setting and can be forced.

**Language.** German (Swiss spelling without ß, terms like Schiessen, Anlass, Schachtel, Standmiete), amounts as
`CHF 1'234.50`, dates as `19.12.2026`. English is planned as the second language; the sign-in page shows the
switch.

## Checks done

- All SVG files parse as XML; `mockups.html` has balanced tags and loads no external resource.
- The page and the logos were rendered with a headless Chromium in light and dark mode and looked at, including
  the logos at 16, 32 and 48 px.
- Not checked: real devices, Safari and Firefox, screen readers, keyboard use.
