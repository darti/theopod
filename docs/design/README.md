# Design system 0-Pod (variante organique)

Interface du lecteur de podcasts et réveil, pour un enfant de 11 ans. Écran AMOLED 368×448 (≈ 322 ppi), avec rotation en 448×368. Rendu logiciel Slint : aplats, coins arrondis, icônes vectorielles simples. Pas de dégradés, d'ombres, de flou ni de transparences empilées.

- Valeurs à utiliser dans le code : `ui/theme.slint` (global `Theme`). C'est la source de vérité.
- Captures de la maquette, à l'échelle 1:1, en portrait et en paysage : `screens/` (00 système de design, 01 navigation, 02 boutons, 03 à 06 lecteur et états, 07 à 12 réveil, 13 composants, 14 données).
- Maquette en ligne, pour les humains (connexion claude.ai requise) : https://claude.ai/artifact/MT8fyju3PWB3M4jUKyKLgo, page « Variante organique ».
- Le contrat UI ↔ firmware reste `ui/pod.slint` (ADR-0034). Les champs marqués « extension » ci-dessous n'existent pas encore. Ils passent par un ADR avant d'être ajoutés.

## Principes

- PWR court = Retour partout, la règle la plus simple à retenir. Sur la Bibliothèque, il éteint l'écran ; quand le réveil sonne, il fait « Encore 5 min ».
- BOOT court = Entrée sur l'élément focalisé (anneau de 3 px), action au relâchement.
- Cibles tactiles de 64 px pour les actions (72 px pour le transport et les boutons d’une ligne dépliée) : 48 px ne mesurent que 3,8 mm sur cet écran. Une zone tactile peut déborder du dessin sur ce qui ne se touche pas (t-312) : tout l’en-tête fait Retour, la barre de lecture prend aussi les temps en dessous.
- Aucune donnée inventée : ce qui manque au contrat est listé en fin de document.

## Système de design (`ui/theme.slint`, global `Theme`, déjà écrit : importe-le, ne le recopie pas)

Couleurs (hex, avec la valeur RGB565 entre parenthèses) :
| Nom | Hex | Usage |
|---|---|---|
| nuit | #000000 (0x0000) | fond de tous les écrans |
| abysse | #103038 (0x1187) | surfaces : cartes, boutons secondaires, pistes de barres, bandeaux |
| écume | #E8F8F0 (0xEFDE) | texte principal, icônes, anneau de focus autour d'un fond lagon |
| galet | #88A8B0 (0x8D56) | texte secondaire, épisodes écoutés, désactivé |
| lagon | #40C0E0 (0x461C) | ce que tu peux faire : action, lecture, progression, anneau de focus ailleurs |
| corail | #F89070 (0xFC8E) | ce qui demande ton attention (ADR-0044) : nouveautés, réveil et alertes (batterie faible, échec, heure inconnue) |
Contour discret (désactivé, tuiles « off ») : #284850 (0x2A4A).

Typographie : Nunito (500/600/700) pour le texte et Fredoka (500/600) pour les chiffres et les heures, licences OFL, à ajouter dans `ui/fonts/` avec leur licence. Avec `EmbedForSoftwareRenderer`, Slint pré-rend chaque taille : n'utilise que celles-ci.
- Grand, Fredoka 500 (pas de gras, interlettrage normal : en gras ces chiffres bavent sur l'AMOLED) : 88 px (sélecteur d'heure, sonnerie) et 48 px.
- Titre, Nunito 600 : 30 px (en-tête de la Bibliothèque) et 26 px (en-têtes, titre en Lecture).
- Texte, Nunito 500 : 24 px (titres d'épisodes) et 20 px (boutons, bandeaux).
- Méta, Fredoka 500 : 20 px (barre d'état, durées) et 18 px (légendes).
Vérifie que les accents français, œ, ’, « », …, − et → s'affichent.

Espacements sur une grille de 4 px (pas courants : 8, 12, 16, 24). Marge d'écran : 16 px, et 8 px pour les listes. Rayons, pour un rendu organique en galets et feuilles : 20 (bandeaux, tuiles), 24 (boutons, lignes), cercle complet (boutons ronds, interrupteurs, badges). Les cartes et les lignes dépliées ont une forme de « feuille » : 28 px sur trois coins et 10 px sur le coin bas-droit (`border-top-left-radius` etc. dans Slint).
Cibles tactiles : 72 px pour le transport et les boutons d’une ligne dépliée, 64 px pour une action et le volume, 56 px pour Retour (mais tout l’en-tête est tactile), les interrupteurs, 48 px seulement pour ↑ ↓ × en mode Modifier. L'écran fait environ 322 ppi, donc 48 px ne mesurent que 3,8 mm.

États des composants : **normal** ; **pressé** (couleurs inversées tant que le doigt est posé, l'action part au relâchement) ; **focalisé** (anneau de 3 px, écume autour d'un fond lagon, lagon ailleurs) ; **désactivé** (fond nuit, contour #283450, texte galet).

Icônes : vectorielles, grille 24 px, trait de 2,5 px, bouts ronds, une seule couleur. Les tracés SVG sont dans la planche « Système de design » de la maquette ; reprends-les en `Path` Slint, ou en SVG embarqués dans `ui/icons/`. Liste : wifi, wifi-connexion (arcs en pointillés), wifi-off, éclair, lecture, pause, reculer, avancer, volume, plus, moins, retour, chevron bas/droite/haut, coche, téléchargement, alerte, carte SD, réveil, cloche, zz, ×, flèche haut, flèche bas, répéter, playlist, copier, casque, plus un anneau de progression et une batterie qui se remplit.

## Focus et boutons

Chaque écran a un focus par défaut. BOOT court valide l'élément focalisé. Toucher un élément y déplace le focus. Dans les listes, le focus suit le défilement : c'est la première ligne entièrement visible.

| Écran | Focus par défaut | BOOT court | PWR court |
|---|---|---|---|
| Bibliothèque | 1re émission visible | ouvre l'émission | éteint l'écran (la lecture continue), n'importe quel bouton le rallume |
| Années, Mois | 1re ligne visible | ouvre l'année ou le mois | retour (en sautant un niveau à une seule entrée) |
| Épisodes | 1er épisode non écouté et téléchargé ; « Lire » quand la ligne est dépliée | déplie la ligne, puis Lire | replie la ligne ouverte, sinon retour (en sautant un niveau à une seule entrée) |
| Lecture | lecture/pause | pause / reprise | retour (la lecture continue) |
| Pas de carte SD, bibliothèque vide | aucun | rien | éteint l'écran |
| Réveil (vue d'ensemble) | tuile du prochain jour qui sonne | ouvre ce jour | retour |
| Réglage d'un jour | OK | OK (enregistre et revient) | retour |
| Périodicité | option en cours | choisit l'option focalisée | retour |
| Playlist Réveil | Modifier (OK en mode Modifier) | entre ou sort du mode Modifier | quitte Modifier, sinon retour |
| Ça sonne | Arrêter | Arrêter ; l'appui long de BOOT ne doit pas éteindre | Encore 5 min (seule exception) ; pendant le snooze, éteint l'écran |

## Écrans et composants

Barre d'état (largeur × 36) : réseau à gauche (`network`), heure au centre (« 7h05 » en écume, « --h-- » en corail tant qu'elle n'est pas réglée ; `clock-minute`, ADR-0050), batterie à droite (`battery-percent`, plus un éclair lagon si `charging`). Le pourcentage et l'icône passent en corail à 10 % ou moins quand l'appareil n'est pas en charge.

1. **Bibliothèque** (racine). En-tête de 56 px : « Bibliothèque » en 30 px (jamais tronqué), un bouton rond Paramètres de 48 px (roue dentée écume sur abysse, galet pressé, tactile seulement) qui ouvre Paramètres, et une puce « ⏰ mar 7h05 » (48 de haut, fond abysse, icône corail) qui ouvre le Réveil ; en portrait la puce n'a que son icône (corail si un réveil est prévu, galet sinon), faute de place. Lignes d'émission de 80 px : `Show.title` en 26/600 tronqué par « … », et à droite un badge corail `Show.unplayed` (≥ 48×36), ou une coche galet à 0. Le toucher appelle `select-show(id)`. Indicateur de défilement : 4 px galet à droite.
   Mini-lecteur, visible si `playback != stopped` : en portrait, bandeau de 80 px en bas, fond abysse (barre de progression de 4 px en haut, bouton rond lagon de 64 px pause/reprise (icônes 32 px), dont la zone tactile déborde de 12 px jusqu’aux bords de l’écran, `now-playing-title` en 24/600 (implémenté en 24/500), « 12:34 / 30:00 » en Fredoka 20 galet, chevron haut). En paysage, rail de 156 px à droite (« En cours », titre sur une ligne tronquée par « … », barre, temps, bouton de 64 px en bas). Toucher le mini-lecteur ouvre Lecture.
2. **Années, Mois** (t-286, ADR-0042). Une émission s'ouvre sur ses années (`years`), une année sur ses mois (`months`), un mois sur ses épisodes. En-tête : retour et `Show.title` (Années) ou l'année (Mois). Lignes de 80 px comme la Bibliothèque : « 2026 » ou « Décembre » en 26/600, et à droite le badge corail `Period.unplayed`, ou une coche galet à 0. L'année 0 (mois 0) se lit « Sans date ». Un niveau à une seule entrée n'apparaît pas : le backend la sélectionne (`selected-year`, `selected-month`).
   **Épisodes.** En-tête : retour et le mois (« Décembre 2026 », ou « Sans date »). Ligne de 112 px : indicateur d'état 48×48 (téléchargé : rond abysse + ▶ lagon ; en cours : anneau lagon 0–99 % `download-percent` ; en attente : cercle pointillé galet ; échec : cercle et ⚠ corail ; écouté : coche galet et titre galet), puis le titre en 24/500 sur 2 lignes (« … » au-delà), une méta Fredoka 20 (« 30 min · reste 17 min », « 64 % », « En attente », « Échec du téléchargement » en corail), une barre de 4 px si `position-s > 0`, et un chevron. Un point corail de 8 px précède la méta tant que l'épisode n'a jamais été commencé (ni écouté, ni entamé, ni en échec ; en attente compris). Une alerte garde toujours son icône : le corail seul ne la distingue pas d'une nouveauté.
   Toucher une ligne la déplie (une seule à la fois, fond abysse, 224 px de haut) : titre sur 3 lignes maximum, méta et barre, puis 3 boutons de 72 px. **Lire** (lagon, `play(id)`, désactivé si l'épisode n'est pas téléchargé), **Écouté** (`mark-played(id)`, puis la ligne se replie ; une fois écouté, « Déjà écouté » désactivé), **Réveil** (ajoute à la playlist ou retire ; contour corail s'il y est déjà ; nécessite l'extension). Un épisode présent dans la playlist affiche une petite icône réveil dans sa méta : corail pour celui que jouera la prochaine sonnerie (`WakeEpisode.next`), galet pour les autres.
3. **Lecture.** En-tête : chevron bas « réduire » et « Lecture ». En dessous, l'image du podcast (96×96, rayon 28 ; sans image, une tuile abysse avec une icône image galet) et, à sa droite, le titre en 22/600 sur 3 lignes ; au-delà, défilement horizontal (30 px/s, pause de 1 s). Implémenté (t-243, ADR-0039) : 26/600 sur 2 lignes, tronqué par « … », sans défilement. En paysage, chevron, image et titre tiennent sur une seule rangée. Barre de 8 px avec curseur de 24 et zone tactile de 56, prolongée de 24 px sur les temps (t-312) : un toucher appelle `seek-by(cible − position)`. Temps : `position-s` à gauche, « −restant » à droite, « --:-- » si `duration-s == 0`. Transport : −15 (96×72, `seek-by(-15)`), lecture/pause (cercle lagon de 88, 72 en paysage), +30 (`seek-by(30)`) ; un appui long répète toutes les 400 ms. Volume : bouton − 64, icône, barre écume avec curseur de 24, valeur, bouton + 64 (`volume-down` / `volume-up`, appui long qui répète) ; la zone tactile de la barre fait 64 de haut, couvre aussi l’icône (qui donne 0) et la valeur (qui donne 100) jusqu’à celle des boutons, et déborde de 16 px dessous (t-329) ; un toucher sur la barre appelle `volume-set` à l'endroit touché (saut direct, comme tout curseur), un glissement suit le doigt, même hors de la barre ; toucher la barre ne déplace pas le curseur BOOT (t-287) ; leur zone tactile (`reach` de `RoundButton`) déborde de 16 px dessous et sur les côtés, jamais au-dessus, pour prendre les appuis entre eux et le bord de l'écran (t-288). Un bandeau prend la place d'un texte, pas d'une rangée (voir 4, t-319). En paysage : titre dans l'en-tête, puis progression, transport et volume ; toute la rangée chevron, image et titre fait « réduire » (t-312).
4. **États particuliers.** Écrans pleins : `storage-ready == false` (icône SD corail, « Pas de carte SD », « Remets la carte microSD… Le réveil sonnera quand même, avec le son intégré. ») et `shows` vide. Bandeaux de 48 px sous l'en-tête (fond abysse, rayon 20) : hors ligne (corail, « Hors ligne · seuls les épisodes téléchargés se lisent »), connexion (écume, wifi en pointillés), batterie ≤ 10 % (corail, refermable), en charge (éclair lagon, 3 s puis disparaît). Un téléchargement échoué n'a pas de bandeau : l'échec reste sur sa ligne. Implémenté (t-244) : un seul bandeau à la fois, par priorité batterie > en charge > hors ligne > connexion ; texte sur une ligne tronquée par « … » ; affiché seulement par l'écran visible (Bibliothèque, Mois, Épisodes, Lecture). Dans Lecture, le bandeau ne prend pas de rangée : il remplace « Lecture » dans l'en-tête en portrait, et la seconde ligne du titre en paysage (le titre tient alors sur une ligne) ; Lecture garde ses tailles, et un toucher sur le bandeau ne fait rien, sauf sur sa croix (t-319). Le bandeau batterie fermé revient à 5 % s'il avait été fermé au-dessus, et de nouveau après une recharge à 15 % (une jauge qui oscille autour de 10 % ou un branchement bref ne le rouvrent pas) ; il ne s'affiche pas en charge. « En charge » apparaît 3 s au branchement du câble, pas pendant la première seconde après le démarrage (déjà en charge). Hors ligne, un épisode en attente ou en cours de téléchargement affiche « Attend le réseau » (avec sa durée ou son pourcentage). Sans carte, l'écran plein remplace la liste de la Bibliothèque (il l'emporte sur « Aucune émission ») et retirer la carte ramène à la Bibliothèque depuis Mois ou Épisodes ; Lecture reste ouverte et y revient à sa fermeture. Écran plein `shows` vide : icône casque lagon, « Aucune émission », « Les émissions s’ajoutent depuis l’ordinateur. Dès qu’elles arrivent, elles s’affichent ici. ».

5. **Paramètres** (t-341). Ouvert par la roue dentée de la Bibliothèque. En-tête : retour et « Paramètres ». Trois lignes de 80 px (icône, libellé en 24, chevron galet) : « Wi-Fi », « Ajouter une émission », « Effacer les épisodes ». Désactivées tant que leurs actions n'existent pas (t-342 à t-344) : contour, icône et texte galet. Pas de focus : BOOT ne fait rien ; PWR et l'en-tête ramènent à la Bibliothèque.

6. **Clavier** (t-341, ADR-0049, composant `Keyboard`). Clavier alphabétique (pas AZERTY) pour un enfant : champ d'une ligne en haut (56 px, 48 en paysage ; fond abysse ; la fin du texte reste visible), puis une grille de touches abysse (rayon 20) de 6 colonnes en portrait, 8 en paysage, hautes de 48 à 64 px. Pages : minuscules (⇧ pour une majuscule, deux fois pour les verrouiller, contour lagon), `123` (chiffres et ponctuation), `#+=` (symboles et é è ê à ç ù ô î). Dernière rangée : ⇧ (ou l'autre page de symboles), `123`/`abc`, espace (trait galet), OK lagon. Une touche agit au relâcher et passe en écume pendant l'appui ; ⌫ répète si on le tient. Mot de passe (`secret`) : texte en clair par défaut, l'œil le masque (points écume). BOOT = OK, PWR = Retour. La démo est la page 4 de la galerie de theo-sim.

## Réveil (extension du contrat)

5. Ajoute au contrat un global `Alarm` (dans `ui/alarm.slint`, ou dans `pod.slint` si tu le justifies dans l'ADR). Écris d'abord un ADR qui décrit l'extension. Elle reste « sim-first » (pas de source firmware pour l'instant) : implémente-la dans le faux backend de theo-sim. Champs proposés :
   - `enabled: bool` ; `schedule-a`, `schedule-b` : `[AlarmDay]` de 7 éléments `{ enabled, hour, minute }` (minutes au pas de 5) ; `biweekly: bool` ; `current-week-is-a: bool` (pour fixer la semaine de départ) ; `next-day: int` (−1 si aucun réveil), `next-hour`, `next-minute` ; `clock-synced: bool`, `now-hour`, `now-minute`, `today: int` (0 = lundi) ; `week-preview: [WeekPreview]` (4 semaines : libellé, A/B, jours actifs, heure) ; `playlist: [PlaylistEntry { episode-id, title, show-title, played, download, download-percent }]` et `playlist-next: int` ; `ringing: RingState { idle, episode, builtin, snoozed }`, `snooze-until-h/m`, `low-battery-risk: bool`.
   - Callbacks : `set-enabled(bool)`, `set-day(week, day, enabled, hour, minute)`, `copy-to-school-days(week, day)`, `set-biweekly(bool)`, `set-current-week-a(bool)`, `playlist-add(id)`, `playlist-remove(id)`, `playlist-move(id, delta)`, `stop()`, `snooze()`.
   Le backend calcule tout : prochain réveil, semaine en cours, aperçu, prochain épisode de la playlist (premier non écouté et téléchargé ; on repart du début quand tout est écouté).
   Écrans :
   a. **Vue d'ensemble** : interrupteur général (72×56, piste corail), carte « Prochain réveil / mardi 7h05 » en corail, onglets « Semaine A · en cours » / « Semaine B », tuiles de jour 78×72 sur une grille de 4 colonnes en portrait (7 tuiles de 56×80 sur une ligne en paysage). Une tuile : jour en Fredoka 18 (corail si c'est aujourd'hui), « 7h05 » ou « off ». Puis les lignes « Périodicité » et « Playlist Réveil ».
   b. **Réglage d'un jour** : en-tête « Mardi · sem. A » avec interrupteur. Deux colonnes heures / minutes (+ 120×56, chiffres Fredoka 88, − 120×56) séparées par « h ». Appui long : 4 pas/s, puis 12 pas/s après 1,5 s ; les valeurs bouclent. Boutons « Copier sur les jours d'école » (lundi à vendredi de la même semaine, même pour un jour coupé ; bandeau « Copié sur lun–ven (sem. A) » 2 s sous l'en-tête, « (sem. A) » seulement si les semaines alternent, relancé par une nouvelle copie, fermé d'un toucher qui ne passe pas aux réglages dessous ; `alarm-copy-to-school-days`, ADR-0047) et OK (lagon, focalisé). Jour coupé : chiffres galet, ± désactivés.
   c. **Périodicité** : choix « Chaque sem. / 1 sem. sur 2 », choix « Cette semaine est : A / B », aperçu des 4 semaines (dates, puce A pleine ou B en contour, 7 carrés de jours actifs, heure). Tant qu'il ne lit pas la date (`clock-day`, t-354), l'aperçu nomme les semaines depuis celle-ci (« Cette sem. », « +1 sem. » ; « S », « S+1 » en paysage).
   d. **Playlist** : lignes de 80 px (numéro, titre, émission, état ; le prochain épisode sur fond abysse avec « ▶ prochain » en corail). Le mode Modifier affiche ↑ ↓ × de 48 px. Bouton « Ajouter depuis la bibliothèque ». Pas de glisser-déposer. Les polices embarquées n'ont pas « ▶ » : l'icône réveil le remplace. Sous le titre : l'état puis l'émission en galet (« prochain · Les Odyssées », « Écouté », « Prêt », « 40 % », « En attente », « Échec » en corail ; hors ligne, « Attend le réseau » ou « Attend le réseau · 40 % » comme sur Épisodes ; l'état garde sa largeur, une émission longue est tronquée). Contrat : `WakeEpisode.show-title`, `download`, `download-percent` (t-345, ADR-0048).
   e. **Ça sonne** (plein écran, sans barre d'état) : « 7h05 » en Fredoka 88, la date en corail, une carte avec le titre de l'épisode (ou « Son du réveil intégré » avec une cloche) et un volume qui monte. Bouton « Encore 5 min » de 64 px, piste « Glisse pour arrêter » (rond corail de 56 à 64 px ; relâché avant le bout, il revient), et rappel « BOOT arrêter · PWR +5 min ». Après Arrêter, on va sur Lecture avec l'épisode en pause (avec le son intégré, on reste sur l'écran d'avant). Tant qu'il ne lit pas l'horloge (`clock-*`, t-353), l'écran montre l'heure du réveil vu au repos (la fin du « Encore 5 min » s'il y en a eu un) et son jour (« mardi ») ; un réveil arrivé avec son heure, au démarrage par exemple, affiche « Réveil ». La carte montre l'émission et la place dans la playlist (« Les Odyssées · n°2 de la playlist », la place seule sans émission ; t-345). En paysage, la piste dit « Glisse » et le son intégré « Son intégré ». Pendant les 5 min, PWR éteint l'écran et BOOT arrête.
   f. **Cas à prévoir** : playlist vide ou rien de téléchargé (son intégré : la ligne Playlist de Réveil le dit en corail, « Sonnerie » en paysage, et la carte de Ça sonne ajoute « Aucun épisode prêt dans la playlist ») ; heure non synchronisée (« --h-- » dans la barre d'état, bandeau corail « Heure pas encore réglée : elle se règle seule dès que le Wi-Fi est capté. » à la place de la carte du prochain réveil, comme la maquette ; puce « heure ? » en paysage) ; `low-battery-risk` (bandeau corail « 9 % : branche-moi, sinon pas de réveil mardi 7h05 », « Réveil mar 7h05 : branche-moi » sur la ligne de Lecture, et puce réveil cerclée de corail). Contrat : `clock-synced` et `alarm-low-battery-risk` (ADR-0046), l'heure dans `clock-day`/`clock-minute` (ADR-0050).

## Navigation

Bibliothèque → Années → Mois → Épisodes (toucher une émission, une année, un mois ; un niveau à une seule entrée est sauté) → Lecture (Lire). Bibliothèque → Lecture (mini-lecteur). Bibliothèque → Réveil (puce) → Réglage d'un jour, Périodicité, Playlist. Bibliothèque → Paramètres (roue dentée). L'heure du réveil ouvre « Ça sonne ». Arrêter mène à Lecture ; Encore 5 min mène à un écran noir avec « 7h10 » en galet pendant 5 min. PWR et la flèche ← remontent d'un niveau. Garde la pile de navigation dans l'UI : c'est de l'état de présentation, pas du métier.

## Données manquantes (ne pas inventer, signaler)

- Pas d'action pour relancer un téléchargement échoué : pas de bouton « Réessayer ».
- Pas de « marquer comme non écouté » : le bouton Écouté reste désactivé une fois coché.
- Pas de titre d'émission pour l'épisode en cours : il n'apparaît pas sur Lecture.
- Pas de volume cible pour le réveil.
- Pas de dates de publication.

## Image du podcast (extension demandée)

Ajoute `now-playing-cover: image` à `Pod` (et note-le dans l'ADR de l'étape 4, ou dans un ADR à part). Dans theo-sim, mets une image de test générée (aucun logo réel). Côté firmware (plus tard) : réduire l'image à 96×96 en RGB565 (18 Ko) au téléchargement, avec tramage pour éviter les bandes, la stocker sur la SD puis la charger dans un `slint::Image` (par exemple via `SharedPixelBuffer`). À vérifier : le coût mémoire et le décodage JPEG/PNG sur l'ESP32-S3.

