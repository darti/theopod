# Page d'accueil à grosses tuiles (t-428)

Maquette : https://claude.ai/artifact/SYXguqNbTMzZnXtFQV3V6F (1:1, portrait et paysage).

## Intention

Un écran racine « Accueil » avec de grosses tuiles : Podcasts, Réveil, Lecture et Paramètres. Chaque module revient à cet Accueil. Le but est de simplifier le bandeau du haut : tous les écrans ont le même en-tête « ← Titre ». La Bibliothèque perd sa roue dentée et sa puce réveil.

## Objectifs, non-objectifs

- Objectifs :
  - une navigation en étoile depuis l'Accueil ;
  - un en-tête identique partout ;
  - garder sur l'Accueil ce que l'en-tête de la Bibliothèque montrait : le prochain réveil, et la lecture en cours.
- Non-objectifs :
  - pas de nouveau module ;
  - pas de changement à l'intérieur des écrans existants, en dehors de leur en-tête et de la cible de Retour.
- Anti-objectif : il ne faut pas plus d'appuis qu'aujourd'hui pour reprendre la lecture ou pour voir le prochain réveil.

## Approches

- **A (choisie) : nouvel écran `Screen.home`, racine de la navigation, plus un champ de contrat `unplayed-total`.**
  - Le badge de Podcasts compte les épisodes non écoutés.
  - Slint ne sait pas additionner un modèle, donc le backend fournit le total.
- B : même écran sans chiffre sur Podcasts, et sans changement du contrat. Écartée : on perd le signal « il y a du nouveau » sur l'Accueil.

## Conception

**Accueil** (`ui/screens/home.slint`) :
- Barre d'état, puis une grille de 2 colonnes : marge 16, espacement 12, haut 8. Les tuiles font environ 162×184 en portrait et 202×144 en paysage.
- La grille défile verticalement, pour accueillir d'autres tuiles plus tard. Les quatre tuiles actuelles remplissent l'écran exactement. Les suivantes s'ajoutent en dessous, toujours sur 2 colonnes.
- La taille des tuiles reste fixe. Un bandeau ou une tuile de plus fait défiler la grille au lieu de la tasser.
- Un indicateur de défilement de 4 px galet, à droite comme dans la Bibliothèque, apparaît seulement quand la grille déborde.
- Le défilement suit le focus : la tuile focalisée reste entièrement visible.
- La liste des tuiles est un modèle dans `home.slint` (`[HomeTile]` : icône, libellé, cible), pour qu'ajouter une tuile soit une ligne. Lecture garde son contenu spécial.
- Chaque tuile a le fond abysse et la forme « feuille » (rayons 28 et 10). L'icône est au-dessus du libellé en 26/600 : 64 px en portrait, 48 px en paysage. La maquette mettait l'icône à gauche en paysage, mais « Paramètres » en 26/600 ne tient pas à côté d'une icône dans 202 px.
- Les icônes de 64 (et de 48 si elles manquent) viennent de `tools/ui-icons/generate.py` (ADR-0037).
- Le contenu des tuiles :
  - **Podcasts** : icône casque ; badge corail `unplayed-total` (≥ 48×36) en haut à droite, absent à 0.
  - **Réveil** : icône réveil, en corail si un réveil est prévu. Dessous, la même chaîne que l'ancienne puce (« mar 7h05 » en corail, « off » en galet), réutilisée depuis `NextAlarmChip` ou sa logique. La puce cerclée de corail en cas de `low-battery-risk` devient une tuile cerclée de corail.
  - **Lecture** :
    - Si `playback == stopped`, la tuile est grisée : contour `contour`, sans fond, icône ▶ et texte « Rien en cours » en galet. Elle est inactive et n'est pas focalisable.
    - Sinon, la tuile a un rond lagon de 64 (pause ou reprise, comme le mini-lecteur) et `now-playing-title` sur 2 lignes, tronqué par « … ». Elle a aussi une barre de 4 px de `position-s / duration-s`. Toucher en dehors du rond ouvre Lecture.
  - **Paramètres** : roue dentée.

**Focus et boutons sur l'Accueil** :
- Le focus par défaut est sur Lecture si quelque chose joue, sinon sur Podcasts.
- Le focus passe d'une tuile active à l'autre, dans l'ordre de lecture. BOOT ouvre la tuile focalisée. Sur Lecture, BOOT ouvre l'écran Lecture ; il ne met pas en pause.
- PWR court éteint l'écran (la lecture continue). C'est le comportement qu'avait la Bibliothèque.

**Navigation** (pile de présentation dans `ui/main.slint`, comme aujourd'hui) :
- Depuis l'Accueil, on va vers :
  - Podcasts (la Bibliothèque actuelle, renommée « Podcasts » dans l'en-tête) ;
  - Réveil ;
  - Lecture ;
  - Paramètres.
- Retour (PWR ou en-tête) : de Podcasts, Réveil et Paramètres vers l'Accueil. De Lecture, retour vers l'écran d'origine (Accueil, Podcasts ou Épisodes).
- Le démarrage et l'allumage (BOOT court quand l'écran est éteint) arrivent sur l'Accueil.
- Supprimer tous les épisodes ramène à l'Accueil. Ne plus suivre ramène à Podcasts.
- Retirer la carte ramène à Podcasts depuis Mois ou Épisodes.
- Arrêter un réveil mène toujours à Lecture.

**Podcasts** :
- L'en-tête devient « ← Podcasts » (26/600, retour de 56, tout l'en-tête est tactile, comme les autres écrans).
- La roue dentée et la puce réveil disparaissent.
- Le mini-lecteur reste, avec le même comportement en portrait et le même rail en paysage.
- L'écran plein « Pas de carte SD » et l'écran vide restent dans Podcasts. L'Accueil reste utilisable sans carte : le badge est à 0.

**Bandeaux** (hors ligne, batterie, etc.) : l'Accueil les affiche sous la barre d'état, comme les autres écrans de premier niveau. La zone de défilement perd une rangée de bandeau (`banner-row`), et les tuiles gardent leur taille.

**Contrat** (`ui/pod.slint`, ADR-0034) :
- Nouveau champ `in property <int> unplayed-total`.
- Le firmware (`src/pod.rs`) et theo-sim (`tools/theo-sim/src/bind.rs`) le remplissent là où ils posent `shows`, avec la somme des `unplayed`.

**Documentation** :
- un ADR de navigation : prendre le numéro libre suivant sur `origin/main` au moment du commit, sachant que 0057 est déjà pris sur la branche handwriting ;
- `docs/design/README.md` : sections 1, Navigation, Focus et tableau des boutons ;
- de nouvelles captures dans `docs/design/screens/`.

**Tests** :
- tests UI de theo-sim, dans les fichiers `ui_*_tests.rs` existants ou dans un nouveau `ui_home_tests.rs`. Ils couvrent :
  - la racine et le focus par défaut ;
  - PWR sur l'Accueil ;
  - le retour de chaque module ;
  - la tuile Lecture grisée ou active ;
  - le badge ;
  - le réveil puis Lecture ;
  - le défilement quand un bandeau est affiché : la tuile focalisée reste visible.
- un test hôte du calcul de `unplayed-total`.

## Laissé au constructeur

- la position exacte du badge et du texte, à ajuster au rendu de theo-sim ;
- les noms de composants ;
- la factorisation de l'en-tête commun s'il n'existe pas encore.
