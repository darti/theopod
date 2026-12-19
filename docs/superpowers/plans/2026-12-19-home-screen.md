# Page d'accueil à grosses tuiles : plan d'implémentation

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Ajouter un écran racine « Accueil » à grosses tuiles (Podcasts, Réveil, Lecture, Paramètres), vers lequel chaque module revient, et ramener la Bibliothèque à un en-tête « ← Podcasts ».

**Architecture:**
- Nouvel écran Slint `ui/screens/home.slint`, ajouté comme `Screen.home` dans la pile de présentation de `ui/main.slint`.
- Le contrat `ui/pod.slint` gagne `unplayed-total`. Le firmware (`src/pod.rs`) et theo-sim (`tools/theo-sim/src/bind.rs`) le remplissent là où ils posent `shows`.
- Les tests UI de theo-sim pilotent la fenêtre avec le backend de test Slint.

**Tech Stack:** Slint (`ui/`), Rust `no_std` (firmware), theo-sim (hôte, `i_slint_backend_testing`), speculoos.

**Spec:** `docs/superpowers/specs/2026-12-19-home-screen-design.md`. Maquette : https://claude.ai/artifact/SYXguqNbTMzZnXtFQV3V6F

**Copie de travail :** `.claude/worktrees/t-428`, branche `t-428-feature/home`. Lire `docs/agents/host-build-and-worktrees.md` : dans un worktree, les recettes qui lient le firmware veulent `RUSTFLAGS="-C link-arg=-Tlinkall.x"`. Commits : Conventional Commits avec `(t-428)`. La branche se termine par un commit ou une PR avec `Reviewed-by:` après `/review` ; les commits intermédiaires portent `Review-waived: <raison>`.

## Global Constraints

- Valeurs de `ui/theme.slint` uniquement (couleurs, tailles de police, espacements, rayons). Ne rien recopier.
- Tuiles :
  - grille de 2 colonnes ; marge 16, espacement 12, haut 8 ;
  - environ 162×184 en portrait et 202×144 en paysage ;
  - fond abysse ; rayons 28/28/10/28 (`radius-card`, `radius-leaf` en bas à droite) ;
  - icône 64 px en portrait, 48 px en paysage, au-dessus du libellé en `titre-s` (26), poids 600 ;
  - la taille des tuiles est fixe : un débordement fait défiler, il ne tasse jamais.
- Badge Podcasts : composant `Badge` existant, corail, ≥ 48×36, absent à 0.
- Tuile Lecture grisée quand `playback == stopped` : contour `Theme.contour`, sans fond, icône ▶ et « Rien en cours » en galet. Inactive : ni focus, ni toucher.
- Focus de l'Accueil : Lecture si `playback != stopped`, sinon Podcasts. BOOT ouvre la tuile focalisée ; sur Lecture, BOOT ouvre l'écran Lecture et ne met pas en pause.
- PWR court sur l'Accueil : `screen-off = true` (la lecture continue). Sur Podcasts, PWR ramène à l'Accueil.
- En-tête de Podcasts : `Header { title: "Podcasts"; }` avec retour ; pas de roue dentée ni de puce réveil ; le mini-lecteur reste.
- Aucune attente non bornée dans la boucle UI (ADR-0009). Pas de `.unwrap()`/`.expect()` en production.
- Fichiers de 1000 lignes au plus ; `ui/main.slint` en fait déjà 618.

## Review Focus

1. **Un bandeau en paysage** (hors ligne, batterie) laisse 276 px de hauteur pour 308 px de grille. La tuile focalisée (Lecture, rangée 2) doit rester entièrement visible. Test : Task 4, `ui_home_banner_keeps_focused_tile_visible_in_landscape`.
2. **La lecture s'arrête pendant que l'Accueil est affiché.** La tuile Lecture redevient grisée et le focus revient à Podcasts : BOOT ouvre alors Podcasts, pas Lecture. Test : Task 4, `ui_home_focus_falls_back_to_podcasts_when_playback_stops`.
3. **Retrait de la carte SD pendant que Lecture a été ouverte depuis l'Accueil.** Le retour depuis Lecture va à l'Accueil, pas à Podcasts. Test : Task 3, `ui_home_card_removed_keeps_player_back_to_home`.
4. **« Ajouter » de la Playlist Réveil** mène à Podcasts, puis PWR mène à l'Accueil, pas au Réveil. C'est le comportement d'aujourd'hui avec la Bibliothèque. Test : Task 3, `ui_home_playlist_add_opens_podcasts`.
5. **Arrêter un réveil sans épisode** (son intégré) laisse l'écran tel quel. Avec un épisode, Lecture s'ouvre et son retour va à l'Accueil. Test : Task 3, `ui_home_ring_stop_player_back_to_home`.

---

### Task 1: Champ de contrat `unplayed-total`

**Files:**
- Modify: `crates/theo-podcasts/src/listing.rs` (près de `ShowRow`, ligne 87) et ses tests (`listing` → `mod tests`, fichier de tests voisin).
- Modify: `ui/pod.slint` : `in property <int> unplayed-total;` près de `shows` (ligne 157), et un commentaire de contrat dans l'en-tête du fichier, à côté de la ligne `Show.unplayed`.
- Modify: `src/pod.rs` : à côté de l'appel à `fill(...)` (vers la ligne 456), là où `pod` est disponible.
- Modify: `tools/theo-sim/src/bind.rs` : dans `push`, après `sync(&models.shows, …)` (ligne 317).
- Test: `tools/theo-sim/src/bind_tests.rs`.

**Interfaces:**
- Produces:
  - `pub fn unplayed_total(shows: &[ShowRow]) -> u64` dans `theo_podcasts::listing` : somme de `unplayed`, sans débordement (`u64`).
  - `theo_sim::bind::unplayed_total(shows: &[Show]) -> i32` : somme saturée à `i32::MAX`.
  - Propriété Slint `Pod.unplayed-total` (`int`).

- [ ] **Step 1 : tests en échec**
  - `listing` :
    - `unplayed_total_sums_every_show` : des lignes avec 12, 3, 0 → `assert_that!(unplayed_total(&rows)).is_equal_to(15)` ;
    - `unplayed_total_of_no_show_is_zero` → `0`.
  - `bind_tests.rs` :
    - `unplayed_total_saturates_at_i32_max` : deux `Show` à `i32::MAX` → `i32::MAX` ;
    - `bind_push_sets_unplayed_total` : un backend factice dont une émission a 2 épisodes non écoutés ; après `push`, `pod.get_unplayed_total() == 2`.
- [ ] **Step 2 :** `just test` → ÉCHEC (fonctions inconnues).
- [ ] **Step 3 :** implémenter les deux fonctions, la propriété Slint et les deux appels `pod.set_unplayed_total(...)`. Le firmware convertit avec son `int(u64)` existant.
- [ ] **Step 4 :** `just test`, puis `just check` → OK. `RUSTFLAGS="-C link-arg=-Tlinkall.x" just build` → OK.
- [ ] **Step 5 :** commit `feat(ui): add the unplayed total to the contract (t-428)`.

### Task 2: Icônes de 64 et de 48 px

**Files:**
- Modify: `tools/ui-icons/generate.py` (table « Bigger sizes », ligne 17) :
  - `headphones` : (48, 64) ;
  - `alarm` : (32, 48, 64) ;
  - `settings` : (48, 64) ;
  - `play` : (32, 48, 64).
- Generated: `ui/icons/48/*`, `ui/icons/64/*`, `ui/icons.slint` (`just ui-icons`).

**Interfaces:**
- Produces : `Icons.headphones-64`, `Icons.alarm-48`, `Icons.alarm-64`, `Icons.settings-48`, `Icons.settings-64`, `Icons.play-48`, `Icons.play-64` (`headphones-48` existe déjà).

- [ ] **Step 1 :** éditer la table, puis lancer `just ui-icons`.
- [ ] **Step 2 :** `git status` montre les nouveaux SVG et `ui/icons.slint`. `just check` → OK.
- [ ] **Step 3 :** commit `feat(ui): draw the home tile icons at 48 and 64 px (t-428)`.

### Task 3: Accueil racine, navigation et en-tête « ← Podcasts »

**Files:**
- Create: `ui/screens/home.slint` : composant `Home`, avec les quatre tuiles (icône et libellé ; le contenu riche vient en Task 4).
- Modify: `ui/main.slint` :
  - `enum Screen` gagne `home` ;
  - `screen` et `player-from` valent `Screen.home` par défaut ;
  - `boot()` et `pwr()` ont une branche `home` ;
  - cibles de retour :
    - Library, `alarm` et `settings` → `home` ;
    - `erase.confirm` → `home` ;
    - `ringing.stopped` → `open-player(Screen.home)` ;
    - `storage-ready` faux : `player-from` ne passe à `library` que s'il valait `episodes`.
  - L'instance `home := Home { … }` suit le même bloc de bornes explicites que les autres écrans.
- Modify: `ui/screens/library.slint` :
  - retirer `open-alarm`, `open-settings`, la roue dentée et la puce ;
  - ajouter `callback back();` ;
  - `Header { title: "Podcasts"; back => { root.back(); } }` ;
  - commentaire d'en-tête à jour.
- Modify: `tools/theo-sim/src/ui_tests.rs` :
  - `Ui::dated` ouvre Podcasts à la fin (tap `Home::podcasts`), pour que les tests existants démarrent comme avant ;
  - nouveau constructeur `Ui::at_home(episodes, size) -> Ui` qui reste sur l'Accueil.
- Modify: les tests qui ouvraient Paramètres ou le Réveil par `Library::settings-button` ou par la puce. Helpers `open_settings`, `open_alarm` : PWR jusqu'à l'Accueil, puis tap sur `Home::settings` ou `Home::alarm`. Fichiers concernés : ceux que `grep -ln "settings-button\|alarm-chip\|Library::" tools/theo-sim/src/ui_*tests.rs` liste.
- Modify: les tests existants qui supposent PWR sur la Bibliothèque → écran éteint, ou retour → Bibliothèque. Ils passent par l'Accueil, avec un tap `Home::podcasts` si la suite du test attend Podcasts. Chaque test garde son intention.
- Create: `tools/theo-sim/src/ui_home_tests.rs`, déclaré là où sont déclarés les autres `ui_*_tests`.

**Interfaces:**
- Produces (`home.slint`) :
  - `export component Home inherits Rectangle` :
    - `in property <bool> wide` ;
    - `callback open-podcasts()`, `callback open-alarm()`, `callback open-player()`, `callback open-settings()`, `callback toggle-playback()` ;
    - `public function activate()` : BOOT ;
  - ids des tuiles, pour les tests : `podcasts`, `alarm`, `player`, `settings` (qualifiés `Home::podcasts`, etc.).
- Library : `callback back()` remplace `open-alarm` et `open-settings`.

- [ ] **Step 1 : tests en échec dans `ui_home_tests.rs`** (portrait sauf mention ; `calls()` est le journal des callbacks `Pod`) :
  - `ui_home_is_the_root_screen` : `Ui::at_home` ; tap `Home::podcasts` ; `boot()` → `calls() == ["select-show 1"]`.
  - `ui_home_boot_opens_podcasts_by_default` : `Ui::at_home` ; `boot()` ; `boot()` → `["select-show 1"]`.
  - `ui_home_pwr_blanks_the_screen` : `Ui::at_home` ; `pwr()` ; `boot()` (rallume seulement) ; `boot()` (ouvre Podcasts) ; `boot()` → `["select-show 1"]`.
  - `ui_home_podcasts_pwr_goes_home` : ouvrir Podcasts, puis `pwr()`, puis tap `Home::settings`, puis `boot()` → `calls()` vide (Paramètres : BOOT ne fait rien).
  - `ui_home_podcasts_header_goes_home` : comme le précédent, avec tap `Library::header` au lieu de `pwr()`. Donner l'id `header` à l'en-tête de Library.
  - `ui_home_settings_and_alarm_go_home` (rstest : `settings`, `alarm`) : tap la tuile, `pwr()`, `boot()`, `boot()` → `["select-show 1"]`.
  - `ui_home_erase_goes_home` : Paramètres → Supprimer tous les épisodes → confirmer ; puis `boot()`, `boot()` → `[…, "erase-all", "select-show 1"]`.
  - `ui_home_card_removed_keeps_player_back_to_home` (Review Focus 3) : lecture en cours, ouvrir Lecture depuis la tuile, `set_storage_ready(false)`, `pwr()` → l'élément `Home::podcasts` est visible.
  - `ui_home_playlist_add_opens_podcasts` (Review Focus 4) : Réveil → Playlist → Ajouter → Podcasts visible ; `pwr()` → Accueil visible.
  - `ui_home_ring_stop_player_back_to_home` (Review Focus 5) : faire sonner avec un épisode, arrêter, `pwr()` → Accueil visible.
  - `ui_home_fits_in_portrait_and_landscape` (rstest `PORTRAIT`, `LANDSCAPE`) : les quatre tuiles sont entièrement dans la fenêtre ; pas de débordement de l'en-tête de Library. Reprendre le contrôle de débordement des tests existants.
- [ ] **Step 2 :** `just test` → ÉCHEC (`Home::podcasts` introuvable).
- [ ] **Step 3 :** implémenter `Home` (tuiles de taille fixe dans un `Flickable` vertical, sur 2 colonnes), le câblage de `main.slint`, l'en-tête de Library et les helpers de test.
- [ ] **Step 4 :** `just test` → les nouveaux tests passent. Corriger un à un les tests existants qui échouent, en gardant leur intention ; ne jamais affaiblir une assertion. Relancer jusqu'à ce que tout passe.
- [ ] **Step 5 :** `just fmt`, `just lint`, `just check` → OK.
- [ ] **Step 6 :** commit `feat(ui): add the home screen as the root (t-428)`.

### Task 4: Contenu des tuiles, focus et défilement

**Files:**
- Modify: `ui/screens/home.slint`.
- Test: `tools/theo-sim/src/ui_home_tests.rs`.

**Interfaces:**
- Consumes :
  - `Pod.unplayed-total` (Task 1) ; les icônes de la Task 2 ;
  - `NextAlarm.label`, `NextAlarm.set`, `NextAlarm.risk` et `NextAlarm.waiting` (`ui/screens/alarm.slint`) ;
  - `Transport.toggle()` ; `Badge` ;
  - `Notice` et `Notices` (`ui/screens/notice.slint`) ;
  - `ProgressBar` (`ui/components/surfaces.slint`).
- Produces :
  - ids `Home::player-toggle` (le rond lagon) et `Home::scroll` (le `Flickable`) ;
  - le modèle de tuiles `[HomeTile]`, avec `struct HomeTile { kind: HomeKind, icon: image, label: string }` et `enum HomeKind { podcasts, alarm, player, settings }`, déclarés dans `home.slint`.

- [ ] **Step 1 : tests en échec** :
  - `ui_home_badge_shows_unplayed_total` : `set_unplayed_total(22)` → un élément `Home::badge` est visible. À 0, il ne l'est pas.
  - `ui_home_player_tile_inactive_when_stopped` : lecture arrêtée ; tap `Home::player` ; `boot()` → `["select-show 1"]`. Le tap n'a rien fait ; BOOT a ouvert Podcasts.
  - `ui_home_boot_opens_player_when_playing` : lecture en cours ; `boot()` → Lecture visible ; `calls()` ne contient pas de `toggle` ni de `pause`.
  - `ui_home_player_toggle_pauses` : lecture en cours ; tap `Home::player-toggle` → `calls()` contient l'appel que `Transport.toggle()` produit aujourd'hui depuis le mini-lecteur ; l'Accueil reste visible.
  - `ui_home_focus_falls_back_to_podcasts_when_playback_stops` (Review Focus 2) : lecture en cours, puis `set_playback(Stopped)` ; `boot()` ; `boot()` → `["select-show 1"]`.
  - `ui_home_banner_keeps_focused_tile_visible_in_landscape` (Review Focus 1) : `LANDSCAPE`, lecture en cours, `set_network(Offline)` → `Home::player` est entièrement dans la fenêtre, sous le bandeau.
  - `ui_home_alarm_tile_shows_next_alarm` : réveil prévu → le texte de la tuile vaut `NextAlarm.label` (« mar 7h05 » avec l'horloge des tests existants) ; sans réveil → « off ».
- [ ] **Step 2 :** `just test` → ÉCHEC.
- [ ] **Step 3 : implémenter.**
  - Tuile Podcasts : `Badge { count: Pod.unplayed-total; }` en haut à droite, avec un retrait de 12.
  - Tuile Réveil :
    - icône `alert` si `NextAlarm.waiting || NextAlarm.risk`, sinon `alarm` ;
    - en corail si `NextAlarm.set || NextAlarm.waiting`, sinon en galet ;
    - texte `NextAlarm.label` en `meta`, avec les mêmes couleurs que `NextAlarmChip` ;
    - contour corail de 2 px si `NextAlarm.risk`.
  - Tuile Lecture active :
    - rond lagon de 64 avec `pause-32` ou `play-32` ;
    - `Pod.now-playing-title` sur 2 lignes, coupé par « … » ;
    - barre de 4 px `position-s / duration-s`, à 0 si la durée vaut 0.
  - Focus : le `FocusRing` est dessiné sur la tuile focalisée.
  - Bandeau : `if root.visible && Notices.kind != NoticeKind.none: Notice { }` sous la barre d'état, comme dans Library.
  - Défilement : quand le focus ou la hauteur change, ajuster `viewport-y` pour que la tuile focalisée soit entière. Indicateur de défilement de 4 px galet, comme dans `ShowList`.
- [ ] **Step 4 :** `just test` → OK ; `just fmt`, `just lint`, `just check` → OK.
- [ ] **Step 5 :** commit `feat(ui): fill the home tiles with the badge, alarm and playback (t-428)`.

### Task 5: ADR, documentation de design et vérification

**Files:**
- Create: `docs/adr/NNNN-home-screen.md`. Prendre le numéro libre suivant dans `git ls-tree --name-only origin/main docs/adr/` après un `git fetch`, sachant que 0057 est déjà pris sur la branche handwriting (t-396). Revérifier avant la fusion.
  - Contexte : l'en-tête de la Bibliothèque surchargé.
  - Décision : l'Accueil racine, la navigation en étoile et `unplayed-total`.
  - Alternatives : B, sans badge.
  - Ajouter la ligne à `docs/adr/README.md`.
- Modify: `docs/design/README.md` :
  - nouvelle section 0 « Accueil » ;
  - section 1, qui devient « Podcasts » ;
  - section 5 : Paramètres s'ouvre depuis l'Accueil ;
  - tableau des boutons : ligne Accueil ; la ligne Bibliothèque devient « PWR → Accueil » ;
  - paragraphe Navigation ;
  - le champ `unplayed-total` dans la liste du contrat.
- Modify: les commentaires d'en-tête de `ui/main.slint` et de `ui/screens/settings.slint` qui citent la Bibliothèque comme racine ou parent.

- [ ] **Step 1 :** écrire l'ADR et mettre à jour la documentation.
- [ ] **Step 2 : vérification complète.**
  - `just fmt`, `just check`, `just test` et `just lint` → OK.
  - `RUSTFLAGS="-C link-arg=-Tlinkall.x" just build` → OK.
  - `just frame-check` n'est pas requis : il ne vise que le propriétaire de la carte SD, le runtime podcast et la tâche réseau.
- [ ] **Step 3 :** commit `docs(adr): record the home screen as the root (t-428)`.
- [ ] **Step 4 :** demander à l'utilisateur de lancer `just sim`, avec une capture par la touche de capture de theo-sim. Les PNG de l'Accueil, en portrait et en paysage, vont dans `docs/design/screens/15-accueil.png`. Les captures se prennent dans une fenêtre graphique, que l'agent n'a pas.
