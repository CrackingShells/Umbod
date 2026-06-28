#!/usr/bin/env bash
# umbod-canon-demo.sh — live preview of the umbod terminal output canon.
#
# Run:  bash skills/umbod/scripts/umbod/docs/canon-demo.sh
#
# Uses ANSI *named* colours (not hardcoded hex) so the output renders under
# YOUR terminal theme — this is the canon's "colour basis" decision made
# visible. It is a design specimen, not part of the umbod build.
#
# Canon round 0 (co-designed):
#   - colour basis      = ANSI named roles (theme-honoring)
#   - signature device  = coloured left-gutter bar  ▏  (state / severity)
#   - markers           = words + colour only; the only glyph is  →
#
# See __canons__/umbod-output-ux/ for the authoritative token + guideline docs.

R=$'\033[0m';  B=$'\033[1m';  DIM=$'\033[2m'
GREEN=$'\033[32m'; YELLOW=$'\033[33m'; CYAN=$'\033[36m'
RED=$'\033[31m';   GREY=$'\033[90m';   ACC=$'\033[1;34m'

prompt(){ printf '\n%s$ %s%s\n' "$DIM" "$1" "$R"; }
cell(){ printf '%s%-*s%s' "$3" "$2" "$1" "$R"; }   # $1 text  $2 width  $3 colour

# ── BEFORE — today's output (flat, uncoloured) ────────────────────────────
prompt 'umbod show crp-structure-function          # today'
printf '# topic: crp-structure-function\n## STATUS frontmatter\n'
printf 'state: needs-pi-review\npriority: high\n## Open questions: 1\n'
printf -- '- Q-003 Should we include the apo-form?\n'

# ── AFTER — proposed canon ────────────────────────────────────────────────
prompt 'umbod show crp-structure-function          # proposed'
G="${YELLOW}▏${R}"   # gutter carries state by colour+position (yellow = needs-pi-review)
printf '%s %s%s%s   %sneeds-pi-review%s\n' "$G" "$ACC" 'crp-structure-function' "$R" "$YELLOW" "$R"
printf '%s\n' "$G"
printf '%s %sStatus%s\n' "$G" "$B" "$R"
printf '%s   %sstate%s            %sneeds-pi-review%s\n' "$G" "$DIM" "$R" "$YELLOW" "$R"
printf '%s   %spriority%s         high\n' "$G" "$DIM" "$R"
printf '%s   %sstall%s            %s2 / 3   near-stall%s\n' "$G" "$DIM" "$R" "$YELLOW" "$R"
printf '%s %sOpen questions%s  (1)\n' "$G" "$B" "$R"
printf '%s   %sQ-003%s  Should we include the apo-form in the comparison?\n' "$G" "$DIM" "$R"
printf '%s %sInbox%s  (2)\n' "$G" "$B" "$R"
printf '%s   %sa1b2c3d%s  Prioritise the binding-site figure before Friday.\n' "$G" "$DIM" "$R"
printf '%s %sRecent commits%s\n' "$G" "$B" "$R"
printf '%s   %s65f06af%s  feat(umbod): add pi-reviewed state\n' "$G" "$DIM" "$R"

# ── AFTER — umbod status (state carried by hue in one column) ───────────────
prompt 'umbod status'
printf '%s%-26s  %-16s  %-9s  %-8s  %-14s%s\n' "$DIM" 'topic' 'state' 'priority' 'open-Qs' 'stall' "$R"
printf '%s  %s  %s  %s  %s\n' "$(cell 'crp-structure-function' 26 '')" "$(cell 'needs-pi-review' 16 "$YELLOW")" "$(cell 'high' 9 '')" "$(cell '1' 8 '')" "$(cell '2/3 near-stall' 14 "$YELLOW")"
printf '%s  %s  %s  %s  %s\n' "$(cell 'ligand-docking-sweep' 26 '')" "$(cell 'active' 16 "$GREEN")" "$(cell 'normal' 9 '')" "$(cell '0' 8 '')" "$(cell '0/3' 14 '')"
printf '%s  %s  %s  %s  %s\n' "$(cell 'apo-form-baseline' 26 '')" "$(cell 'blocked' 16 "$RED")" "$(cell 'high' 9 '')" "$(cell '2' 8 '')" "$(cell '1/3' 14 '')"
printf '%s  %s  %s  %s  %s\n' "$(cell 'legacy-prep' 26 '')" "$(cell 'paused' 16 "$GREY")" "$(cell 'low' 9 '')" "$(cell '0' 8 '')" "$(cell '—' 14 '')"

# ── AFTER — a mutating summary (no checkmark; green gutter + transition) ───
prompt 'umbod pause crp-structure-function'
printf '%s▏%s paused crp-structure-function   %sneeds-pi-review%s %s→%s %spaused%s\n' "$GREEN" "$R" "$YELLOW" "$R" "$DIM" "$R" "$GREY" "$R"

# ── AFTER — an error (red gutter, structured, no glyph) ────────────────────
prompt 'umbod close crp-structure-function'
printf '%s▏%s %s%serror%s %s[E_REFUSED]%s  2 open hard questions; resolve or reopen first\n' "$RED" "$R" "$B" "$RED" "$R" "$RED" "$R"
echo
