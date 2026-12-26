---
name: Orko
description: Wallet, full node and CPU miner in one window, drawn as a redacted record. The network sees the bar; the owner reads under it.
colors:
  manila: "#E6CF98"
  manila-rule: "#D6BB7A"
  manila-hover: "#DCC388"
  manila-text: "#574720"
  paper: "#F3F0E8"
  paper-hover: "#E9E4D7"
  field: "#FBFAF6"
  hairline: "#CFC8B6"
  ink: "#141414"
  ink-secondary: "#5C584F"
  typed-line: "#8D877A"
  veil: "#DAD2BF"
  veil-deep: "#C9BFA6"
  press-blue: "#2C3E8F"
  press-blue-deep: "#22317A"
  stamp-red: "#B02A1F"
  ledger-green: "#2F6B3A"
  ledger-green-on-bar: "#8CC49A"
typography:
  display:
    fontFamily: "Archivo, system-ui, sans-serif"
    fontSize: "44px"
    fontWeight: 800
    lineHeight: 1
    letterSpacing: "-0.03em"
  headline:
    fontFamily: "Archivo, system-ui, sans-serif"
    fontSize: "34px"
    fontWeight: 800
    lineHeight: 1.1
    letterSpacing: "-0.02em"
  page-title:
    fontFamily: "Archivo, system-ui, sans-serif"
    fontSize: "28px"
    fontWeight: 800
    lineHeight: 1.1
    letterSpacing: "-0.02em"
  title:
    fontFamily: "Archivo, system-ui, sans-serif"
    fontSize: "24px"
    fontWeight: 800
    lineHeight: 1.15
    letterSpacing: "-0.02em"
  body:
    fontFamily: "Archivo, system-ui, sans-serif"
    fontSize: "15px"
    fontWeight: 400
    lineHeight: 1.45
  body-strong:
    fontFamily: "Archivo, system-ui, sans-serif"
    fontSize: "15px"
    fontWeight: 700
    lineHeight: 1.45
  small:
    fontFamily: "Archivo, system-ui, sans-serif"
    fontSize: "13px"
    fontWeight: 400
  label:
    fontFamily: "Archivo, system-ui, sans-serif"
    fontSize: "12px"
    fontWeight: 700
    letterSpacing: "0.1em"
  figure-hero:
    fontFamily: "Courier Prime, ui-monospace, monospace"
    fontSize: "72px"
    fontWeight: 700
    lineHeight: 1
    letterSpacing: "-0.03em"
    fontFeature: "tnum"
  figure-record:
    fontFamily: "Courier Prime, ui-monospace, monospace"
    fontSize: "44px"
    fontWeight: 700
    lineHeight: 1.05
    letterSpacing: "-0.02em"
    fontFeature: "tnum"
  figure:
    fontFamily: "Courier Prime, ui-monospace, monospace"
    fontSize: "15px"
    fontWeight: 700
    fontFeature: "tnum"
  record:
    fontFamily: "Courier Prime, ui-monospace, monospace"
    fontSize: "13px"
    fontWeight: 400
rounded:
  none: "0px"
spacing:
  hair: "4px"
  xs: "8px"
  sm: "12px"
  md: "16px"
  lg: "22px"
  xl: "28px"
  gutter: "40px"
  gutter-narrow: "16px"
  rail: "232px"
  titlebar: "36px"
components:
  button-primary:
    backgroundColor: "{colors.press-blue}"
    textColor: "#FFFFFF"
    typography: "{typography.body-strong}"
    rounded: "{rounded.none}"
    padding: "10px 18px"
  button-primary-large:
    backgroundColor: "{colors.press-blue}"
    textColor: "#FFFFFF"
    rounded: "{rounded.none}"
    padding: "14px 26px"
  button-primary-hover:
    backgroundColor: "{colors.press-blue-deep}"
  button-secondary:
    backgroundColor: "transparent"
    textColor: "{colors.press-blue}"
    typography: "{typography.body-strong}"
    rounded: "{rounded.none}"
    padding: "10px 18px"
  button-disabled:
    backgroundColor: "transparent"
    textColor: "{colors.typed-line}"
    rounded: "{rounded.none}"
  button-cancel:
    backgroundColor: "transparent"
    textColor: "{colors.stamp-red}"
    rounded: "{rounded.none}"
    padding: "10px 18px"
  input:
    backgroundColor: "{colors.field}"
    textColor: "{colors.ink}"
    typography: "{typography.body}"
    rounded: "{rounded.none}"
    padding: "10px 12px"
  rail:
    backgroundColor: "{colors.manila}"
    textColor: "{colors.ink}"
    width: "{spacing.rail}"
  rail-item:
    backgroundColor: "transparent"
    textColor: "{colors.ink}"
    padding: "11px 24px"
  rail-item-hover:
    backgroundColor: "{colors.manila-hover}"
  rail-item-active:
    backgroundColor: "{colors.paper}"
    textColor: "{colors.ink}"
  privacy-band:
    backgroundColor: "{colors.bar}"
    textColor: "{colors.paper}"
    padding: "24px 28px"
  network-slip:
    backgroundColor: "{colors.paper}"
    textColor: "{colors.ink}"
    typography: "{typography.record}"
    padding: "16px 18px"
  warning-block:
    backgroundColor: "{colors.paper}"
    textColor: "{colors.ink}"
    rounded: "{rounded.none}"
    padding: "10px 14px"
  sheet:
    backgroundColor: "{colors.paper}"
    textColor: "{colors.ink}"
    rounded: "{rounded.none}"
    width: "520px"
  chip:
    backgroundColor: "transparent"
    textColor: "{colors.ink}"
    rounded: "{rounded.none}"
    padding: "1px 6px"
  chip-own:
    backgroundColor: "{colors.ink}"
    textColor: "{colors.paper}"
  status-pill-ok:
    backgroundColor: "{colors.ledger-green}"
    textColor: "#FFFFFF"
    padding: "4px 10px"
  toast:
    backgroundColor: "{colors.ink}"
    textColor: "{colors.paper}"
    padding: "12px 16px"
---

# Design System: Orko

## Overview

**Creative North Star: "The Redacted Record"**

The network only ever sees a redacted record; the owner reads under the bar. Every surface is a piece of office paper: the left rail is manila folder board, the work area is record paper, text is carbon ink, and the one signature material is the veil: a soft paper-toned strip laid over the figures a stranger would want to read. Privacy is not described with shields or glows; it is drawn, literally, as veils over values. The home screen opens with a light privacy sheet and a paper slip showing what the network saw of your last payment, every field veiled. (Revised 23 December 2026 at the owner's request: the black bars and hard-step motion read as harsh, so the veil replaced them.)

The world is flat, square and ruled. There is no gradient, no rounded card, no glowing accent and no dark dashboard. Hierarchy comes from heavy grotesque headings, typewriter figures, and 2px ink rules that divide the page like a filled-in form. Colour is rationed: three hues exist and each has exactly one meaning, so the eye learns quickly that blue can be pressed, red stops something, and green means connected or confirmed. State is carried by the form of a rule rather than by colour or icons.

Motion is soft and settled. A veil is laid on from the left and wiped off to the right with one exponential ease-out (`cubic-bezier(.22, 1, .36, 1)`, 0.34s on, 0.52s off, with a short fade); flashes of manila mark new rows and fade out. The tone is a records office, calm and exact, never a spy film.

**Key Characteristics:**
- Manila rail (232px) beside record paper; no large black surfaces.
- Archivo for the interface, Courier Prime for every figure, address, hash and record.
- Square corners everywhere; 2px ink rules for structure, 1px hairlines for row division.
- State by rule form: solid settled, dashed waiting, dotted maturing, struck cancelled, red dashed at risk.
- Veils ease on and off; "Hide balance" lays veils over the real figures.
- Non-modal transaction record that fills the work area instead of a floating dialog.

## Colors

A paper-and-ink palette of warm neutrals with three single-purpose hues; colour is a signal, never decoration.

### Night record (default since 26 December 2026)
The owner chose dark as the base. The world is unchanged, only lit differently: the same folder and record read under a desk lamp. `:root` carries the night palette; the original day palette below lives on as `:root[data-tema="acik"]` for a later setting. Every colour is a token, so the two palettes swap whole.

| Role | Night | Day |
|---|---|---|
| Folder board (rail, gate) | dark kraft `#211C13` | manila `#E6CF98` |
| Text on the board | manila `#BCA57A` | `#574720` |
| Record paper (work area) | `#15140F` | `#F3F0E8` |
| Inputs, sheets in sheets | `#1C1A15` | `#FBFAF6` |
| Hairlines | `#36332B` | `#CFC8B6` |
| Ink | warm off-white `#EEE8D8` | carbon `#141414` |
| Secondary text | `#A8A293` | `#5C584F` |
| Veil / veil on privacy sheet | `#2B271E` / `#3D3729` | `#DAD2BF` / `#C9BFA6` |
| Just-changed highlight (`--vurgu`) | lamp-lit manila `#3E3321` | manila |
| Pressable / hover | `#93A5F2` / `#B3C0F8` | `#2C3E8F` / `#22317A` |
| Cancel, errors | `#EC8273` | `#B02A1F` |
| Connected, confirmed | `#8BCB98` | `#2F6B3A` |
| Text on a filled hue (`--ters`) | `#12110D` | white |

- In the night palette, filled blue, red and green carry dark text (`--ters`), never white.
- The QR code keeps a white plate in both palettes so cameras can read it.
- The Orko mark's veil takes the colour of the surface under it (`.orko-ort`): manila board in the rail and gate, paper elsewhere.

### Primary
- **Ink Blue** (press-blue): the only colour for things you can press: primary button fills, secondary button outlines and labels, text links, the hide-balance eye, focus rings, the text caret, and the switch when on. Hover deepens to **Deep Ink Blue** (press-blue-deep).

### Secondary
- **Stamp Red** (stamp-red): cancel and errors only. The "Cancel…" link on a pending row, the cancel box in a transaction record, error text, the at-risk rule, the red warning block border, and the window close hover.

### Tertiary
- **Ledger Green** (ledger-green): connected and confirmed only. The solid privacy rule in the rail when Tor is open, the "Running" status pill, a finished proof line, a confirmed address check, a completed word counter. On the dark toast it lightens to **Ledger Green on Bar** (ledger-green-on-bar).

### Neutral
- **Manila Folder Board** (manila): the rail, the gate background, the mobile tab bar, and the one-beat flash on a new row. **Manila Rule** (manila-rule) draws rules on the board; **Manila Hover** (manila-hover) is rail hover; **Manila Text** (manila-text) is secondary text on the board.
- **Record Paper** (paper): the work area, sheets, the network slip, and the active rail item (the paper tab pulled out of the folder). **Paper Hover** (paper-hover) is row hover on paper.
- **Field White** (field): inputs, and sheets laid inside sheets (block record fill, the network side of the privacy sheet).
- **Hairline** (hairline): 1px row dividers, pending journey stops, disabled outlines, scrollbars.
- **Carbon Ink** (ink): all primary text, 2px structural rules, solid state rules, the spendable half of the balance bar, toasts.
- **Ink Secondary** (ink-secondary): secondary text on paper, labels, timestamps, fractional digits of the balance.
- **Typed Line** (typed-line): the faint typed lines inside block records, cancelled rules, disabled text.
- **Veil** (veil): the strip over a hidden value on paper. **Veil Deep** (veil-deep) is the same veil on lighter sheets (privacy sheet, dialogs, the network slip), the brand mark and text selection.

### Named Rules
**The One Meaning Rule.** Blue means pressable, red means cancel or error, green means connected or confirmed. A hue never appears for any other reason, and nothing pressable is drawn in red or green except the cancel action itself.

**The Veil Is Hiding Rule.** The veil tone means a value is hidden. It is not a card fill or a theme colour. If a veil covers something, it is hiding a value.

## Typography

**UI Font:** Archivo (with system-ui, sans-serif), self-hosted, weights 400–800
**Figure Font:** Courier Prime (with ui-monospace, monospace), self-hosted, weights 400 and 700

**Character:** A dense, heavy grotesque for headings and controls set against a typewriter face for everything that is a number or a record. The pairing reads as a form filled in by a machine: the labels are printed, the values are typed.

### Hierarchy
- **Display** (800, 44px, 1, −0.03em): the Orko wordmark on the gate sheet only (36px on narrow phones).
- **Headline** (800, 34px, 1.1, −0.02em): the privacy band statement, "You are private." (28px under 900px).
- **Page Title** (800, 28px, 1.1, −0.02em): each page's heading above its 2px ink rule. Gate headings sit at 27px.
- **Title** (800, 24px, 1.15, −0.02em): sheet and record headings; 22px for the explorer detail heading.
- **Body** (400, 15px, 1.45): everything else. Secondary copy keeps the size and drops to Ink Secondary. Prose holds to 46–72ch.
- **Small** (400, 13px): hints, field notes, chip captions.
- **Label** (700, 12px, 0.1em, uppercase): field and column labels ("BALANCE", "RECENT", table heads, definition terms in stat strips, the slip heading). Always a label for data beneath it.
- **Figure Hero** (Courier Prime 700, 72px, 1, −0.03em, tabular): the balance; fractional digits at 36px in Ink Secondary (52px / 26px under 900px).
- **Figure Record** (Courier Prime 700, 44px, 1.05): the amount at the head of a transaction record.
- **Figure** (Courier Prime 700, 13–20px, tabular): amounts in rows, stat values, recovery words.
- **Record** (Courier Prime 400, 12–15px): addresses, hashes, network status line, the hop line, the network slip.

### Named Rules
**The Typed Figure Rule.** Every amount, address, hash, block height, count and recovery word is set in Courier Prime with tabular numerals. Archivo never sets a figure.

**The One Size Activity Rule.** Activity rows use a single size (15px) for title, detail, amount and time. Rank is carried by weight (700 for the title and amount, 400 for the rest) and by Ink Secondary, never by a smaller font.

## Layout

The desktop app is a two-column shell: a fixed 232px manila rail and a fluid paper work column. A 36px frameless title bar floats over both; the network line in it is set in Courier Prime. Pages pad 18px 40px 32px and start with a page title over a 2px ink rule. The home page stacks three rows: the privacy band, the money block (balance on the left, actions bottom-right, closed by a 2px rule), and the recent list, which takes the remaining height.

Pages are sized to the window rather than scrolled where possible: lists paginate instead of growing. Blocks uses a 330px hero column beside a card gallery (auto-fill, 176px minimum). Explorer uses a table beside a 420px detail column divided by a 2px rule. Node uses a two-column panel grid with 30px by 44px gaps.

Spacing runs on small steps (4, 8, 12, 16, 22, 28, 40px); rows are padded 12–13px top and bottom and divided by 1px hairlines.

**Responsive.** At 1180px, side columns narrow. At 900px, the rail disappears: the title bar grows to 48px and shows the wordmark plus icon buttons, a five-tab manila bar fixes to the bottom (64px plus safe area, active tab is a paper tab), every grid collapses to one column, the band stacks the slip under the statement, and page gutters drop to 16px. At 640px the recovery words go to three columns and sheet padding tightens. The minimum window is 380×640.

### Named Rules
**The Folder Tab Rule.** The active navigation item is the record paper pulled out of the folder: Paper fill on manila, 800 weight, bleeding 1px over the rail edge. On mobile the same applies to the bottom tab.

## Elevation & Depth

The world is flat. Depth comes from material, not light: manila board sits behind paper, field white sits on paper, the veil sits on top of hidden values. Rules do the work shadows would do elsewhere.

### Shadow Vocabulary
- **Gate sheet** (`box-shadow: 0 22px 48px -28px rgba(70, 52, 10, .55)`): the onboarding sheet laid on the manila board.
- **Modal sheet** (`box-shadow: 0 26px 60px -24px rgba(20, 18, 10, .5)`): floating dialogs (Send, Receive, Mining, Privacy, Settings), over a `rgba(24, 20, 10, .42)` backdrop.

### Named Rules
**The Sheets Only Rule.** Only a sheet that floats over the page casts a shadow. Rows, panels, cards, buttons and the transaction record are flat; the full-area transaction record explicitly drops its shadow.

## Shapes

**Updated 26 Dec 2026 (modern pass).** Corners are softened, in two radii only: `--r-kucuk` 6px for controls and fields (buttons, inputs, amount boxes, chips, notices) and `--r-buyuk` 14px for sheets and panels (dialogs, the gate card, the privacy band, the transaction record). Switches and status pills are fully round. Structure is drawn with a firm hairline, `--cizgi-guclu` (#4C473B night, #A99F88 day), at 1px for section rules and sheet edges and 1.5px for fields and secondary buttons. Fields sit on that firm hairline at rest, warm to grey on hover and take the blue edge on focus. The primary button alone carries a soft blue-tinted drop shadow; disabled buttons carry none. Sheets enter with a short rise, a faint scale and a 2px blur settling to sharp; the backdrop blurs 3px. The QR sits on a white plate with 10px corners and no frame.

**What stays in ink.** The state rules (the activity glyph, the journey stops) keep their 2px ink weight, because they carry meaning, not structure. Veils are solid with 3px corners.

### State by rule form
A short horizontal rule (52px desktop, 36px mobile) leads each activity row and carries its state:
- **Solid ink** (2px): settled.
- **Dashed ink** (2px): waiting, pending.
- **Dotted ink** (3px): maturing (mined, not yet spendable).
- **Struck**: cancelled; rule in Typed Line, title and amount with a 2px line-through.
- **Red dashed** (2px Stamp Red): at risk.

The same grammar repeats wherever state is shown: the Tor hop line and rail privacy rule (dashed connecting, solid green open, dotted closed), the four-stop transaction journey (solid passed, dashed current with an ink fill growing along it, hairline dashed ahead, dotted for mining rewards), the waiting half of the balance bar (ink stripes), a block record being mined (dashed outline), and the proof line in Send (dashed ink marching linearly, solid green when checked).

### Named Rules
**The Rule Carries State Rule.** Never signal a state with a coloured dot, badge or icon alone. Draw it with the rule: solid, dashed, dotted, struck, or red dashed.

## Components

### Buttons
Blunt and exact: a rectangle of blue, labelled in heavy type.
- **Shape:** square (0px), 2px border always present.
- **Primary:** Ink Blue fill, white label, Archivo 700 15px, padding 10px 18px; large variant 14px 26px at 16px. Used for the main action on a screen (Send, Create wallet, Unlock).
- **Secondary:** transparent with 2px Ink Blue outline and Ink Blue label (Receive, Copy, Add node).
- **Hover / Focus:** primary deepens to Deep Ink Blue; secondary takes a 9% blue tint. Focus is a 2px Ink Blue outline offset 2px. Colour change is a 0.12s transition.
- **Disabled:** transparent, Hairline border, Typed Line label.
- **Cancel:** the secondary shape in Stamp Red, inside a 1.5px red dashed box that explains the consequence. In lists, cancel is a red underlined link.
- **Ink outline:** a quieter pressable drawn in Carbon Ink (1.5–2px ink outline, ink label) for housekeeping and running states: the rail's Settings and Lock, the mining toggle while mining runs, and the record's view toggle. Blue still never appears on anything that cannot be pressed.
- **Icon button:** 36px (30px small) square, no border, Paper Hover on hover.
- **Text link:** Ink Blue, 600 14px, 1.5px underline offset 3px, thickening to 2px on hover.

### Inputs / Fields
- **Style:** Field White fill, 1.5px Carbon Ink border, square, padding 10px 12px, Archivo 15px. Phrase and code fields switch to Courier Prime. The amount field sets the number in Courier Prime 700 24px with the unit in a trailing label.
- **Focus:** 2px Ink Blue outline, 1px offset; the caret is blue.
- **Error:** Stamp Red 600 14px message beneath; empty error lines collapse.
- **Switch:** 46×24px square track with a 2px ink border and a square ink thumb; on, the track fills Ink Blue and the thumb turns white, sliding with the soft ease-out.
- **Strength meter:** four 4px segments filling red, manila rule, ink, then green.

### Navigation
- **Rail:** manila, 232px. Wordmark (the Orko mark beside "Orko": a heavy ink O ring whose right half sits under a translucent paper veil, the same idea as the veil that wipes off hidden values; symbol `#i-orko`, master `dagitim/orko-logo-1024.png`, Archivo 800 20px) with the network line in Courier Prime. Items are Archivo 600 15px, padded 11px 24px, Manila Hover on hover, and the active item is a paper tab at 800 weight. Counts sit right-aligned in Courier Prime. The foot holds mining status (a 2px progress rule), the privacy state (its rule carries Tor state), and small outlined Settings / Lock buttons.
- **Mobile:** the rail becomes a 64px manila bottom tab bar of five icon-and-label tabs (Archivo 700 11px); the active tab is paper.

### Privacy Band and Network Slip (signature)
The first thing on Home. A Field White sheet with a 1.5px hairline border (padding 24px 28px) with the statement in Headline type, a grey line, the Tor hop line in Courier Prime (you, relay, relay, relay, network, joined by 34px rules in the state grammar), and an Ink Blue underlined link. On its right, a paper slip headed by a Label ("What the network saw of your last payment"): from, to, amount and note in Courier Prime, each value a 15px veil-deep strip of varying width that eases in over 0.7s with a 0.12s stagger, followed by "proof checked · fee the same for everyone". The slip is pressable and opens the privacy sheet.

### Veil (signature)
The one signature move. A soft veil covers a value from slightly above to slightly below its text. It is laid on from the left (0.34s) and wiped off toward the right (0.52s) with the soft ease-out and a short fade. Sealing brings the bar down and swaps the text underneath (still read by screen readers); revealing sets the real value under a bar and then lifts it. "Hide balance" brings bars down over the balance, the halves figures and every row amount at once, and the eye control changes state. The send flow seals the typed amount, recipient and note under veils, then marches the proof line, then lists what the chain keeps with the private fields veiled. In the transaction record's "As anyone else sees it" view, private values are veiled.

### Balance and Halves
The balance in Figure Hero with "ORKO" in Archivo 600 22px and the blue eye beside it. Under it, a 10px bar split into hard segments that always sum to the total: spendable in solid ink, waiting in ink stripes, separated by 3px gaps. Below, the halves as labelled Courier Prime figures. Send, Receive and the mining toggle align bottom-right.

### Activity Rows
A grid of state rule, text, amount and time, 12–13px vertical padding, 1px hairline between rows, Paper Hover on hover, all at 15px (see The One Size Activity Rule). A new row flashes manila and fades out. Notes from the sender appear in curly quotes in ink within the grey detail line. Empty lists state what will appear, in bold plus a grey line.

### Transaction Record
A transaction opens as a record that fills the whole work area beside the rail (non-modal; the rail stays usable). It has no shadow and no border. The head holds the title over a 2px rule, then the Figure Record amount with a plain-language status line, the four-stop journey drawn as rules, a definition list, the red dashed cancel box when cancellable, and a two-button "As you see it / As anyone else sees it" toggle (2px ink frame, pressed state ink-filled). Below, two columns: "What the chain stores" and "Only on your device", each headed by a Label over a 2px rule.

### Warning Block
All warnings collect into one block above the page, never as scattered banners or toasts: 2px dashed border (ink, or Stamp Red when any item is serious), paper fill, Archivo 600 14px. Items stack, divided by hairlines; a serious item's text is red; an item may carry one small secondary button at its right end.

### Sheets
Dialogs are sheets of record paper: square, 2px ink border, 520px wide (760px wide variant), a heading over a 2px rule with a close icon, 22px 28px padding. They enter with the soft ease-out (0.32s) and a 10px rise and carry the modal shadow. The gate screens are the same sheet laid on manila board (580px).

### Block Records
Each block is drawn from its hash as a small filed sheet (200×140 viewBox): Field White fill with a 1.5px ink edge, an ink heading bar, a ruled line, then six or seven lines of faint typed strokes interrupted by veil-deep strips. The same hash always draws the same record. While a block is mined its record is typed piece by piece (a piece is either shown or hidden, never half drawn) with a dashed edge; a landed block finishes typing with a 3px green edge for a moment. Gallery cards outline in Ink Blue on hover.

### Chips and Status Pills
- **Chip:** Archivo 700 11px, 1.5px ink outline, square. Own items fill ink with paper text; pending items use a dashed outline.
- **Status pill:** dashed ink outline while waiting; Ledger Green fill with white text when running.

### Toast
A Carbon Ink strip, centred at the bottom, paper text in Archivo 600 14px, green-on-bar icon, entering with the soft ease-out.

## Do's and Don'ts

### Do:
- **Do** set every figure, address, hash and recovery word in Courier Prime with tabular numerals.
- **Do** use Ink Blue (#2C3E8F) only for pressable things, Stamp Red (#B02A1F) only for cancel and errors, Ledger Green (#2F6B3A) only for connected and confirmed.
- **Do** show state with rule form: solid settled, dashed waiting, dotted maturing, struck cancelled, red dashed at risk.
- **Do** ease veils on and off with one soft ease-out; flashes fade out.
- **Do** keep corners square and structure on 2px ink rules, with 1px hairlines between rows.
- **Do** put the privacy state first on Home, then the balance and its halves, then activity.
- **Do** open a transaction as a non-modal record that fills the work area.
- **Do** gather every warning into one dashed block above the page.
- **Do** honour the calm-motion setting and `prefers-reduced-motion`: bars and flashes switch instantly.

### Don't:
- **Don't** use "SECRET", "CLASSIFIED", "TOP SECRET" or any classification stamp, file marking or spy costume. Redaction is the device; the stamp is not.
- **Don't** bring back black redaction bars or a black privacy band; the owner rejected them as harsh.
- **Don't** round corners, add gradients, glows or a hero balance card.
- **Don't** cast shadows on anything but floating sheets.
- **Don't** move anything in hard frames (`steps()`); it reads as jerky.
- **Don't** shrink the type to rank activity rows; use weight.
- **Don't** signal state with colour dots or icons alone.
- **Don't** bring back anything from the previous design (crystal, snow, black plates, earlier fonts or colours).
