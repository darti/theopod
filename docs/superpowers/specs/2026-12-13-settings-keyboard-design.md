# Paramètres : accès depuis la Bibliothèque et clavier à l'écran (t-341)

Parent : t-340 (écran Paramètres). Suites : t-342 (Wi-Fi), t-343 (recherche
et abonnement), t-344 (effacer les épisodes).

## Intention

Theo, 11 ans, règle lui-même son Pod : il choisit le Wi-Fi, cherche une
émission et s'y abonne, efface ses épisodes. t-341 pose ce dont les trois
suites ont besoin : un écran Paramètres qu'il trouve seul depuis la
Bibliothèque, et un clavier à l'écran qu'il utilise sans fautes de frappe
sur un écran de 368 px.

## Objectifs

- Un bouton Paramètres visible dans l'en-tête de la Bibliothèque.
- Un écran Paramètres avec ses trois lignes (Wi-Fi, Ajouter une émission,
  Effacer les épisodes), encore inactives.
- Un composant `Keyboard` réutilisable par t-342 et t-343, mis au point
  dans theo-sim.

## Non-objectifs

- Aucune action réelle (Wi-Fi, recherche, effacement) : elles viennent avec
  t-342 à t-344, qui étendront `ui/pod.slint` (ADR à ce moment-là).
- Pas de verrou parental : l'enfant est l'utilisateur.

## Anti-objectifs

- Des touches sous 48 px : l'enfant ferait des fautes invisibles dans un mot
  de passe.
- Un clavier qui exige une gymnastique (changer de moitié, appuis multiples
  par lettre).

## Contraintes

- Écran 368×448 (paysage 448×368), cibles tactiles ≥ 48 px, idéalement 56.
- Design system `ui/theme.slint` ; polices pré-rendues
  (`EmbedForSoftwareRenderer`) : chaque caractère d'une touche doit être
  embarqué, tailles existantes seulement.
- PWR court = Retour, BOOT court = Entrée ; pas d'attente non bornée dans la
  boucle UI (ADR-0009).
- Pas de changement du contrat `ui/pod.slint` dans t-341.

## Approches

- **A. Alphabétique, grandes touches (choisie).** 6 touches par rangée
  (≈ 56 px), pages minuscules / majuscules / chiffres et symboles. Une
  lettre = un appui, ordre facile à trouver.
- B. AZERTY coupé en deux moitiés : familier, mais il faut changer de
  moitié sans cesse ; pénible et source d'erreurs pour un mot de passe.
- C. AZERTY complet à 34 px avec bulle agrandie : 2,7 mm par touche, trop de
  fautes, invisibles dans un champ masqué.

L'utilisateur a choisi A.

## Conception

**Accès.** Bouton rond de 56 px (icône roue dentée, nouvelle icône 24 px
dans `ui/icons/`) dans l'en-tête de la Bibliothèque, entre le titre et la
puce réveil. Toucher ouvre Paramètres. *Mon choix* : le focus BOOT de la
Bibliothèque reste sur les émissions ; la roue dentée est tactile seulement,
comme la puce réveil aujourd'hui.

**Navigation.** Nouvel écran `Screen.settings` dans la pile de
`ui/main.slint`. PWR et l'en-tête font Retour vers la Bibliothèque.

**Écran Paramètres.** En-tête « Paramètres » avec retour, puis trois lignes
de 80 px (composant `Row`) : « Wi-Fi », « Ajouter une émission »,
« Effacer les épisodes », avec icône et chevron. Dans t-341 elles sont
désactivées (style désactivé du design system), avec un commentaire
`// MVP: t-342` etc. Focus par défaut : la première ligne ; BOOT ne fait
rien tant qu'elle est désactivée.

**Clavier (`ui/components/keyboard.slint`).**

```
[ texte saisi…          ⌫ ]
 a  b  c  d  e  f
 g  h  i  j  k  l
 m  n  o  p  q  r
 s  t  u  v  w  x
 y  z  ⇧  123 espace  OK
```

- Propriétés : `text` (in-out), `placeholder`, `masked` (bool, pour un mot
  de passe), `max-length`. Callbacks : `accepted(string)`, `cancelled()`.
- Pages : minuscules, majuscules, chiffres et symboles. *Mon choix* : ⇧
  vaut pour une lettre puis revient aux minuscules ; un second appui le
  verrouille (comme un téléphone).
- Champ de saisie : une ligne, défile pour montrer la fin du texte ; ⌫
  efface un caractère, appui long qui répète (même cadence que les ± du
  réveil).
- Champ masqué : *mon choix*, affiché en clair par défaut avec un bouton
  « œil » pour masquer : l'enfant tape seul et doit voir ses fautes.
- Retours : chaque touche passe en « pressé » (couleurs inversées) tant que
  le doigt est posé ; l'appui part au relâchement.
- PWR = `cancelled()`, BOOT = OK (`accepted`).
- Paysage : 8 colonnes de ≈ 52 px, champ en haut sans en-tête, 4 rangées.

**theo-sim.** Une page de démonstration du clavier, accessible depuis
Paramètres en simulation seulement, pour l'essayer en live reload.

## Laissé au constructeur

- La liste exacte des symboles de la page 123 (chiffres, `. , - _ @ ! ? ' #
  & * + / : ; = $ %` au moins) et si les accents (é è à ç ù) y tiennent ou
  demandent une 4ᵉ page.
- Vérifier que Nunito/Fredoka embarquent tous ces glyphes (lié à t-249).
- Le tracé de la roue dentée, dans le style des icônes existantes.

## Écarts retenus

Décidés pendant le plan et l'exécution (ADR-0049) :

1. `text` est `in`, pas `in-out` ; le clavier émet `typed(string)` et
   `erased()`, et `accepted()` n'a pas d'argument : le propriétaire a déjà
   le texte (Slint 1.18 n'a pas de sous-chaîne).
2. Pas de `max-length` dans le clavier : le propriétaire l'applique avec
   `theo_text::accepts`, une seule source de vérité.
3. Quatre pages : minuscules, majuscules, `123`, `#+=` (les accents
   é è ê à ç ù ô î sont sur `#+=`). Pas d'accents majuscules. Tous les
   caractères ASCII imprimables ont une touche (`~ ^ \ | [ ] { } < > "` et
   l'accent grave compris) : un mot de passe WPA peut les utiliser.
4. Paramètres n'a pas de focus BOOT : les trois lignes sont inactives
   jusqu'à t-342, t-343 et t-344, BOOT n'y fait rien.
5. La démo du clavier est la page 4 de la galerie de theo-sim, pas derrière
   Paramètres : `ui/main.slint` reste sans code de simulation.
6. La roue dentée fait 48 px (`touch-min`), pas 56, et en portrait la puce
   du réveil n'a plus que son icône : avec « Bibliothèque » et « mer 23h55 »
   l'en-tête débordait de 36 px. Le paysage garde l'heure.
7. Les propriétés `accessible-*` sont retirées par le compilateur du
   renderer logiciel (ADR-0039) : les tests passent par les ids, la
   géométrie et le comportement.
8. En paysage le champ fait 48 px, pas 56 : sous l'en-tête de la galerie,
   56 px laissaient les 4 rangées de touches à 46 px.
9. Slint 1.18 génère du Rust invalide pour un `for` sur `character-count` :
   le clavier passe par `max(0, …)`.
10. `masked` s'appelle `secret` : le champ *peut* être masqué (l'œil),
    il ne l'est pas par défaut ; l'état masqué reste interne.
11. Le titre des écrans racine (`ui/screens/common.slint`) n'est plus
    élidé (`min-width: preferred-width`) : la roue et la puce se serrent
    à sa place.
12. Le clavier expose `reset()` (minuscules, ⇧ levé, texte visible) : le
    propriétaire l'appelle à chaque entrée dans l'écran.
