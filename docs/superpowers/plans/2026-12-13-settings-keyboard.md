# Paramètres et clavier (t-341) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Une roue dentée dans la Bibliothèque ouvre un écran Paramètres
(trois lignes inactives), et un composant `Keyboard` alphabétique à grandes
touches est prêt pour t-342 et t-343.

**Architecture:** Écran `Screen.settings` dans la pile de `ui/main.slint`.
Le clavier (`ui/components/keyboard.slint`) ne possède pas le texte (Slint
1.18 n'a pas de sous-chaîne) : il émet `typed(string)` et `erased()`, et le
propriétaire applique les règles de `crates/theo-text`, crate `no_std` sans
allocation partagée par theo-sim (maintenant) et le firmware (t-342). La
démonstration est la page 4 de la galerie de theo-sim.

**Tech Stack:** Slint 1.18.1 (renderer logiciel), Rust, theo-sim et
`i-slint-backend-testing`, speculoos.

**Spec:** `docs/superpowers/specs/2026-12-13-settings-keyboard-design.md`

## Écarts au spec

Reportés dans le spec (section « Écarts retenus ») au Task 3 :

1. `text` est `in`, pas `in-out` ; callbacks `typed(string)`/`erased()` en
   plus. `accepted()` sans argument : le propriétaire a déjà le texte.
2. `max-length` n'est pas une propriété du clavier : le propriétaire
   l'applique (`theo_text::accepts`), une seule source de vérité.
3. Quatre pages : minuscules, majuscules, `123`, `#+=` (accents ici). Pas
   d'accents majuscules.
4. Paramètres n'a pas de focus BOOT par défaut : les trois lignes sont
   inactives, BOOT n'y fait rien (pas de ligne focalisée à montrer).
5. La démo est dans la galerie de theo-sim, pas derrière Paramètres :
   `ui/main.slint` reste sans code de simulation.

## Global Constraints

- Touches ≥ 48 px dans les deux sens ; viser 56 ; plafond 64.
- Portrait 368×448 : 6 colonnes. Paysage 448×368 : 8 colonnes.
- Tailles de texte : composants de `ui/text.slint` seulement. Glyphes des
  touches : littéraux `.slint` ou `Charset` ; ⇧ ⌫ œil sont des icônes.
- PWR = Retour (clavier : `cancelled`), BOOT = Entrée (clavier : OK).
- Pas de changement de `ui/pod.slint` ; le firmware ne compile pas le
  clavier avant t-342.
- Chaque écran de `main.slint` répète le bloc de bornes `min-width: 0px` …
  `vertical-stretch: 1` (boucle de liaison sinon).
- Textes : « Paramètres », « Wi-Fi », « Ajouter une émission »,
  « Effacer les épisodes », placeholder de démo « Nom du réseau ».

## Review Focus

- Texte plus long que le champ : la fin reste visible (Task 3,
  `keyboard_long_text_shows_its_end`).
- `max-length` atteint : rien ne s'ajoute, ⌫ marche (Task 2 et 4).
- ⌫ sur un texte vide : rien, pas de panique (Task 2).
- ⌫ sur « é » : retire le caractère entier (Task 2 et 4).
- ⇧ puis un symbole ou un changement de page : ⇧ se lève (Task 4).

---

### Task 1: Roue dentée, écran Paramètres et navigation (Oku t-346)

**Files:**
- Modify: `tools/ui-icons/generate.py` (`settings`, roue à 6 dents, trait
  2,5 comme `alarm`), puis `just ui-icons`
- Create: `ui/screens/settings.slint`
- Modify: `ui/screens/library.slint`, `ui/main.slint`,
  `tools/theo-sim/src/ui_tests.rs` (helpers),
  `tools/theo-sim/src/ui_alarm_tests.rs` (helpers retirés)
- Create: `tools/theo-sim/src/ui_settings_tests.rs` (`#[path]` dans
  `ui_tests.rs`)
- Modify: `docs/design/README.md` (Bibliothèque, Focus, Navigation)

**Interfaces:**
- Produces: `Ui::element(&self, id: &str, nth: usize) -> ElementHandle`,
  `Ui::centre(..) -> (f32, f32)`, `Ui::tap_id(..)` dans `ui_tests.rs`
  (déplacés tels quels de `ui_alarm_tests.rs`) ;
  `Library` : `callback open-settings()`, élément `settings-button`
  (48×48, `accessible-role: button`, `accessible-label: "Paramètres"`) ;
  `export component Settings inherits Rectangle { in property <bool> wide;
  callback back(); }` avec `header := Header`, lignes `wifi`, `add-show`,
  `erase` (`Row` de 80 px, `enabled: false`, `accessible-role: button`,
  `accessible-label` = leur texte, `accessible-enabled: false`).

- [ ] **Step 1: Spike accessibilité (jetable, 15 min).** Sur un `Row` de
  test, vérifier que `ElementHandle::accessible_label()`,
  `accessible_enabled()`, `accessible_value()` répondent une fois
  `accessible-role` posé, et noter si le backend de test mesure le texte
  avec les vraies polices (largeur de « Bibliothèque » en 30 px). Résultat
  en commentaire de la PR ; rien n'est commité.
- [ ] **Step 2: Déplacer `element`/`centre`/`tap_id`** dans `impl Ui` de
  `ui_tests.rs` ; `just test` → vert, inchangé.
- [ ] **Step 3: Tests (échouent)**, `*` = portrait et paysage :
  - `ui_settings_gear_opens_settings_*` : `tap_id("Library::settings-button", 0)`
    → `element("Settings::header", 0)` visible ; `boot()` → `calls()` vide ;
  - `ui_settings_pwr_goes_back_to_the_library` : roue, `pwr()`, `boot()` →
    `["select-show 1"]` ;
  - `ui_settings_pwr_ignores_player_from` : épisode en lecture, Lecture
    ouverte depuis `episodes` puis fermée, roue, `pwr()` → Bibliothèque
    (`boot()` → `["select-show 1"]`), pas la liste d'épisodes ;
  - `ui_settings_boot_does_not_open_the_player` : épisode en lecture, roue,
    `boot()` → aucun appel `Transport`/lecture, Paramètres toujours visible ;
  - `ui_settings_header_tap_goes_back` : tap sur `Settings::header` →
    Bibliothèque ;
  - `ui_settings_rows_are_disabled` : `accessible_enabled() == Some(false)`
    et `accessible_label()` = « Wi-Fi », « Ajouter une émission »,
    « Effacer les épisodes » ;
  - `ui_settings_header_fits_*` : roue et puce dans la fenêtre, roue à
    gauche de la puce sans chevauchement, cibles ≥ 48×48 ; si le spike
    montre des métriques réelles, `title` non élidé (largeur ≥ largeur
    mesurée au spike).
- [ ] **Step 4:** `just test` → les nouveaux tests échouent.
- [ ] **Step 5: Implémenter.** Icône `settings`, `just ui-icons`.
  Bibliothèque : bouton rond 48 px, fond abysse (galet pressé), icône écume,
  entre le titre et la puce. Paramètres : `Header` « Paramètres » avec
  retour, `Notice` comme les autres écrans, trois `Row` (icônes `wifi`,
  `plus`, `close`, chevron), `// MVP: t-342`, `t-343`, `t-344`.
  `main.slint` : `Screen.settings`, instance avec le bloc de bornes ;
  `boot()` : branche `Screen.settings` vide avant le `else` final ;
  `pwr()` : branche `Screen.settings` → `Screen.library` avant le `else`.
- [ ] **Step 6: Contrôle visuel.** Si le spike montre des métriques
  factices : `just sim`, captures (`s`) Bibliothèque portrait et paysage
  avec la puce la plus longue ; titre élidé → repli (b) : la puce devient
  icône seule, test mis à jour. Captures dans la PR.
- [ ] **Step 7:** README design, `just fmt check test lint build` → vert.
  Commit `feat(ui): open a Paramètres screen from the Library (t-341)`.

### Task 2: Crate `theo-text` (Oku t-347)

**Files:**
- Create: `crates/theo-text/Cargo.toml` (modèle `theo-alarm` : workspace
  package, dev-dep `speculoos`), `src/lib.rs`, `src/lib_tests.rs`
- Modify: `Cargo.toml` racine (`members`, `[workspace.dependencies]`
  `theo-text = { path = "crates/theo-text" }`), `justfile` (`test` :
  `-p theo-text` ; `check` : `RUSTUP_TOOLCHAIN=esp cargo check -p theo-text`)

**Interfaces:**
- Produces (`#![no_std]`, `#![forbid(unsafe_code)]`,
  `#![deny(missing_docs)]`, sans allocation) :
  - `pub fn accepts(text: &str, key: &str, max_chars: usize) -> bool` :
    `key` non vide et `text` + `key` ≤ `max_chars` `char` ;
  - `pub fn erase_point(text: &str) -> usize` : index d'octet où tronquer
    pour retirer le dernier `char` (0 si vide) ;
  - `pub fn max_chars(max: i32) -> usize` : borne une valeur Slint
    (négative → 0).
  Le propriétaire fait `if accepts(..) { push_str }` et
  `truncate(erase_point(..))` (`String` ou `heapless::String`).

- [ ] **Step 1: Tests (échouent)** :
  `accepts_appends_within_limit` (`"ab"`, `"c"`, 8 → vrai),
  `accepts_at_max_length_refuses` (`"abcd"`, `"e"`, 4 → faux),
  `accepts_counts_chars_not_bytes` (`"éé"`, `"é"`, 3 → vrai),
  `accepts_refuses_an_empty_key`,
  `erase_point_drops_a_whole_accent` (`"café"` → 3),
  `erase_point_on_empty_is_zero`,
  `max_chars_clamps_negative_to_zero` (`-1` → 0, `64` → 64).
- [ ] **Step 2:** `just test` → échec de compilation.
- [ ] **Step 3:** Implémenter (`chars().count()`, `char_indices().last()`).
- [ ] **Step 4:** `just test check` → vert. Commit
  `feat(text): no_std text edits for the on-screen keyboard (t-341)`.

### Task 3: Composant `Keyboard`, icônes et ADR-0046 (Oku t-348)

**Files:**
- Modify: `tools/ui-icons/generate.py` (`backspace`, `eye`, `eye-off`),
  `just ui-icons`
- Create: `ui/components/keyboard.slint` ; export dans `ui/components.slint`
- Modify: `ui/text.slint` `Charset` seulement si un glyphe manque
- Create: `docs/adr/0046-on-screen-keyboard-contract.md` (numéro revérifié
  après fetch)
- Modify: spec (section « Écarts retenus », les 5 écarts ci-dessus)

**Interfaces:**
```slint
export component Keyboard inherits Rectangle {
    in property <bool> wide;          // 8 colonnes au lieu de 6
    in property <string> text;
    in property <string> placeholder;
    in property <bool> secret;        // montre l'œil (mot de passe)
    callback typed(string);           // un caractère, ou " "
    callback erased();
    callback accepted();
    callback cancelled();
    public function boot();           // = accepted()
    public function pwr();            // = cancelled()
    public function reset();          // minuscules, ⇧ levé, texte en clair
}
```
Éléments testables (tous avec `accessible-role`) : `field` (`text-input`,
`accessible-value` = `text`, ou `""` quand masqué), `shown` (le `Text` du
champ), `key` (chaque touche caractère, `accessible-label` = son
caractère), `shift`, `page`, `space`, `ok`, `backspace`, `eye`
(`accessible-label` : « Majuscule », « 123 »/« #+= »/« abc », « Espace »,
« OK », « Effacer », « Masquer »/« Afficher »).

**Pages** (touches caractère dans cet ordre) :
- minuscules `a`…`z` ; majuscules : la même liste `to-uppercase()` ;
- `123` : `1 2 3 4 5 6 7 8 9 0 . , - _ @ ! ? ' # &` ;
- `#+=` : `* + / : ; = $ % ( ) é è ê à ç ù ô î`.

**Grille.** Cellules = touches caractère puis 4 contrôles
`[⇧ ou #+=/123, 123/abc, espace, OK]`. `rangées = ceil(cellules / cols)` ;
l'espace occupe `1 + (rangées·cols − cellules)` cases.

| Page | Portrait (6) | Paysage (8) |
|---|---|---|
| lettres (26+4) | 5 rangées, espace 1 | 4 rangées, espace 3 |
| `123` (20+4) | 4 rangées, espace 1 | 3 rangées, espace 1 |
| `#+=` (18+4) | 4 rangées, espace 3 | 3 rangées, espace 3 |

Hauteur de touche fixée sur le maximum de l'orientation (5 ou 4 rangées)
pour ne pas sauter entre pages :
`min(64px, (height − field − s2 − (max−1)·s1) / max)` ; largeur
`(width − 2·list-margin − (cols−1)·s1) / cols`. Budget le plus serré, la
galerie (statut 36 + en-tête 56) : portrait ≈ 55 px, paysage ≈ 50×50 px.
Champ 56 px en haut : texte, puis l'œil (si `secret`) et ⌫, 48 px chacun.

**Comportement.** Touche pressée : couleurs inversées (fond écume, texte
nuit) tant que le doigt est posé, l'action part au relâchement (`PressArea`
existant). ⇧ : une lettre puis minuscules ; deux appuis → verrou (contour
lagon) ; troisième → levé ; un symbole ou un changement de page lève ⇧ non
verrouillé. ⌫ : `accelerate: true` (cadence des ± du réveil). Fin du texte
visible : le `Text` du champ (sans élision) prend sa largeur naturelle dans
un `Rectangle` `clip: true`, `x: min(0, champ − largeur)`. Masqué : un point
de 10 px par caractère (`for i in text.character-count`), le texte n'est
dans aucun `Text`. Placeholder en galet quand `text` est vide.

- [ ] **Step 1:** Icônes ⌫ (touche à pointe gauche avec ×), `eye`,
  `eye-off` (trait 2,5), `just ui-icons`, ajoutées à la page 3 de la galerie.
- [ ] **Step 2:** Composant selon l'interface et la grille ci-dessus ;
  `// MVP: t-342` : pas compilé dans le firmware avant son premier usage.
- [ ] **Step 3:** ADR-0046 : propriétaire du texte, `theo-text`, pas de
  `max-length` dans le clavier, masquage, pages ; renvoi à ADR-0034.
  Spec : section « Écarts retenus ».
- [ ] **Step 4:** `just fmt check` → vert (les tests viennent au Task 4, qui
  a le banc). Commit `feat(ui): add the on-screen keyboard (t-341)`.

### Task 4: Page « Clavier » de la galerie, BOOT/PWR et tests (Oku t-349)

**Files:**
- Modify: `tools/theo-sim/ui/gallery.slint`
- Create: `tools/theo-sim/src/bind_keyboard.rs`
- Modify: `tools/theo-sim/src/main.rs`, `tools/theo-sim/src/keys.rs`,
  `tools/theo-sim/src/keys_tests.rs`, `tools/theo-sim/Cargo.toml`
  (`theo-text.workspace = true`), `tools/theo-sim/ARCHITECTURE.md`
- Create: `tools/theo-sim/src/ui_keyboard_tests.rs` (`#[path]` dans
  `ui_tests.rs`), banc `Gallery` sur `GalleryWindow`
- Modify: `docs/design/README.md` (paragraphe « Clavier »)

**Interfaces:**
- Consumes: `theo_text::{accepts, erase_point, max_chars}` (Task 2),
  `Keyboard` (Task 3).
- Produces:
  - `GalleryWindow` : 4 pages (`"/4"`, `Math.mod(page + 1, 4)`, titre
    « Clavier », `content-height` à 4 cas) ; page 4 hors du `Flickable`,
    `keyboard := Keyboard` sous l'en-tête, `secret: true`,
    placeholder « Nom du réseau » ; `in-out property <string>
    keyboard-text`, `in property <int> keyboard-max: 32`,
    `in-out property <int> accepted-count`, `cancelled-count` ;
    `callback keyboard-typed(string)`, `keyboard-erased()` ;
    `public function boot()`/`pwr()` relayées au clavier sur la page 4 ;
    `keyboard.reset()` en entrant sur la page 4.
  - `bind_keyboard::connect(gallery: &GalleryWindow)` : `typed` →
    `accepts` + `push_str`, `erased` → `truncate(erase_point)`, sur
    `keyboard-text`. Utilisé par `main.rs` et le banc.
  - `keys.rs` : `pub enum ButtonTarget { Device, Gallery }` et
    `pub fn button_target(gallery_shown: bool, gallery_page: i32) ->
    ButtonTarget` (Gallery seulement si affichée et page 3).
    `Sim::forward`/`pwr` l'appliquent : la galerie reçoit
    `boot()`/`pwr()` au relâchement de BOOT / à PWR, le device rien.

- [ ] **Step 1: Tests (échouent).** `keys_tests` :
  `button_target_is_the_gallery_on_its_keyboard_page`, `…_device_when_hidden`,
  `…_device_on_other_pages`. `ui_keyboard_tests` (banc `Gallery::new(size)`
  : `GalleryWindow`, `page = 3`, `bind_keyboard::connect`, helpers
  `tap_label(label)`, `value()` = `field.accessible_value()`) ; `*` = deux
  orientations :
  - `keyboard_keys_are_at_least_48_px_*` : sur chaque page, `key` compte
    exactement 26/26/20/18 touches, chacune ≥ 48×48, toutes dans la fenêtre,
    sans chevauchement ;
  - `keyboard_key_order_*` : labels de `key` = la liste de la page, dans
    l'ordre ;
  - `keyboard_typing_fills_the_field` : `h`, `i` → `"hi"` ;
  - `keyboard_shift_capitalises_one_letter` : ⇧, `a`, `b` → `"Ab"` ;
  - `keyboard_triple_shift_unlocks` : ⇧ ⇧, `a`, `b`, ⇧, `c` → `"ABc"` ;
  - `keyboard_shift_drops_on_page_change` : ⇧, `123`, `abc`, `a` → `"a"` ;
  - `keyboard_backspace_removes_an_accent_whole` : `123`, `#+=`, `é`, ⌫ →
    `""` ;
  - `keyboard_backspace_on_empty_keeps_empty` ;
  - `keyboard_held_backspace_repeats` : `"abcdef"`, ⌫ tenu 1 s
    (`hold(1000)`) → texte plus court d'au moins 3 ;
  - `keyboard_max_length_stops_typing` : `keyboard-max` 2, `a b c` →
    `"ab"`, ⌫ → `"a"` ;
  - `keyboard_space_types_a_space` ;
  - `keyboard_placeholder_shows_when_empty` : `shown` affiche « Nom du
    réseau » à vide, plus après `a` ;
  - `keyboard_long_text_shows_its_end` : 40 caractères → bord droit de
    `shown` ≤ bord droit du champ, bord gauche < bord gauche du champ ;
  - `keyboard_eye_masks_and_unmasks` : `"ab"` en clair ; œil →
    `accessible_value() == ""` et aucun `Text` de la fenêtre ne contient
    `"ab"` ; œil → `"ab"` ;
  - `keyboard_reset_on_entry_unmasks` : masqué, page 1, page 4 → en clair ;
  - `keyboard_pressed_key_inverts_until_release` : pointeur posé sur `a` →
    rien de tapé ; relâché → `"a"` ;
  - `keyboard_boot_accepts_and_pwr_cancels` : `boot()` →
    `accepted-count == 1`, `pwr()` → `cancelled-count == 1`.
- [ ] **Step 2:** `just test` → échec.
- [ ] **Step 3: Implémenter** galerie, `bind_keyboard`, routage dans
  `main.rs`. ARCHITECTURE.md et doc de `lib.rs` : `bind_keyboard` dans le
  binaire, `theo-text` en dépendance.
- [ ] **Step 4:** `just test` → vert ; `just sim`, page Clavier, saisie à la
  souris et BOOT/PWR (Entrée/Échap) en portrait et paysage, captures dans
  la PR.
- [ ] **Step 5:** README design « Clavier » (pages, ⇧, tailles, propriétaire
  du texte). `just fmt check test lint build` → vert. Commit
  `feat(sim): keyboard page in the gallery (t-341)`.

### Task 5: Revue et livraison (Oku t-350)

- [ ] ADR : `git fetch`, revérifier le numéro libre ; renommer si pris.
- [ ] `/review`, corrections, `Reviewed-by:` dans le dernier commit.
- [ ] PR, CI verte, fusion squash locale sur `main` puis push ; fermer
  t-346…t-350 et t-341 dans Oku ; nettoyer le worktree.

## Laissé à t-342

- Mot de passe en `secrecy::SecretString`, jamais journalisé.
- Compiler le clavier dans le firmware (premier usage).
- Texte compté en `char`, pas en graphèmes.
