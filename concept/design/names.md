# Name candidates

Decided 2026-12-27: **Kalibri**. The working title before that was "Ammo ERP". The owner's projects use pun names (such as Gefuel), so the
candidates below follow that pattern. Selection rules: calm ledger tone, nothing aggressive or militaristic, fine
on a public GitHub profile, short slug, no clash with a known product.

Collision check: one web search per name for the top 3 and two runners-up (December 2026). This is not a trademark
search, and the availability of the GitHub repo name and of domains was not checked. All other names are
**unchecked**.

## Candidates

| # | Name | Pun | Pros | Cons | Repo slug | Collisions |
|---|------|-----|------|------|-----------|------------|
| 1 | **Kalibri** | *Kaliber* + *Kolibri* (hummingbird) | Short, reads the same in German and English; gives a mascot; the logo shows no weapon at all; a hummingbird stands for small, exact, light | Says "calibre" but not "inventory"; sounds like the font *Calibri* and is one letter from *Kolibri* | `kalibri` | No software named Kalibri found. Near names: Kolibri (learning platform, learningequality/kolibri), Kalibro (calibration records, SourceForge), Calibri (Microsoft font) |
| 2 | **Lagerfeuer** | *Lager* (stock) + *Feuer* (fire, "Feuer frei"); together: campfire | Real, warm word; covers stock and shooting; fits the evenings with friends that the settlement is for; simple logo | A correctly spelled common word: hard to search for, less "made-up" than the other project names; English speakers miss the pun | `lagerfeuer` | No software or app of this name found |
| 3 | **Schuss & Haben** | *Soll und Haben* (debit and credit) with *Schuss* | The most exact description: a ledger of rounds bought and rounds shot, plus the settlement; very "tidy bookkeeping" | German only; two words and an ampersand make slug, logo text and app name awkward; long on a home screen | `schuss-und-haben` | None found (*Soll und Haben* is a 19th-century novel, no conflict) |
| 4 | Ammount | *Ammo* + *amount* | English, instantly clear, same misspelling trick as Gefuel | Looks like a typo; "Ammo" in the name is the most weapon-forward of the list | `ammount` | No product found; many "Ammo…" tracker apps exist (AmmoKeep, Ammofy, AmmoDB) |
| 5 | Munitiös | *Munition* + *minutiös* (meticulous) | Strong German pun, describes the owner's bookkeeping style | Umlaut: slug becomes `munitioes`; does not work in English | `munitioes` | None found |
| 6 | Patronat | *Patrone* (cartridge) + *Patronat* (patronage) | Real word, calm, sounds official | Pun is weak; in Switzerland "Patronat" is used for sponsored events | `patronat` | unchecked |
| 7 | Schachtelhalm | *Schachtel* (box, the friend's own word) + *Schachtelhalm* (horsetail plant) | Friendly plant logo built from stacked boxes; no weapon reference | Long, German only, needs an explanation | `schachtelhalm` | unchecked |
| 8 | Hülsenfrucht | *Hülse* (case) + *Hülsenfrucht* (legume) | Funny, self-ironic, pea-pod logo | Umlaut; silly rather than tidy | `huelsenfrucht` | unchecked |
| 9 | Ammonit | *Ammo* + *Ammonit* (fossil); the spiral looks like a target | Mascot-like logo, calm | Ammonit is an existing German company (wind measurement, publishes open source); Ammonite is a known Scala tool | `ammonit` | **Collision found** |
| 10 | Magaziner | *Magazin* (magazine and store room) + Swiss *Magaziner* (storekeeper) | Swiss, describes the job of the app | Is also a surname of public figures; needs Swiss context | `magaziner` | unchecked |
| 11 | Calibrary | *Calibre* + *library* | Catchy in English | "calibre library" is the standard phrase of the e-book app Calibre: search results would be useless | `calibrary` | **Collision likely** |
| 12 | Brasstacks | *Brass* (cases) + "down to brass tacks" (the exact facts) | Good ledger meaning in English | Common company name; idiom unknown to German speakers | `brasstacks` | unchecked |
| 13 | Schussrechnung | *Schuss* + *Schlussrechnung* (final settlement) | Fits the settlement part exactly | Covers only one of four modules; long | `schussrechnung` | unchecked |
| 14 | Bulletin | *bullet* + *bulletin* (report) | Calm real word in both languages | Very generic, many products; "bullet" inside | `bulletin` | unchecked |
| 15 | Ammortise | *Ammo* + *amortise* | Cost-accounting meaning | Reads as a typo, hard to spell on the phone | `ammortise` | unchecked |

## Top 3

1. **Kalibri** (recommended)
2. **Lagerfeuer**
3. **Schuss & Haben**

### Recommendation: Kalibri

- It follows the pattern of the other projects most closely: one made-up word, a real word bent by one letter, with
  an animal that becomes the logo.
- It is the only top candidate whose name and logo carry no weapon reference a stranger would notice. On a public
  profile it reads as "a bird app"; the people who use it get the calibre pun.
- It works in German and English and is short enough for a home-screen label, a repo slug and a container name.
- The hummingbird fits the product promise: small, exact, quick to use at the range.

Known weakness: the sound-alike names (Kolibri, Calibri). Neither is in the same field, and the spelling with
"Ka…ibri" is distinct in search and as a slug. If the owner sees this as too close, **Lagerfeuer** has no collision
at all, at the price of being a common word.

**Schuss & Haben** is the best description of the app, and could live on as the tagline or as the name of the ledger
view ("Schuss und Haben" as the stock movements page) whichever name wins.

## Logos and palettes

One concept per top-3 name; files are `logo-<name>-light.svg`, `-dark.svg`, `-icon.svg`. Contrast ratios are WCAG
2.x, computed; AA for normal text needs 4.5.

### Kalibri: hummingbird

A hovering hummingbird from three flat shapes: body, wing, throat patch in brass (the colour of a cartridge case,
the only reference to the subject).

| Role | Light | Contrast | Dark | Contrast |
|------|-------|----------|------|----------|
| Primary (body, links, buttons) | `#0f6b57` | 6.4 on `#ffffff` | `#58d6b0` | 9.1 on `#18211e` |
| Secondary (wing, not for text) | `#3fa98a` | – | `#2f9c80` | – |
| Accent brass (throat, low-stock bar, not for text) | `#d39a2d` | – | `#f0b94a` | 9.2 on `#18211e` |
| Text | `#14211d` | 15.6 on `#f6f8f7` | `#e6efeb` | 15.6 on `#0f1614` |
| Muted text | `#55655f` | 6.2 on `#ffffff` | `#9db0a9` | 7.2 on `#18211e` |
| Warning text on warning tint | `#7a5200` on `#fbf1dc` | 6.2 | `#f0b94a` on `#33290f` | 8.0 |
| Danger text | `#b3261e` | 6.5 on `#ffffff` | `#ff8a80` | 7.2 on `#18211e` |
| Background / surface | `#f6f8f7` / `#ffffff` | | `#0f1614` / `#18211e` | |

Icon: white bird on a `#0f6b57` tile with a mint wing (`#8fe0c4`) and brass throat (`#f0b94a`).

### Lagerfeuer: flame over a storage box

A box with a lid and a label slot (the "Lager"), a two-tone flame above it.

| Role | Light | Contrast | Dark | Contrast |
|------|-------|----------|------|----------|
| Slate (box, text, buttons) | `#33475b` | 9.6 on `#ffffff` | `#a9bdd0` | 9.3 on `#12181e` |
| Ember (flame; logo only at this value) | `#d1491a` | 4.5 (not for small text) | `#f0672f` | – |
| Ember as text / links | `#b83c12` | 5.7 on `#ffffff` | `#ff8552` | 7.4 on `#12181e` |
| Glow (inner flame, not for text) | `#f6a623` | – | `#ffc04d` | – |

Icon: flame and white box on a `#263645` tile.

### Schuss & Haben: T-account

A ledger page with a T-account: a target ring on the debit side (Schuss), tally marks on the credit side (Haben).

| Role | Light | Contrast | Dark | Contrast |
|------|-------|----------|------|----------|
| Ink (frame, T, text, buttons) | `#1f3a5f` | 11.5 on `#ffffff` | `#a8c4ea` | 10.3 on `#0e1520` |
| Ledger red (ring, tally stroke, alerts) | `#b3262d` | 6.5 on `#ffffff` | `#ff7b7b` | 7.3 on `#0e1520` |

Icon: white T with a ring and two tally strokes on a `#1f3a5f` tile (the frame and the diagonal stroke are dropped
so it stays readable at 16 px).
