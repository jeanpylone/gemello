# Gemello — Spécification

> *Gemello* (« jumeau » en italien) : retrouver les fichiers **et les arborescences** jumelles, en local, sur un NAS ou sur des disques amovibles.

Statut : brouillon v0.1 — 2026-12-22

---

## 1. Vision

Les outils existants (fdupes, jdupes, czkawka, dupeGuru…) comparent des **fichiers**. Sur un volume de plusieurs To et plusieurs millions de fichiers, ils produisent des listes inexploitables.

Gemello se distingue par trois axes :

1. **Raisonner en arborescences** — détecter les dossiers identiques, inclus ou similaires, et présenter le résultat au niveau le plus haut pertinent (« `Photos/2019` est une copie de `Backup/old/Photos-2019`, 12 Go »).
2. **Penser réseau** — un agent tourne là où sont les données (NAS, PC, disque amovible) ; seules les métadonnées et empreintes circulent ; le contenu d’un fichier ne circule que lorsqu’on l’ouvre.
3. **Agir sans risque** — plan d'actions relu avant exécution, quarantaine réversible, vérification octet par octet, journal et `undo`.

**Changement de cap (28 décembre 2026).** Gemello devient le **catalogue central de tous vos fichiers**, sur toutes vos machines et tous vos disques, même hors ligne : on y trouve, comprend, range, vérifie et nettoie. Chaque fichier garde son empreinte, y compris après suppression. La recherche de doublons devient une fonction parmi d'autres, intégrée à l'explorateur (le nom reste). On n'y ouvre ni n'édite les fichiers : le gestionnaire de fichiers du système le fait. Lots : A explorateur (page principale, barre latérale, liste, panneau de détails, badges de doublons) · B recherche par critères, dossiers intelligents, Trier devient « Ménage » · C fichiers sans sauvegarde, intégrité, « je l'ai déjà ? », historique · D opérations sur les fichiers (renommer, déplacer, copier d'une machine à l'autre) et règles automatiques · E vues par métadonnées et nouvelle direction artistique partout.

Licence : MIT OR Apache-2.0.

### Cible de dimensionnement

| Paramètre | Cible |
|---|---|
| Fichiers indexés (total, tous volumes) | 10 M+ |
| Volume de données | plusieurs To |
| Machine la plus faible à supporter | QNAP TS-251D (Celeron J4025 2 cœurs, 2–8 Go RAM, disques HDD) |
| RAM du hub pour analyser 10 M fichiers | < 1 Go |
| Rescan incrémental de 10 M fichiers sans changement | < 15 min sur NAS HDD |

---

## 2. Glossaire

| Terme | Définition |
|---|---|
| **Nœud** | Une instance de Gemello (même binaire), identifiée par un *device ID*. |
| **Agent** | Rôle d'un nœud qui indexe ses volumes locaux et exécute les actions. |
| **Hub** | Rôle d'un nœud qui agrège les index, analyse, et sert l'interface web. Un nœud peut être agent et hub à la fois. |
| **Volume** | Un système de fichiers identifié par son UUID (pas par son point de montage). Peut être *en ligne*, *hors ligne* ou *périmé*. |
| **Entrée** | Fichier, dossier ou lien symbolique indexé. |
| **Groupe de doublons** | Ensemble de fichiers de contenu identique (même empreinte complète). |
| **Jumeaux** | Paire/ensemble de dossiers en relation : *identiques*, *inclus* (A ⊂ B) ou *similaires* (A ≈ B à x %). |
| **Plan** | Liste d'actions proposées (quarantaine, hardlink, suppression…), relue puis exécutée. |
| **Espace récupérable** | Octets libérés si l'on ne garde qu'un exemplaire par groupe (hors hardlinks déjà partagés). |

---

## 3. Fonctions

### F1 — Sources et volumes

- **F1.1** Système de fichiers local (Linux, Windows, macOS), y compris montages SMB/NFS.
- **F1.2** Identification des volumes par UUID du système de fichiers (+ label, taille, type) ; un même disque USB est reconnu quel que soit son point de montage.
- **F1.3** Agent distant (voir §6) — mode prioritaire pour les NAS.
- **F1.4** Endroits sans agent : SFTP, WebDAV, S3 (0.1.44) ; en lecture seule, sauf SFTP et WebDAV quand l'utilisateur l'autorise (0.1.50) ; MD5 fournis par S3 réutilisés (0.1.50).
- **F1.5** Exclusions : motifs glob, dossiers système NAS par défaut (`@eaDir`, `#recycle`, `@Recycle`, `.@__thumb`, `.snapshot`, `@Recently-Snapshot`), fichiers parasites (`Thumbs.db`, `.DS_Store`, `desktop.ini`).
- **F1.6** Taille minimale de fichier (défaut : 1 octet ; les fichiers vides sont ignorés).

### F2 — Scan et index

- **F2.1** Parcours parallèle de l'arborescence (implémentation maison sur `rayon` ; `jwalk` est déprécié).
- **F2.2** Index persistant SQLite (WAL), un fichier par hub ; chemins stockés en arbre (`parent_id`, `name`).
- **F2.3** **Incrémental** : un fichier dont `(size, mtime, inode, dev)` n'a pas changé conserve ses empreintes.
- **F2.4** Scan **interruptible et reprenable** ; limitation d'I/O et de CPU (priorité basse, débit max, nb de threads).
- **F2.5** Détection des hardlinks (même `dev`+`inode`) : comptés une seule fois dans l'espace récupérable.
- **F2.6** détection des données partagées sans lien physique (0.1.43) ; surveillance en continu (inotify / FSEvents / ReadDirectoryChangesW).

### F3 — Doublons de fichiers (entonnoir)

1. Regroupement par **taille** (aucune lecture disque).
2. **Empreinte partielle** : BLAKE3 sur les 64 premiers Kio + 64 derniers Kio (+ taille), tronquée à 128 bits.
3. **Empreinte complète** : BLAKE3 256 bits, lecture séquentielle en gros blocs, parallélisée par disque physique (pas par fichier, pour ne pas faire « gratter » un HDD).
4. **Vérification octet par octet** : uniquement avant une action destructive, et uniquement entre fichiers d'une même machine. Entre machines, l'égalité BLAKE3-256 fait foi.

Seuls les fichiers en collision à l'étape *n* passent à l'étape *n+1*.

### F4 — Doublons d'arborescences (cœur du produit)

- **F4.1 Empreinte de Merkle** de chaque dossier, calculée en une passe ascendante :
  - mode **strict** : `H(dossier) = BLAKE3( tri( (nom, type, H(enfant)) ) )` — même structure, mêmes noms, même contenu ;
  - mode **contenu** : `H(dossier) = BLAKE3( tri-multiensemble( H(fichiers du sous-arbre) ) )` — même contenu, organisation ou noms différents.
  - Les entrées exclues (F1.5) ne participent pas à l'empreinte.
- **F4.2 Dossiers identiques** : regroupement par empreinte. **Suppression des redondances** : si deux dossiers sont jumeaux, leurs descendants ne sont pas rapportés séparément.
- **F4.3 Inclusion** : `contenance(A, B) = octets(A ∩ B) / octets(A)` sur les ensembles d'empreintes de contenu. A ⊂ B si contenance = 100 %.
- **F4.4 Similarité** : Jaccard pondéré par la taille ; seuil configurable (défaut 80 %).
- **F4.5 Passage à l'échelle** : génération de candidats par **index inversé** (empreinte → dossiers qui la contiennent, en ignorant les empreintes ultra-fréquentes) puis **MinHash/LSH** pour les similarités ; on ne compare finement que les paires candidates.
- **F4.6** Seuls les jumeaux **maximaux** sont rapportés : un groupe est masqué quand les parents de ses membres sont des dossiers distincts, jumeaux entre eux dans un autre groupe ; un dossier qui ne fait qu'envelopper un autre membre (`Backup/old/Photos`) est remplacé par le plus profond.
- **F4.8 Inclusions** : dossiers dont 100 % des octets existent ailleurs sans être jumeaux — *contenus* dans un autre dossier (plus gros), ou *éparpillés*. Candidats : `dup_bytes = total_bytes` ; conteneur = plus profond dossier commun aux ancêtres de toutes les copies (hors ancêtres du dossier) ; on explore l'intérieur des dossiers éparpillés. Proposés dans les plans (le conteneur est gardé).
- **F4.9 Comparaison** côte à côte de deux dossiers (identiques, déplacés/renommés, modifiés, seulement d'un côté) avec taux de couverture.
- **F4.7** Dans un groupe « même contenu », les dossiers sont répartis en *variantes* : même variante = copies exactes (noms et structure).

### F5 — Catalogue hors ligne

- **F5.1** L'index d'un volume reste consultable lorsqu'il est débranché/injoignable. La recherche indique pour un fichier d'un disque débranché « [nom du disque] chemin » et depuis quand le disque n'a pas été vu ; Réglages › Sources montre chaque disque avec son état et sa dernière apparition, et permet d'**oublier** un disque de cette machine qui n'est pas branché (retiré, perdu) : ses entrées, ses analyses et ses réglages sortent de l'index, puis l'analyse est relancée (`DELETE /api/volumes/{id}`, 409 si le disque est branché ou appartient à une autre machine).
- **F5.2** Statut par volume : en ligne / hors ligne / périmé (dernier scan > N jours, configurable).
- **F5.3** Requêtes croisées : « ces fichiers existent déjà sur *Archives-2018* (hors ligne, vu le 3 nov.) ».
- **F5.4** Les actions sur un volume hors ligne sont mises en attente et exécutées à sa prochaine connexion (avec rescan préalable de la zone concernée).

### F6 — Actions

- **F6.1 Règles de sélection** (« quel exemplaire garder ») combinables et ordonnées : chemin prioritaire, volume prioritaire, plus ancien / plus récent, nom le plus court, profondeur minimale, motif à éviter (`copy`, `(1)`, `- Copie`…).
- **F6.2 Actions** (M3) : **quarantaine** (dossiers et fichiers : `rename` vers `<base>/.gemello-quarantine/plan-<id>-<jeton>/…`, où `<base>` est le plus haut dossier accessible en écriture du même système de fichiers au-dessus de l'élément — jamais un dossier temporaire partagé à sticky bit comme `/tmp`), corbeille du bureau, ou **lien** vers la copie gardée, fichiers identiques seulement (`links.rs`, 0.1.51 ; `PUT /api/cart {action}`, choix dans le panier, `gemello plan new --action`) : **clone** (`reflink` : données partagées, fichiers indépendants ; Btrfs, XFS, APFS ; sous Linux par `FIDEDUPERANGE`, où le noyau recompare lui-même et où le fichier garde inode, dates, droits et attributs), **lien physique** (`hardlink`, même système de fichiers), **lien symbolique** (`symlink`, même machine, relatif sur un même système de fichiers ; pas sous Windows). Ce qui ne peut pas devenir un lien (dossiers, autre disque) va en quarantaine, et le panier le dit. L'espace est libéré tout de suite ; annuler refait une copie indépendante, ce qui demande que la copie gardée soit encore là (sauf pour un clone). Un lien symbolique casse si le fichier gardé est ensuite déplacé ou supprimé. Export CSV/JSON.
- **F6.3 Plan** : toute action passe par un plan, affiché avec l'espace gagné, **dry-run par défaut**.
- **F6.4 Garde-fous** : chaque élément retiré a un exemplaire *gardé* qui n'est jamais retiré ni contenu dans un dossier retiré (vérifié à la construction et à chaque changement de l'exemplaire gardé) ; juste avant l'action : taille et mtime inchangés, puis comparaison octet par octet (fichiers) ou BLAKE3 recalculé des deux arborescences (dossiers : un fichier sans copie identique, p. ex. ajouté depuis le scan, bloque le déplacement) ; le hub n'exécute rien sans `--allow-actions` ; la purge de la quarantaine est une étape séparée et irréversible.
- **F6.7 Construction exacte** : dossiers jumeaux d'abord (du plus gros au plus petit), puis fichiers en double en ignorant ce qui est déjà retiré ; l'espace annoncé est exact (plus de double comptage). Règles du gardé : chemins préférés, chemins à éviter, gardés situés dans un dossier jumeau conservé, noms « copie / (1) », puis plus ancien / plus récent / chemin le plus court.
- **F6.8** Après exécution ou annulation, les dossiers touchés sont rescannés (incrémental) puis empreintes et analyse sont mises à jour.
- **F6.5 Journal** persistant de chaque opération et commande `undo` (rejoue le journal à l'envers pour la quarantaine et les liens).
- **F6.6** Les actions sont exécutées **par l'agent propriétaire des fichiers** (pas de transfert réseau).

### F7 — Interface web

Servie par le hub, front compilé et embarqué dans le binaire. Mise à jour en direct (SSE).

**Refonte (décembre 2026, en cours par lots).** L'interface s'organise autour d'une question, « que puis-je libérer, sans risque ? », en quatre espaces plus les réglages : **Accueil** (le récupérable et quoi faire), **Trier** (file de décisions au clavier), **Explorer** (liste à la Baobab), **Panier** (seul endroit où l'on agit ; quarantaine 30 jours par défaut, réglable), **Réglages** (sources, machines, système, puis règles). Lots : 1 socle (menu, palette Ctrl K, chiffre récupérable unique, aucune page n'attend un calcul) · 2 panier et historique · 3 recommandations, réglages hérités Global › Machine › Disque › Dossier, rôles de dossiers (synchro, sauvegarde, référence, important, transit, archive) et alertes · 4 Trier · 5 photos, Explorer, Réglages › Sources. Depuis la fin du lot 5, les anciennes pages (dossiers jumeaux, fichiers en double, photos semblables, carte, liste des plans) et le menu « Vues avancées » sont retirés : Trier, Explorer et le Panier les remplacent ; restent hors menus, accessibles par la palette et par des liens, la recherche par nom, les dossiers vides (lien depuis Explorer), la comparaison de deux dossiers et le détail d'un plan de l'historique. Les empreintes des photos se lancent depuis Trier › Photos ; la file de photos se met à jour dès qu'elles changent.

**Une machine qui a beaucoup à lire (0.1.47).** Après une synchronisation, tailles et doublons n'étaient calculés qu'une fois tous les candidats lus par l'autre machine (des heures pour un NAS de plusieurs To) : l'arborescence des tailles restait incomplète, et les parcours locaux attendaient. `twins::compare` compte d'abord les dossiers quand au moins 1 000 n'ont pas de taille ; l'autre machine lit ensuite par tours de 5 minutes (`HashOptions::remote_for`, 500 fichiers ou 2 Go par demande), l'analyse passe et l'index est rendu aux autres travaux entre deux tours. La page Appareils dit combien de fichiers restent à lire.

**Disques de macOS et de Windows (0.1.46).** `volume.rs` y lit enfin la liste des disques montés. *macOS* : `getfsstat`, UUID du volume par `getattrlist` ; le disque système garde le nom `path:/` (ses autres montages, sous `/System/Volumes`, sont vus depuis `/`) ; les disques et partages de `/Volumes` sont des volumes à part, reconnus hors ligne, et un parcours de `/` n'y entre plus. *Windows* : numéro de série du volume au lieu de la lettre, nom et taille ; deux disques copiés de même numéro gardent leur lettre ; un partage réseau reste nommé par son chemin et n'est pas listé (interroger un serveur absent est long). *Index plus anciens* (`adopt.rs`) : au premier parcours d'un disque, son volume est renommé (Windows), ou ce qu'on savait de lui sous `/` lui est transmis par `moves.rs` (macOS : empreintes, rôles, étiquettes ; 2 millions d'éléments au plus). `sync::apply_volumes` suit le changement de nom chez les autres machines.

**Finitions (0.1.45).** *HEIC sans outil* : décodeur en Rust pur (`heifer`, sans `unsafe` ni dépendance C), donc aussi sur le NAS ; un outil installé ne sert plus que de secours. *Renommages sous Windows* (`winid.rs`) : numéro de fichier NTFS et numéro du disque lus avec la liste du dossier, sans ouvrir les fichiers ; un index plus ancien les reçoit au passage sans rien relire ; les liens physiques y sont aussi reconnus. *Résumé de la semaine* (`usage::week`, `GET/PUT /api/weekly`) : sur l'accueil, l'évolution depuis sept jours (disques déjà suivis seulement) et la place libérée ; en option (page *Système*), une notification par semaine sur le bureau de la machine (`notify-send`, `osascript`), à partir de 100 Mio récupérables ; depuis la 0.1.50, aussi sous Windows (PowerShell 5.1 du système) et sur un NAS QNAP (journal système de QTS, `log_tool`). *Corbeille d'un autre disque* : essayée par la CI sur Btrfs, XFS, APFS et exFAT, restauration comprise ; `.Trashes` (macOS) n'est plus indexé.

**Suppressions sur un endroit sans Gemello (0.1.50).** *Autorisation* source par source, page *Machines* (`PUT /api/sources/{id}`, réglage `writable_sources`) ; l'autoriser essaie d'abord un déplacement, et retire à son dossier le rôle d'archive donné à l'ajout. Jamais sur S3, qui ne sait pas renommer. *Déroulement* (`sources/act.rs`) : le fichier et sa copie gardée sont relus en entier et comparés, puis il est renommé dans `.gemello-quarantine/<plan>/` de la source, donc annulable ; la suppression définitive relit encore les deux. Un même fichier peut être vu par deux chemins (agent et SFTP, dossier publié deux fois) : après le déplacement, la copie gardée doit encore se lire, sinon tout est remis en place. Une copie d'ici peut être supprimée quand l'original gardé est sur une source, même en lecture seule. *MD5 de S3* : un `ETag` qui en est un (envoi en une fois) est comparé au MD5 des fichiers de même taille de cette machine ; si c'est le même, rien n'est lu sur S3. *Certificat auto-signé* : `POST /api/sources` répond 409 avec son empreinte SHA-256 sans avoir envoyé le mot de passe ; une fois acceptée, seul ce certificat l'est (`sources/tls.rs`). *Digest* (RFC 7616, MD5 et SHA-256) pour WebDAV (`sources/login.rs`).

**Endroits sans Gemello (0.1.44).** `gemello-agent/src/sources/`, page *Machines* : un serveur en SFTP, un disque en ligne en WebDAV, un espace S3. Le hub le liste et le lit lui-même ; dans l'index, c'est une machine dont l'identifiant commence par `source-`, avec un seul volume. *SFTP* : protocole v3 par la commande `ssh` du système (clés, `known_hosts` et réglages de l'utilisateur ; mot de passe donné par `SSH_ASKPASS`, clé d'hôte changée refusée), requêtes en parallèle sur une connexion. *WebDAV* : `PROPFIND` dossier par dossier, authentification *Basic*. *S3* : `ListObjectsV2`, signature V4, adresse `https://service/espace/préfixe`. Liste refaite toutes les 6 h ou à la demande ; un dossier illisible garde ce qu'on en savait. Empreintes (`sources::digest`) hors du verrou des gros travaux : d'abord les deux bouts des fichiers dont la taille existe ailleurs, puis en entier ceux dont les bouts correspondent, par tranches de 10 min suivies d'une comparaison. **Lecture seule**, à trois niveaux : `Roles` et `Protection` écartent ces copies de toute suppression, et `RemoteActor` refuse toute action. Le dossier reçoit le rôle *archive*, modifiable. Identifiants dans `sources.json`, à côté de l'index, lisible par son seul propriétaire, jamais renvoyés par l'API. Aperçus et vignettes : fichier rapatrié (64 Mio au plus). Pas de photos ni de vidéos semblables, pas de métadonnées : il faudrait tout télécharger. Essayé contre OpenSSH et rclone (SFTP, WebDAV, S3).

**Données partagées (0.1.43).** `extents.rs`, `entries.place` (schéma v22) : l'endroit du disque où sont les données d'un fichier. Deux fichiers d'un volume au même endroit (clones de `cp --reflink` ou du Finder, sous-volumes, fichiers dédupliqués) comptent pour une seule copie, comme des liens physiques : groupes de doublons, taille des dossiers, place rendue. Linux (Btrfs, XFS, bcachefs, OCFS2) : empreinte de la liste des extents (`FIEMAP`), si tous sont partagés ; macOS : numéro de clone d'APFS. Lu après l'analyse, pour les seuls doublons (4 Kio au moins, les plus gros d'abord, 2 min au plus), par la machine qui a le disque, puis envoyé aux autres (`Entry.place`) ; relu chaque semaine, car la déduplication et la défragmentation ne laissent pas de trace. Un clone inconnu de l'index (instantané) n'est pas déduit : la place revient quand l'instantané expire. Limites : partage partiel ignoré ; ZFS et Windows (ReFS) ne disent rien. Essayé sur de vrais Btrfs et XFS, aussi dans la CI.

**Autres versions (0.1.42).** `alike.rs`, onglet *Autres versions* de Ménage : la même vidéo, le même son ou le même document dans une autre qualité, un autre format, une version antérieure. Une *signature* par fichier (`meta.sign`, schéma v21), faite en arrière-plan par la machine qui a le fichier (10 s à la fois, après son empreinte ; les copies la partagent), envoyée aux autres avec les métadonnées (`Media.sign`). *Vidéo* : empreintes perceptuelles de 10 images réparties sur la durée (ffmpeg) ; durées à 0,5 % près (2 s au plus), 80 % des images à 10 bits près, 4 pour un plan fixe (deux prises d'un même décor s'écartent de 8 à 16 bits, un réencodage de 0 à 4). *Son* : 32 bits toutes les 93 ms sur 40 s, sens des écarts d'énergie entre bandes de 300 à 2 000 Hz (Haitsma et Kalker) ; moins de 30 % de bits différents, à 3 s de décalage au plus ; candidats par mots communs. *Document* (PDF par `pdftotext`, docx, odt, pptx, odp, epub ; ni texte brut ni tableur) : MinHash de 96 valeurs sur les suites de 3 mots ; moitié en commun si le nom est le même aux marques de version près (« v2 », « (1) », « copie de »), sinon texte et nombres identiques (deux factures se ressemblent). Chaque groupe s'organise autour du meilleur (définition, sans perte, débit ; date pour un document) ; retrait par le panier (`Addition::Versions`), « pas un doublon » par contenu (`alike:`). 70 000 sons comparés en 0,6 s ; signature : 0,15 s par son ou document, 1,5 s par vidéo.

**Dossiers presque identiques (0.1.41).** `near.rs`, onglet *Presque identiques* de Ménage. Pas de MinHash : pour chaque dossier dont au moins la moitié est en double, de haut en bas, on pèse exactement ce que chaque dossier extérieur contient de lui (empreintes complètes ; un contenu présent à plus de 200 endroits ne compte que pour les 200 premiers). *Semblables* : au moins 60 % des fichiers et des octets du plus gros des deux ; sinon *presque inclus* : au moins 80 % du premier dans le second. Les jumeaux exacts, les dossiers imbriqués, ceux dont le rôle prévoit des copies et les paires écartées (« pas un doublon », clé `near:` par contenu) n'y sont pas. *Compléter* (`POST /api/near/complete`, opération `merge`) : ce qui n'est que d'un côté est copié dans l'autre, à la même place, avec un numéro si le nom est pris, jamais par-dessus ; vérifié et annulable comme une copie. Le premier dossier, alors entièrement inclus, part par le panier. 5,8 millions d'éléments : 12 s, en arrière-plan, une fois par changement de l'index.

**Fiabilité (0.1.40).** *Déplacements* (`moves.rs`) : un nom disparu et un nom nouveau du même dossier, de même inode, taille et date, sont la même entrée renommée (identifiant, étiquettes, rôles, empreintes gardés) ; un dossier renommé est reparcouru en entier, sans relire ses fichiers. D'un dossier à l'autre, ce qui est connu (empreintes, `phashes`, `meta`, rôle et étiquettes des dossiers) est gardé 10 minutes en mémoire (100 000 éléments au plus) et repris par le nouveau venu, dans les deux ordres possibles, y compris entre deux parcours successifs de la surveillance. Sans inode (Windows) : relu, comme avant. *Liens physiques* : la taille d'un dossier compte chaque inode une fois (`shared_bytes`), et l'on sait ce que sa suppression libère vraiment (`held_bytes` : données aussi liées d'ailleurs) ; un plan retire tous les liens d'une copie en trop, et ne compte sa place que si aucun lien ne reste. *HEIC* : essayé avec de vrais fichiers (iPhone, Sony `.hif`) ; un fichier à plusieurs images donne la première. Le paquet Debian recommande `libheif-examples`.

**Confort (0.1.39).**
- *Renommage par lot* (`rename.rs`) : un modèle (`{name}`, `{n}`, `{n:3}`, `{date}`, `{time}`, `{camera}`, `{artist}`…), un remplacement dans le nom actuel, l'ordre et la casse ; l'aperçu ne change rien. L'extension ne change jamais ; les fichiers d'un dossier qui ne diffèrent que par elle (RAW, JPEG, annexe) gardent un nom commun. Un nom déjà pris, quelle que soit sa casse, devient `nom_2`. Une seule opération (`ops.items`, 5000 fichiers au plus), annulable d'un coup ; les échanges de noms passent par un nom provisoire.
- *Corbeille du système* (`trash.rs`, réglage `trash`, éteint par défaut) : spécification freedesktop.org sous Linux, `~/.Trash` sous macOS, toujours par un renommage sur le même disque ; sinon, quarantaine. Seulement pour les fichiers de cette machine et hors service root (NAS). Gemello ne la vide jamais, sait en remettre les fichiers en place, et ne l'indexe ni ne la surveille.
- *Export* : `/api/plans/{id}/export?format=csv|json`.
- *Place au fil du temps* (`usage.rs`, table `usage`, schéma v19) : une ligne par disque et par jour, notée toutes les heures.
- Une quarantaine expirée qui n'a pas pu être vidée est réessayée le lendemain (et non toutes les 10 s), sans bloquer les suivantes.

**Médiathèque complète (0.1.38, `library.rs`).** Filtres cumulables (0.1.56, `media::Criteria`, `library::Filter`) : poids, définition (pixels pour les photos, plus grand côté pour les vidéos), durée, format, disque, copies, date de prise de vue ; gardés dans l'adresse ; chaque liste compte ce que donnerait un autre choix. Une valeur inconnue ne correspond pas. Une rafale est montrée par la première de ses photos qui correspond. Les photos et vidéos des dossiers cachés, du système et d'applications n'y sont montrées que sur demande (0.1.55, `Filter::system`).
- **Chronologie en mémoire** : dates, appareils et lieux de toutes les photos (ou vidéos) lus une fois, puis chaque filtre (année, appareil, zone de carte), chaque compte et chaque page en est tiré. Relue après une analyse, ou au plus une fois par minute pendant la lecture des métadonnées. `GET /api/library/shots` remplace `/photos` et `/videos` ; la page suivante part de (date, entrée), donc rien n'est perdu entre deux photos de la même seconde. Images de moins de 0,5 mégapixel sans date de prise de vue : masquées par défaut.
- **Rafales** : au moins 3 photos du même dossier et du même appareil à 2 s d'écart au plus (un RAW et son JPEG comptent pour une). Une seule vignette ; en cliquant, on choisit celles à garder, les autres vont au panier.
- **Carte** : contours des pays embarqués (`web/static/world.json`, Natural Earth 1:50m, domaine public). Aucune tuile, aucun service extérieur : les lieux ne quittent pas la machine, sauf si l'on clique sur le lien OpenStreetMap. Photos regroupées par carré (`GET /api/library/places`), grille limitée à la zone affichée.
- **Morceaux en plusieurs qualités** (`GET /api/library/songs`) : même artiste et même titre (casse, accents et ponctuation ignorés), durée à 3 s près, contenus différents. Sans perte d'abord, puis débit.
- **`Addition::Versions`** : garder une photo d'une rafale ou une version d'un morceau. Refusé si les fichiers ne sont pas du même moment ou du même morceau ; mêmes protections que les photos semblables.
- **Gros dossiers au bon niveau** : mois, jours et parties numérotées remontent au dossier qui les contient, un jeu (Epic, Steam, Xbox, EA, Unreal) à son dossier principal.

**Gros dossiers, contenus supprimés en liste, requêtes sans fin (0.1.37).**
- **Gros dossiers** (`bigdirs.rs`, `GET /api/big/folders`, Ménage › Gros fichiers › Dossiers) : dossiers qui contiennent au moins 1 Gio (réglable) de fichiers de moins de 100 Mio. En descendant depuis chaque disque, un dossier est remplacé par ses gros sous-dossiers, sauf si l'essentiel est dispersé dedans ou s'il forme un tout (programme, projet). Jamais proposés : racine d'un disque, dossiers personnels, téléchargements, magasins de jeux (chaque jeu l'est). Étiquetés À garder ou Protégé (eux-mêmes, au-dessus ou dedans) : absents. 2,5 s pour 4,9 millions de fichiers, gardé jusqu'à l'analyse suivante.
- **Supprimer un dossier entier** : `Addition::Purge` sur un dossier. Refusé s'il contient, ou est dans, quelque chose de protégé ou de voulu (rôle), ou une copie que le panier garde. À l'exécution, le dossier doit contenir exactement les fichiers indexés (`Seal` : nombre, chemins, tailles, dates), sinon il reste. Ses contenus ne sont pas retenus comme « supprimés ». Un agent d'avant 0.1.37 refuse.
- **Déjà supprimés** : même liste à cocher (supprimer à nouveau, ou garder = oublier l'empreinte), suivie des contenus retenus ; `/deleted` y renvoie. La file de tri ne porte plus que dossiers, fichiers et photos.
- **Requêtes sans fin** : « sans sauvegarde » comparait chaque fichier à tous ceux de même taille, « contenus supprimés » lisait toutes les empreintes. Chaque visite de Ménage occupait des cœurs pour toujours et empêchait SQLite de recycler son journal (9 Go constatés). Désormais : fonction SQL `kinds_of(nom)` au lieu d'un `LIKE` par extension, contenus aux très nombreuses copies réglés une fois pour toutes, et `journal_size_limit` à 256 Mio. Sur 4,9 millions de fichiers : sans sauvegarde 10 s (puis gardé), contenus supprimés 3 ms, avancement des empreintes 13 s → 1 s.

**Analyse plus rapide (0.1.36, `twins.rs`).** Mesuré sur un index réel de 4,9 millions d'entrées (i7-8700K, base en cache), résultats identiques :
- analyse après un changement : 42 s → 11 s. La table des fichiers est lue deux fois dans son ordre (plus par les index, qui sautent partout), avec 8 octets gardés par fichier puis 24 par copie ; seules les lignes qui changent dans `dir_digests` et `dup_groups` sont écrites (avant : un million à chaque fois). L'empreinte stricte d'un dossier est devenue une somme, qui ne demande plus de trier ses fichiers : la première analyse après la mise à jour les réécrit toutes ;
- inclusions : 17 s → 6 s, structure des dossiers en mémoire ; calculées une fois pour tous les seuils de taille.

**Fichiers des autres machines (0.1.35).** Un fichier qui n'existe que sur une autre machine s'ouvre comme un fichier local : vidéos et sons (lecture par morceaux, on peut avancer), PDF, textes, documents, archives.
- `/api/file/{id}` lit le fichier ici, ou une copie identique, sinon chez l'agent (appel `Read` : la taille, puis les octets demandés ; une connexion par lecture, pour qu'une vidéo en pause ne bloque pas les autres). L'agent ne sert que les fichiers de son propre index ;
- `Peek` : texte d'un document, liste d'une archive, caractéristiques d'une vidéo, extraits sur la machine qui a le fichier (`gemello_core::peek`) ;
- image d'une vidéo ou pochette d'un morceau : faites par l'agent, si `ffmpeg` y est installé ;
- « Ce changement est voulu » sur un fichier abîmé est transmis à sa machine (`AcceptDamage`, avec l'empreinte vue : refusé si le fichier a encore changé). Machine éteinte : rien n'est accepté, l'erreur est affichée. Agent plus ancien : accepté ici seulement, comme avant.

**Décisions partagées (0.1.34, `decisions.rs`, schéma v18).** Étiquettes (nom, couleur, contenus, dossiers), rôles des dossiers, « pas un doublon » et contenus supprimés circulent entre machines associées :
- chaque machine tient un registre (`decisions`) : une clé qui a le même sens partout (empreinte, ou dossier = machine + disque + chemin), une valeur (vide : retiré) et une date. Pour chaque clé, la décision la plus récente l'emporte ; l'ordre d'arrivée ne compte pas et rien ne tourne en boucle ;
- les tables habituelles restent la référence ; elles sont comparées au registre pour trouver ce que l'utilisateur a changé (déclencheurs et compteur `choices` : rien n'est relu sans changement). Un dossier disparu, un disque ou une machine oubliés ne sont **pas** des décisions : l'étiquette reste au registre et revient avec le dossier ;
- appel `Decisions` de l'agent, toutes les 20 s, par la machine qui voit les fichiers de l'autre ; dans les deux sens, il faut donc que chacune voie l'autre. Une machine plus ancienne est ignorée ;
- les décisions sur les dossiers d'une machine tierce ne sont pas transmises. Photos semblables et dossiers au nom non UTF-8 ne sont pas partagés ;
- réglage « Mêmes étiquettes, rôles et décisions sur toutes les machines » (Réglages › Machines), activé par défaut.

**Fusion des deux refontes (0.1.33).** Ce qui suit décrit chaque page telle qu'elle a été introduite ; depuis la 0.1.33 :

- **Opérations** (`/operations`, bouton de l'en-tête avec le contenu du panier) est le seul endroit où l'on agit : le panier à valider, les opérations proposées par les règles, ce qui est en cours ou en attente, et un seul historique (`/operations/{id}` pour le détail d'une mise en quarantaine). Une seule file : le panier exécuté pendant une copie attend qu'elle finisse, puis passe avant l'opération suivante (`JobView.waiting`). Dès la confirmation il n'est plus modifiable, et les ajouts suivants vont dans un nouveau panier.
- **Ménage** a un onglet par sorte de tri : `/cleanup/{all|folders|files|photos|big|deleted|empty}` (l'ancienne page Trier, les gros dossiers dans `big`, et les dossiers vides).
- **Fichiers** a deux affichages, Liste et Tailles par dossier (`/files?view=sizes`, l'ancienne Arborescence).
- La comparaison de deux dossiers (`/compare`) reste une page à part, ouverte depuis Ménage et Fichiers. Les anciennes adresses (`/cart`, `/plans`, `/triage`, `/tree`, `/empty`, `/search`) redirigent.
- `npm run check` échoue si un message de l'interface n'est plus utilisé (177 ont été retirés).

- **Fichiers (lot A, page principale du menu)** : `/files?node=&sel=&filter=&sort=`. Barre latérale : emplacements (machines › disques, hors ligne grisés), favoris (dossiers étoilés, gardés dans le navigateur), étiquettes, outils (Ménage, tailles par dossier, recherche, dossiers vides, contenus supprimés). Liste d'un dossier (`GET /api/ls`) : dossiers d'abord, puis fichiers avec leur type (pastille d'après l'extension), taille, date, étiquettes et **copies** : « ×N » (orange) et les autres disques qui en ont une, « copie unique » (violet : le contenu n'existe nulle part ailleurs dans l'index), rien quand ce n'est pas encore connu (jamais comparé). Un fichier sans empreinte complète est unique quand aucun autre n'a sa taille, ou sa taille et son empreinte partielle. Filtre Tout · En double · Copie unique ; tri nom, taille, date ; « Afficher N de plus » par 200 ; au plus 50 000 fichiers lus par dossier. Clavier : ↑ ↓ sélection, Entrée ouvre un dossier, Retour arrière remonte. Panneau de détails (`GET /api/entry/{id}`) : aperçu, état (copie unique, N copies sur M disques, pas encore comparé ; part en double d'un dossier et « Où sont les doublons ? »), type, empreinte BLAKE3, disque, dernier changement vu par une analyse, toutes les copies avec leur chemin, étiquettes ; actions : afficher dans le gestionnaire de fichiers, « Garder celle-ci, retirer les autres » (au panier), supprimer toutes les copies (double confirmation), et pour un dossier : nettoyer ce qui existe ailleurs, rôle, réglages.
- **Recherche par critères (lot B)** : champ en tête de Fichiers (`/files?q=&in=`), partout ou dans le dossier ouvert ; `GET /api/find?q=&under=&sort=&limit=` (au plus 1 000, « les N premiers » au-delà), `GET /api/find/count` (nombre et taille). Les mots cherchent dans les noms (`-mot` : sans ce mot, `"deux mots"` ensemble) ; critères en français ou en anglais, avec ou sans accents : `type:` (vidéo, image, audio, archive, disque, doc, code ; plusieurs : `type:image,vidéo`), `taille>1G` (k, M, G, T, puissances de 1024 ; `<`, `<=`, `>`, `>=`), `modifié<2022` (année, mois `2022-06`, jour), `doublon:oui|non`, `copies:1` (aucune copie ailleurs d'après l'analyse), `sur:` (disque ou machine dont le nom contient le texte), `étiquette:` (le contenu ou un dossier au-dessus), `est:dossier|fichier`. Chaque critère est rendu tel que compris ; un critère inconnu ou une valeur non comprise est barré avec la raison et ne compte pas. Aide intégrée (bouton ?) avec des exemples cliquables. **Recherches enregistrées** (dossiers intelligents) dans la barre latérale, gardées par le hub (`GET/PUT /api/searches`, réglage `saved_searches`) ; tant qu'il n'y en a pas, quatre suggestions (photos et vidéos sans sauvegarde, vidéos > 1 Gio, doublons > 100 Mio, gros fichiers intouchés depuis 2020). Un résultat ouvre son dossier (« Ouvrir son dossier »). L'ancienne page /search renvoie ici.
- **Ménage (lot B, menu)** : `/cleanup` remplace Trier dans le menu (Trier reste la file de décisions, atteinte depuis les cartes). Cartes : fichiers en double (récupérable), sans sauvegarde (photos et vidéos en un seul exemplaire), dossiers jumeaux, gros fichiers (> 1 Gio), photos semblables, dossiers vides, revenus après suppression ; chacune donne son chiffre (« Rien à faire » sinon) et mène à la vue qui la traite.
- **Empreintes et intégrité (lot C)** : chaque fichier non vide reçoit son empreinte BLAKE3 en arrière-plan (pas seulement les doublons possibles), un lecteur à la fois, à vitesse limitée (40 Mio/s par défaut), seulement quand rien d'autre ne travaille l'index (analyse, synchronisation, actions) ; puis il est relu tous les N jours (180 par défaut ; 30, 90, 365 ou jamais). Un fichier dont la taille et la date n'ont pas bougé mais dont le contenu a changé est **abîmé** (table `integrity`) : page `/integrity` (progression, réglages, liste des fichiers abîmés avec leurs copies intactes, « Ce changement est voulu » qui adopte le nouveau contenu), carte dans Ménage, état rouge dans le panneau de détails, critère `est:abîmé`. Un fichier modifié depuis l'analyse est laissé à l'analyse ; un fichier illisible est réessayé une semaine plus tard. Colonne `entries.checked` (dernière lecture complète). Les agents font de même pour leurs disques et transmettent les empreintes à la synchronisation (les fichiers abîmés d'un agent ne remontent pas encore au hub). API : `GET/PUT /api/background`, `GET /api/damaged`, `POST /api/damaged/{id}/accept`. Schéma v15.
- **Mémoire des contenus (lot C)** : table `gone`, remplie par déclencheurs SQLite, quand un fichier qui a une empreinte disparaît ou que son contenu est remplacé (empreinte, disque, dossier, nom, date). Le panneau de détails a un **historique** : relu intact, trouvé abîmé, contenus précédents de ce fichier, autres endroits où ce contenu a été, suppression via Gemello.
- **Sans sauvegarde (lot C)** : critère `sauvegarde:non` / `backup:no` = aucune copie sur un autre disque (prudent : un fichier de même taille ailleurs, sans empreinte encore, compte comme copie possible) ; `backup:yes` l'inverse. La carte Ménage et la suggestion utilisent `type:image,video backup:no`.
- **Je l'ai déjà ? (lot C)** : page `/have` ; on dépose des fichiers ou des dossiers (ou on les choisit) : le navigateur calcule l'empreinte BLAKE3 (hash-wasm), rien n'est envoyé ; seules les tailles jamais vues évitent le calcul. `POST /api/have [{size, hash?}]` (5 000 au plus) répond : déjà là (avec les copies), supprimé via Gemello (date), déjà eu (où, jusqu'à quand), incertain (des fichiers de même taille sans empreinte), nouveau, vide. Filtre par réponse.
- **Opérations sur les fichiers (lot D)** : renommer, nouveau dossier, déplacer, copier — depuis le panneau de détails (Ranger) et la barre d'outils de Fichiers (Nouveau dossier), avec un sélecteur de dossier sur tous les disques de toutes les machines. Les opérations vont dans une file (table `ops`), exécutées **une à la fois** par le hub en arrière-plan, et seulement si la modification des fichiers est autorisée. Règles : on n'écrase jamais rien ; une copie s'écrit dans un fichier temporaire `.nom.gemello-part`, son BLAKE3 est comparé à celui lu à la source (et la source ne doit pas avoir changé pendant la copie), puis elle prend son nom et la date d'origine ; un déplacement sur le même disque est un simple renommage (l'index suit, empreintes comprises), sinon une copie vérifiée suivie de la suppression de la source. Entre machines, les blocs passent par le hub (`Stat/List/Read/Write/Finish/Remove/Rename/Mkdir` via `Act`) : les agents doivent être en 0.1.25 ou plus. Page `/operations` : en cours (progression, annuler), proposées (faire, refuser, tout faire), historique (annuler une opération terminée : renommer ou déplacer en sens inverse, supprimer ce qu'une copie a créé). L'index est mis à jour directement, sans nouvelle analyse. API : `GET/POST /api/ops`, `POST /api/ops/decide`, `POST /api/ops/{id}/cancel`, `POST /api/ops/{id}/undo`.
- **Règles (lot D)** : page `/automations` ; une règle = un dossier surveillé (ou tous les disques), des critères de recherche (compteur en direct), une action (déplacer ou copier vers un dossier, tels quels, par année ou par année/mois selon la date du fichier ; ou étiqueter), et un mode : **proposer** (par défaut, à valider dans Opérations) ou automatique. Le hub les passe toutes les 5 minutes (et aussitôt une règle enregistrée), au plus 1 000 éléments par passage ; chaque élément n'est traité qu'une fois par règle (table `rule_seen`), et ce qui est déjà dans la destination est ignoré. Exemples : ranger les photos par mois, sauvegarder les photos et vidéos sans copie, étiqueter les fichiers de plus de 1 Gio. API : `GET/POST /api/rules`, `DELETE /api/rules/{id}`, `POST /api/rules/{id}/run`. Schéma v16 (`rules`, `ops`, `rule_seen`).
- **Options du hub** : réglage global `hub` = `{actions, watch}`, page Système › Fonctionnement : « Autoriser la modification des fichiers » (désactivé par défaut ; plans, purge de la quarantaine, opérations ; pris en compte tout de suite) et « Surveiller les dossiers » (activé par défaut ; au prochain démarrage). `GET/PUT /api/options`. Les anciens flags `--allow-actions` et `--no-watch` de `serve`/`daemon` ne servent plus qu'à remplir ce réglage la première fois (migration des installations existantes, QPKG compris), puis sont ignorés. Les agents gardent `--allow-actions` (réglé sur la machine de l'agent : le hub ne peut pas s'autoriser lui-même à modifier les fichiers d'une autre machine) ; la page Machines affiche « peut modifier les fichiers » ou « lecture seule » pour chaque agent (`NodeInfo.actions_allowed`).
- **Mises à jour en réglage** : réglage global `updates` = `{policy: notify|auto|off, check_minutes}`, modifiable dans la carte Mises à jour de la page Système (toutes les heures, 6 h ou 24 h). Le superviseur le lit dans l'index toutes les 30 s (connexion en lecture seule, sans migration) ou aussitôt sur la requête `settings` ; tant qu'il n'existe pas, les flags `--auto-update`/`--no-update`/`--check-minutes` s'appliquent.
- **Métadonnées et médiathèque (lot E)** : le travail d'arrière-plan lit aussi l'en-tête des photos (EXIF via `kamadak-exif` : date de prise de vue, appareil, dimensions tenant compte de l'orientation, GPS ; JPEG, TIFF, RAW, HEIF, PNG, WebP), des morceaux (`lofty` : artiste, album, titre, piste, année, durée ; sans ffmpeg) et des vidéos (ffprobe s'il est installé : durée, dimensions, date de création, lieu ISO 6709, appareil). Table `meta` (une ligne par fichier, `kind` 0 pour les autres fichiers, relue quand la date du fichier change) ; schéma v17. Les agents (0.1.26 et plus) lisent aussi leurs fichiers : les métadonnées des photos, morceaux et vidéos (pas les lignes `kind = 0`) et les fichiers abîmés voyagent avec l'entrée lors de la synchronisation (champs `media` et `damage` de `Entry` ; des déclencheurs sur `meta` et `integrity` font repartir l'entrée ; ce qui avait été lu par un agent 0.1.25 est renvoyé une fois). Le hub ne relit jamais lui-même les fichiers distants. Un fichier abîmé distant accepté depuis le hub n'est corrigé que dans l'index du hub. Critères de recherche : `pris:2023-07` / `taken:`, `appareil:` / `camera:`, `artiste:` / `artist:`, `album:`, `durée>10min` / `duration` (`5min`, `1h30`, `90s`, `2:30`), `lieu:oui` / `place:`. Page **Médiathèque** (`/library`, menu principal) : Photos et Vidéos (grille par mois de prise de vue, la date du fichier à défaut, badge ×N des doublons, durée), Musique (artistes sans tenir compte de la casse › albums › morceaux) ; le panneau de détails a une section Contenu (prise de vue, appareil, dimensions, durée, artiste, album, lieu avec lien OpenStreetMap). API : `GET /api/library`, `/api/library/photos|videos?before=&limit=`, `/api/library/artists`, `/api/library/albums?artist=`, `/api/library/tracks?artist=&album=`.
- **Accueil du catalogue (lot E)** : « Vos fichiers » — quatre tuiles (fichiers, médiathèque, empreintes, doublons récupérables), une liste « À regarder » qui n'affiche que ce qui demande une action (fichiers abîmés, photos et vidéos sans sauvegarde, opérations proposées par les règles, disques hors ligne ; sinon « Rien ne demande votre attention »), puis les doublons (répartition par type, points de départ, recommandations) et les disques. La page de réglages des rôles de dossiers s'appelle désormais « Rôles des dossiers », pour ne plus se confondre avec les Règles automatiques.
- **Accueil (lot 1)** : un seul chiffre, le récupérable = Σ taille × (exemplaires physiques − 1) sur les groupes de fichiers identiques (les liens physiques comptent une fois), réparti par type de fichier (extension) et par classe de taille ; la place occupée par tous les exemplaires est donnée en explication ; disques avec la part de leur contenu qui existe aussi ailleurs.
- **Palette** (Ctrl K / ⌘K) : pages, actions (réanalyser), recherche de fichiers et dossiers.
- **Panier (lot 2)** : « Ajouter au panier » sur chaque groupe (fichiers identiques, dossiers jumeaux, dossier inclus dans un autre) ; le panier est un plan brouillon (`plans.cart = 1`) complété groupe par groupe avec les mêmes garde-fous que F6.4 : la copie gardée est choisie par les règles de conservation globales (réglage `keep_rules`), jamais dans un dossier que le panier retire ; un dossier retiré absorbe les fichiers déjà au panier qu'il contient ; un groupe dont toutes les copies sont déjà prises est refusé avec sa raison. La page montre le gain, la répartition par disque, les vérifications (copies sur un disque injoignable, ignorées ; copies gardées sur un disque amovible) et un bouton qui dit ce qu'il fait (« Mettre 12 Gio en quarantaine »). Une fois exécuté, le panier passe dans l'**historique** (remettre en place, vider la quarantaine) et le suivant repart de zéro.
- **Rôles de dossiers (lot 3)** : un dossier (et tout ce qu'il contient ; le rôle le plus profond l'emporte) peut être *synchro* de / *sauvegarde* de un autre dossier, *référence*, *important*, *transit* ou *archive*. Synchro, sauvegarde et archive : copies voulues, jamais proposées au retrait et sorties du récupérable (affiché à part : « copies voulues ») ; référence : jamais retirée, gardée en premier ; transit : retiré en premier. Un plan ou le panier ne retire jamais un dossier protégé ni un dossier qui en contient un.
- **Dossiers jumeaux et liens physiques** : l'analyse retient, par dossier, les octets de ses fichiers ayant d'autres liens physiques (`dir_digests.linked_bytes`) ; le récupérable d'un groupe vaut Σ(octets non liés de chaque copie) + max(octets liés) − taille, de sorte que des instantanés liés entre eux (timeshift) comptent pour une seule copie.
- **Raison de la copie gardée** : chaque copie gardée enregistre le premier critère qui l'a départagée de la suivante (référence, autres en transit, dossier préféré, autres à éviter, dans un dossier gardé, nom de copie, plus ancienne/récente, chemin le plus court, contenant, choisie à la main) ; le panier l'affiche.
- **Alertes** : synchro dont un fichier n'existe que d'un côté depuis plus de 24 h, ou diffère entre les deux côtés ; fichiers de l'original absents de la sauvegarde (avec la date du dernier changement de celle-ci) ; fichiers d'un dossier important en un seul exemplaire, ou copiés seulement sur la même machine ; fichiers seuls dans un dossier de transit depuis plus de 30 jours ; archive détenant la seule copie.
- **Suggestions de rôles** : marqueurs de synchro (`.stfolder` Syncthing, `.sync` Resilio, `.owncloudsync.log` Nextcloud/ownCloud, `.dropbox`, `.qsync` QNAP) et noms parlants (Backup, Sauvegarde, Downloads, Téléchargements, Desktop, Bureau avec majuscule ; DCIM sur disque amovible), hors dossiers cachés, système ou d'application ; seule la plus haute d'une arborescence ; l'autre côté proposé quand un dossier de même contenu existe ailleurs ; « pas cette fois » mémorisé.
- **Recommandations (accueil)** : lots ajoutables au panier en un clic, par gain : dossiers identiques regroupés par disques concernés, fichiers copiés de 1 Gio ou plus, fichiers nommés comme des copies (avec un original), copies dans les dossiers de transit ; ce qui est déjà au panier en sort ; jamais de dossiers cachés, système ou d'application (ni dans les groupes proposés, ni parmi les copies retirées par un ajout en lot).
- **Règles de conservation** (Réglages › Règles) : ordre affiché — référence / transit, dossiers préférés, dossiers à éviter, noms de copies, puis plus ancienne, plus récente ou chemin le plus court ; réglage global `keep_rules` utilisé par le panier.
- **Trier (file de décisions)** : un groupe à la fois, le plus gros gain d'abord, dossiers jumeaux puis fichiers identiques ; chaque groupe arrive avec ce que ferait le panier (copie gardée et sa raison, copies retirées, copies laissées en place), calculé à blanc ; les fichiers couverts par un dossier déjà décidé (ou proposé plus haut dans la file) n'y figurent pas. Touches : Entrée accepte (ajout au panier), 1 à 9 gardent une autre copie (raison « choisie par vous »), S remet à plus tard (pour la session), I « pas un doublon », Z annule la dernière décision. « Pas un doublon » est mémorisé par contenu (table `dismissed`, `files:<empreinte>` ou `folders:<empreinte de contenu>`) : le groupe sort de la file, des recommandations et du récupérable (ses copies comptent comme voulues). Par défaut, les groupes dont toutes les copies sont dans des dossiers d'applications ou cachés sont écartés (filtre activable).
- **Réglages › Sources** (remplace la page Dossiers) : tous les disques indexés, groupés par machine (cet ordinateur d'abord, puis les agents), avec un nom lisible, l'état en ligne ou hors ligne (et quand il a été vu), le nombre de fichiers, la taille et la part en double, et des liens vers Explorer et les réglages du disque ; puis l'ajout d'un disque ou d'un dossier de cet ordinateur, les dossiers suivis, les exclusions et les suggestions d'exclusion.
- **Comparer deux dossiers (vue à la Meld)** : les deux arborescences côte à côte dans une seule grille (défilement commun), dossiers repliables, ceux qui contiennent des différences ouverts d'abord ; ce qui n'existe que d'un côté en vert et barré en face, modifié en bleu (la date la plus récente en évidence), déplacé ou renommé en violet (avec l'autre chemin), « même taille, contenu non vérifié » quand aucun des deux n'a été haché et que leurs empreintes partielles ne diffèrent pas ; « différences seulement », tout déplier ou replier, barre de repères cliquable, N et P (ou Alt+↓ et Alt+↑) pour aller d'une différence à l'autre. Si les deux dossiers ont le même contenu, deux boutons mettent l'un ou l'autre au panier. Accès : Explorer (« comparer avec son jumeau ») et Trier (dossiers, « comparer côte à côte » avec la copie choisie ou la première retirée). `/api/compare?a=&b=&limit=` (jusqu'à 200 000 lignes, les différences d'abord), chaque ligne avec taille et date des deux côtés.
  - **Miniatures et aperçu** : une case « Miniatures » affiche une vignette devant chaque image (RAW et HEIF compris, par `/api/thumb`). Un clic sur un fichier ouvre en bas de l'écran l'aperçu des deux côtés (l'autre chemin pour un fichier déplacé, « absent de ce côté » sinon) : image, vignette agrandie pour RAW, HEIF et TIFF, lecteur vidéo et audio, PDF, début d'un texte (64 Kio) ; ← → d'un fichier à l'autre, Échap pour fermer. Sur un agent, seules les images ont un aperçu (par la vignette que fait l'agent). `/api/file/{id}` sert le contenu d'un fichier local indexé par morceaux (en-tête `Range`, 206), avec un type limité aux images, vidéos, sons et PDF ; tout le reste (HTML, scripts…) part en `text/plain`, avec `nosniff` et une CSP `sandbox`.
- **Étiquettes** (Réglages › Étiquettes, et depuis Trier, Explorer — menu ⋯ d'un dossier — et la recherche) : une étiquette posée sur un fichier porte sur son **contenu** (empreinte BLAKE3 complète, calculée sur le moment pour un fichier de taille unique, par l'agent s'il est sur une autre machine) : elle vaut pour toutes ses copies, sur tous les disques, et pour les copies trouvées plus tard. Posée sur un dossier, elle vaut pour tout ce qu'il contient (affichée en pointillés, « par un dossier au-dessus »). Tables `tags`, `content_tags(full_h, tag_id, size)`, `dir_tags(entry_id, tag_id)` (schéma v13). Deux étiquettes intégrées :
  - **Protégé** : un contenu protégé n'est jamais perdu (au moins une copie reste : les photos semblables protégées ne sont pas retirées, et l'exécution refuse de retirer une copie dont le contenu est protégé si la copie gardée n'est pas identique) ; un dossier protégé se comporte comme un dossier de référence : rien dedans n'est retiré, ses copies sont gardées en priorité. L'exécution d'un panier vérifie de nouveau les étiquettes posées depuis ;
  - **À garder** : voulu ; écarté des propositions de gros fichiers ;
  - les étiquettes de l'utilisateur ont un nom et une couleur ; la page Étiquettes liste ce qui les porte (dossiers, fichiers avec leur nombre de copies) et permet de les retirer, renommer, recolorer, supprimer.
- **Supprimer toutes les copies** (Trier › Fichiers, bouton « Tout supprimer » ou touche Suppr) : double confirmation — une fenêtre liste toutes les copies et la place libérée, puis une case « Je comprends qu'il ne restera aucune copie » doit être cochée avant que le bouton fonctionne. Au panier, l'élément `{kind: 'purge', entry}` met en quarantaine toutes les copies du contenu (le fichier seul s'il n'a pas d'empreinte), sans copie gardée (groupe de type `purge`) ; refusé pour un contenu protégé (raison `protected`) ; les copies hors d'atteinte, déjà au panier, ou dans un dossier protégé (étiquette, rôle) ou voulu (synchro, sauvegarde, archive) restent. Le panier l'annonce (« N fichiers perdent toutes leurs copies »). À l'exécution et au vidage de la quarantaine, ces éléments sont seulement vérifiés inchangés (`Keeper::Present(None)`, compris par les agents existants) ; la protection est revérifiée. Annulable comme le reste tant que la quarantaine n'est pas vidée.
- **Mémoire des contenus supprimés** (schéma v14, table `deleted`) : quand toutes les copies d'un fichier sont supprimées (élément `purge` exécuté), son empreinte, sa taille et son nom sont retenus (l'empreinte est calculée à ce moment si le fichier n'en avait pas). L'entonnoir de hachage calcule ensuite l'empreinte de tout fichier d'une taille retenue (ou d'une taille de contenu étiqueté), même seul de sa taille ; une copie retrouvée apparaît dans Trier › Déjà supprimés (« Supprimer à nouveau » : toutes les copies, au panier ; « Garder cette fois » : écarté) et dans Réglages › Contenus supprimés (`GET /api/deleted`, « Oublier » : `DELETE /api/deleted/{hash}`). Annuler le plan oublie ce qu'il avait supprimé. Limite : un fichier distant sans empreinte n'est pas retenu.
- **Gros fichiers** (Trier › Gros fichiers, `GET /api/big`) : une **liste** et non une file : une ligne par contenu (ses copies regroupées, badge « ×N »), triée par taille (ou par ancienneté), avec le type (d'après l'extension), le dossier, la place occupée (barre proportionnelle) et la date de modification ; un clic déplie les copies et l'aperçu. Filtres en listes déroulantes : taille (≥ 100 Mio, 1, 4 ou 10 Gio), type (`file_kind` : vidéo, archive, image disque, son, autre), ancienneté (`older_days` : intouché depuis 1 ou 3 ans), ordre. Rien n'est coché d'office ; une barre fixe en bas donne le nombre et la taille cochés et agit sur la sélection : « Supprimer toutes les copies… » (double confirmation, un élément `purge` par contenu) ou « Garder » (étiquette À garder sur le contenu), annulables. Omis : les contenus étiquetés À garder ou Protégé (sur le contenu ou un dossier au-dessus) et, sauf demande, ceux dont toutes les copies sont dans des applications ou des dossiers cachés (dont `WindowsApps`, `XboxGames`, `MSIXVC`) — affichés alors avec l'avertissement « le supprimer peut casser l'application ». Les contenus déjà au panier restent visibles (« Au panier · retirer »).
- **Afficher dans le gestionnaire de fichiers** : à côté de chaque chemin (au survol) et dans le menu « ⋯ » d'un dossier de l'arborescence. Le hub ouvre le dossier dans le gestionnaire de fichiers de sa machine, l'élément sélectionné (`POST /api/reveal`) : interface freedesktop `FileManager1` (Fichiers, Dolphin, Nemo…) puis `xdg-open` du dossier sous Linux, `open -R` sous macOS, `explorer /select,` sous Windows. Un fichier n'est jamais ouvert lui-même. Seulement quand le hub écoute sur loopback (le navigateur est alors sur cette machine, `reveal` dans `/api/config`) ; sinon, ou pour un chemin absent ici (autre machine, NAS, disque débranché), le bouton copie le chemin.
- **Aperçu de tous les fichiers** (Comparer, et Trier › Fichiers sous les boutons, Espace pour masquer ou afficher, mémorisé) :
  - vidéos : lecteur avec en affiche une image tirée par ffmpeg (à 3 s, sinon au début) ; si le navigateur ne lit pas le format (MJPEG des vieux appareils, AVI…), cette image à la place ; durée, conteneur et flux (codec, définition, images par seconde, canaux) par ffprobe ;
  - sons : pochette (ffmpeg), lecteur et mêmes informations ;
  - documents Office et OpenDocument, EPUB : leur texte, sans mise en page (`/api/peek/{id}` lit les parties XML de l'archive) ; archives zip (et jar, apk, cbz…) : liste des fichiers avec leur taille ;
  - tout autre fichier : son début est lu ; texte (UTF-8, UTF-16 par sa marque, sinon Windows-1252) affiché, zip reconnu à sa signature, sinon les 512 premiers octets en hexadécimal ;
  - les copies étant identiques, un fichier injoignable (disque débranché) est montré par une autre copie joignable du même contenu ; vignettes et contenu suivent la même règle ;
  - ffmpeg et ffprobe sont facultatifs : sans eux, pas d'image de vidéo ni d'informations, le reste fonctionne.
    `tools.rs` cherche le premier ffmpeg **complet** (décodeurs h264, mpeg4 et aac, encodeur mjpeg) : `PATH`, puis Homebrew, `/opt/bin`, `/opt/ffmpeg`, applications QNAP (`/share/*/.qpkg/*`), puis le petit ffmpeg embarqué (Linux, 0.1.53), et à défaut celui de QTS, livré sans les formats vidéo courants (niveau `limited`). Hors du `PATH`, seul un programme que personne d'autre que l'administrateur ne peut modifier est lancé. Tant qu'il n'est pas complet, il est recherché toutes les 10 min ; quand il s'améliore, vidéos et sons restés sans réponse sont relus (`media::read_again`). Sans ffprobe, durée et taille viennent de `ffmpeg -i`.
  - **Vieux processeurs** (0.1.54) : rien ne doit demander AVX2 (Celeron des NAS). Les programmes x86_64 Linux sont compilés sous Ubuntu 24.04, car le compilateur et le musl d'Ubuntu 26.04 visent `x86-64-v3` ; `deploy/old-cpu.sh` lance avant toute publication Gemello en root dans une VM entièrement émulée (Westmere), à côté d'un ffmpeg bridé : l'embarqué doit prendre le relais.
  - **ffmpeg embarqué** (`carried.rs`, `deploy/ffmpeg/build.sh`, LGPL 2.1, 7,5 Mo) : décodeurs et conteneurs courants, sortie MJPEG, gris ou son brut ; ni AV1, ni PNG (pochettes), ni réseau, ni fichiers (protocoles `fd` et `pipe` seulement). Il tourne depuis la mémoire (`memfd`, `execveat`, ou `/proc/self/fd` si le noyau le refuse) avec le fichier déjà ouvert, sans environnement, sans les droits d'administrateur (uid 65534, `no_new_privs`), mémoire, temps et écriture limités. Fourni à la compilation par `GEMELLO_FFMPEG` ; la CI le garde en cache (`.github/actions/ffmpeg`) et joint ses sources à chaque version. Nouvelle version de ffmpeg : changer `VERSION` et `SHA256` dans le script (signature de ffmpeg.org à vérifier).
  - les 10 images d'une vidéo sont tirées deux par deux : presque deux fois plus vite qu'une par une. En un seul lancement de ffmpeg : aucun gain, huit fois plus de mémoire.
  - la page Machines montre l'état de ffmpeg sur chaque agent, sa mémoire (actuelle et maximale) et la vitesse de lecture des photos (`NodeInfo` 11 à 13, depuis 0.1.52) ;
- **Où sont les doublons d'un dossier** : dans Explorer, le montant « en double » d'un dossier (ou son menu) ouvre la liste des dossiers qui contiennent des copies de ses fichiers, la part de ce dossier trouvée dans chacun, et un bouton « Comparer » vers la vue ci-dessus. Une copie compte pour le dossier situé au même niveau que celui examiné (un fichier deux niveaux plus bas compte pour le dossier deux niveaux au-dessus de sa copie) : une arborescence copiée apparaît comme un seul dossier. Les copies à l'intérieur du dossier lui-même sont comptées à part. `/api/elsewhere/{id}?limit=` (200 000 fichiers et 500 copies par contenu au plus).
- **Trier › Photos** : les groupes de photos semblables (empreintes perceptuelles), côte à côte avec vignette, résolution et taille ; la meilleure (plus haute résolution, puis plus gros fichier) est présélectionnée avec sa raison, jamais retirée automatiquement ; ← → ou 1 à 9 changent la photo gardée ; Espace ouvre la comparaison en grand (`/api/thumb/{id}?size=large`, 1 600 px), où pointer un détail l'agrandit au même endroit sur toutes les photos. Au panier, ces éléments sont de type `similar` : comme les photos diffèrent, l'exécution vérifie seulement que la photo gardée existe encore (et n'est pas le même fichier), sans comparer le contenu ; la quarantaine et l'annulation restent les mêmes. Le panier refuse deux photos trop éloignées (plus de 14 bits d'écart).
  - **Une empreinte par contenu** (0.1.52) : des fichiers identiques partagent leur empreinte (`similar::share`), calculée sur ce PC si une copie s'y trouve, sinon par un seul agent (`similar::unique`). Une copie illisible est essayée à part. Un plan ou une opération peut passer entre deux lots.
- **Explorer (liste à la Baobab)** : chaque ligne porte la part du dossier parent dans une pastille, la taille, le nombre de fichiers et la part en double ; le rôle du dossier est affiché ; un menu par ligne : « Nettoyer ce qui existe ailleurs » (met au panier les copies de ce dossier qui existent aussi en dehors, en gardant une copie extérieure, de préférence dans un dossier protégé par un rôle, sinon selon les règles ; les copies extérieures ne sont jamais retirées ; raison « hors du dossier nettoyé »), comparer avec son jumeau, donner un rôle, réglages du dossier ou du disque, exclure de l'analyse.
- **Dossiers cachés** (0.1.55) : indexés comme les autres et montrés dans l'arbre des disques, où ils se décochent ; une case des réglages par endroit les écarte tous (motif `.*`).
- **Réglages par endroit** : taille minimale des fichiers et noms ignorés (nom ou motif glob), réglables partout, par machine, par disque ou par dossier (table `settings`, portées `global`, `node:<id>`, `volume:<id>`, `dir:<id>`). La valeur la plus proche l'emporte ; les motifs s'additionnent. L'analyse marque les entrées écartées (`entries.ignored`, un dossier ignoré l'est avec tout son contenu) ; elles restent indexées mais sortent des doublons, des dossiers jumeaux et du récupérable. Enregistrer relance l'analyse en arrière-plan, puis recalcule les résultats. Ces réglages se font dans Réglages › Sources (bouton « Réglages de ce disque » sur chaque disque, liens depuis Explorer). L'analyse compte au passage les fichiers écartés, trop petits ou par nom, par disque et sous chaque dossier réglé (clé `ignored_stats`) : Sources affiche ces nombres en tout, par portée et par disque, avec la taille minimale en vigueur.
- **Rétention de la quarantaine** : réglage `quarantine_days` (30 par défaut, 0 = jamais automatiquement) ; le hub, si la modification des fichiers est autorisée, purge les plans exécutés depuis plus longtemps (`plans.executed`), un à la fois, quand aucun travail n'est en cours.

1. **Tableau de bord** — espace récupérable total et par volume, nœuds/volumes et leur statut, scans en cours.
2. **Carte de duplication** — treemap (et sunburst) d'un volume, couleur = taux de duplication de chaque dossier ; zoom, survol, clic vers le détail.
2 bis. **Arborescence** — tous les disques de toutes les machines dans un seul arbre (machine › disque › dossiers), chargé un niveau à la fois : taille, fichiers, octets en double (barre : part du parent, dont la part en double), tri par taille, doublons ou nom ; badges « jumeau » (lien vers la comparaison, copie exacte préférée) et « tout en double », lien vers la carte.
3. **Dossiers jumeaux** — liste triée par espace récupérable (identiques / inclus / similaires) ; **diff côte à côte** des deux arborescences.
4. **Groupes de fichiers** — liste filtrable (type, taille, volume, chemin, date), aperçu des images.
5. **Panier d'actions** — construction du plan, règles de sélection, récapitulatif, exécution, historique et `undo`.
6. **Réglages** — nœuds et appairage, volumes, exclusions, limites de ressources.

### F8 — CLI

```
gemello scan <chemin|volume>…   # indexe (incrémental)
gemello dupes [--min-size 1M]   # doublons de fichiers
gemello twins [--mode strict|content] [--min-similarity 0.8]
gemello plan …  /  gemello apply <plan>  /  gemello undo <plan>
gemello serve [--bind 127.0.0.1:7460]    # hub + interface web
gemello agent [--bind 0.0.0.0:7461]      # agent réseau
gemello pair <code>                      # appairage
```

Sorties lisibles par défaut, `--json` pour l'automatisation.

### F9 — Quasi-doublons

- **Photos similaires** ✓ (§15) : empreinte perceptuelle DCT de 64 bits, regroupement par distance de Hamming.
- Plus tard : audio (Chromaprint), vidéo (empreintes d'images clés).

---

## 4. Architecture

```
┌──────────────┐   ┌──────────────────────┐   ┌─────────────────────┐
│ gemello CLI  │   │ Web UI (Svelte + D3) │   │ Agent distant       │
│              │   │ embarquée dans le    │   │ (NAS / PC / Docker) │
└──────┬───────┘   │ binaire              │   └──────────┬──────────┘
       │           └──────────┬───────────┘              │ gRPC + mTLS
       │                 HTTP/JSON + SSE                 │
┌──────▼──────────────────────▼──────────────────────────▼───────────┐
│ gemello-hub : API (axum), agrégation des index, analyse, plans    │
├────────────────────────────────────────────────────────────────────┤
│ gemello-core : volumes · scanner · hashing · index SQLite ·       │
│                analyse fichiers/dossiers · moteur d'actions        │
└────────────────────────────────────────────────────────────────────┘
```

### Organisation du dépôt

```
gemello/
├── Cargo.toml                 # workspace
├── crates/
│   ├── gemello-core/          # modèle, scanner, hashing, index, analyse, actions
│   ├── gemello-proto/         # définitions protobuf + code tonic généré
│   ├── gemello-agent/         # service agent (serveur gRPC)
│   ├── gemello-hub/           # API HTTP, agrégation, client des agents
│   └── gemello/               # binaire unique : sous-commandes CLI
├── web/                       # SvelteKit (adapter-static) + D3
├── deploy/
│   ├── docker/Dockerfile      # image multi-arch (amd64, arm64)
│   └── qnap/compose.yaml      # Container Station
└── docs/
```

### Choix techniques

| Besoin | Choix |
|---|---|
| Langage | Rust (édition 2024), binaire statique musl pour Linux |
| Parcours FS | parcours parallèle maison sur `rayon` (`jwalk` est déprécié, à trancher en M1) |
| Empreintes | `blake3` |
| Parallélisme | `rayon` (CPU), `tokio` (réseau / API) |
| Index | SQLite via `rusqlite` (WAL, bundled) |
| API HTTP | `axum` + SSE |
| Protocole agent | gRPC `tonic` + `prost`, TLS `rustls` |
| Découverte | mDNS (`mdns-sd`) |
| Front | Svelte 5 / SvelteKit (statique), D3 pour treemap/sunburst |
| Embarquement du front | `rust-embed` |
| CLI | `clap` |

---

## 5. Modèle de données (index SQLite)

```sql
CREATE TABLE nodes (
  id          INTEGER PRIMARY KEY,
  device_id   TEXT UNIQUE NOT NULL,   -- empreinte du certificat
  name        TEXT NOT NULL,
  last_seen   INTEGER
);

CREATE TABLE volumes (
  id          INTEGER PRIMARY KEY,
  node_id     INTEGER NOT NULL REFERENCES nodes(id),
  fs_uuid     TEXT NOT NULL,          -- identité stable du volume
  label       TEXT,
  fs_type     TEXT,
  total_bytes INTEGER,
  mount_hint  TEXT,                   -- dernier point de montage connu
  removable   INTEGER NOT NULL DEFAULT 0,
  last_seen   INTEGER,
  UNIQUE (node_id, fs_uuid)
);

CREATE TABLE entries (
  id          INTEGER PRIMARY KEY,
  volume_id   INTEGER NOT NULL REFERENCES volumes(id),
  parent_id   INTEGER REFERENCES entries(id),
  name        TEXT NOT NULL,
  kind        INTEGER NOT NULL,       -- 0 fichier, 1 dossier, 2 symlink
  size        INTEGER NOT NULL,
  mtime       INTEGER NOT NULL,       -- ns
  inode       INTEGER,
  dev         INTEGER,
  nlink       INTEGER,
  partial_h   BLOB,                   -- 16 octets, si collision de taille
  full_h      BLOB,                   -- 32 octets, si collision partielle
  seen_rev    INTEGER NOT NULL,       -- révision du dernier scan qui l'a vu
  UNIQUE (volume_id, parent_id, name)
);
CREATE INDEX entries_size   ON entries(size) WHERE kind = 0;
CREATE INDEX entries_full_h ON entries(full_h) WHERE full_h IS NOT NULL;

CREATE TABLE dir_digests (
  entry_id     INTEGER PRIMARY KEY REFERENCES entries(id),
  strict_h     BLOB NOT NULL,
  content_h    BLOB NOT NULL,
  total_bytes  INTEGER NOT NULL,
  file_count   INTEGER NOT NULL,
  dup_bytes    INTEGER NOT NULL,      -- pour la carte de duplication
  analysis_rev INTEGER NOT NULL
);

CREATE TABLE scans (
  id INTEGER PRIMARY KEY, volume_id INTEGER, rev INTEGER,
  started INTEGER, finished INTEGER, status TEXT, stats_json TEXT
);

CREATE TABLE plans   (id INTEGER PRIMARY KEY, created INTEGER, status TEXT, rules_json TEXT);
CREATE TABLE journal (
  id INTEGER PRIMARY KEY, plan_id INTEGER REFERENCES plans(id),
  op TEXT, src TEXT, dst TEXT, status TEXT, ts INTEGER, undo_json TEXT
);
```

Ordre de grandeur mesuré (M1, `/usr`, 1,06 M entrées → 213 Mo) : **~200 octets par entrée → ~2 Go pour 10 M fichiers**, empreintes et index secondaires compris. Pistes d'allègement : index partiel sur `full_h`, `VACUUM`, tables séparées pour les empreintes.

Pour l'analyse, le hub charge une représentation compacte en mémoire (identifiants `u32`, tailles `u64`, empreintes en table séparée) : ~40–60 octets par fichier → **~500 Mo pour 10 M fichiers**.

---

## 6. Protocole agent ↔ hub

- **Transport** : gRPC (HTTP/2) sur TLS 1.3 (rustls + `ring`), port par défaut **7461**.
- **Identité** : chaque nœud génère un certificat auto-signé ; *device ID* = SHA-256 du certificat (160 premiers bits en base32, `XXXX-XXXX-…`, façon Syncthing). Pas d'autorité de certification : le client épingle le device ID attendu, le serveur exige un certificat client et autorise selon le device ID.
- **Appairage** (M4a) : l'agent affiche `gemello://<adresse>?id=<device-id>&token=<jeton>` ; le hub s'y connecte en exigeant ce device ID (anti-usurpation) et présente le jeton (comparaison à temps constant, délai anti-devinette) ; l'agent ajoute alors le device ID du hub à ses pairs de confiance (`agent/trust.json`). Toute autre requête d'un pair inconnu est refusée.
- **Synchronisation** (M4a) : côté agent, des déclencheurs SQLite numérotent chaque modification (`seq`) et laissent des pierres tombales ; `Pull(since)` renvoie, depuis un instantané cohérent, les pierres tombales puis les entrées par id croissant (parents d'abord). Côté hub, les entrées distantes vivent dans l'index commun (`remote_id`), d'où une analyse unique toutes machines confondues ; resynchronisation automatique toutes les 15 min. Les volumes distants ne sont **jamais** résolus en chemins locaux (identités faibles possiblement identiques entre machines).
- **Découverte** : annonce mDNS `_gemello._tcp` sur le réseau local ; ajout manuel par adresse sinon.
- **Principe** : aucun contenu de fichier ne transite ; l'agent garde son propre index et envoie des **deltas**.

```proto
service Agent {
  rpc Hello(HelloRequest)               returns (NodeInfo);
  rpc ListVolumes(Empty)                returns (VolumeList);
  rpc StartScan(ScanRequest)            returns (ScanHandle);
  rpc StreamIndexDelta(DeltaRequest)    returns (stream EntryBatch);   // depuis une révision
  rpc HashCandidates(HashRequest)       returns (stream HashResult);   // étapes 2–3 à la demande
  rpc VerifyIdentical(VerifyRequest)    returns (VerifyResult);        // octet par octet, local
  rpc ExecutePlan(PlanChunk)            returns (stream ActionResult);
  rpc Undo(UndoRequest)                 returns (stream ActionResult);
  rpc Events(Empty)                     returns (stream Event);        // progression, volumes branchés…
}
```

- **Droits** : un agent démarre en **lecture seule** ; les actions doivent être explicitement autorisées (globalement ou par volume/chemin).
- **Déploiement QNAP TS-251D** : image Docker `linux/amd64` via Container Station, partages montés en lecture seule par défaut (lecture-écriture sur option pour les actions). Paquet natif QPKG envisageable plus tard.

---

## 7. API du hub (HTTP/JSON)

| Méthode | Route | Rôle |
|---|---|---|
| GET | `/api/nodes`, `/api/volumes` | Nœuds et volumes, statuts |
| POST | `/api/scans` · GET `/api/scans/:id` | Lancer / suivre un scan |
| GET | `/api/summary` | Chiffres du tableau de bord |
| GET | `/api/overview` | Accueil : chiffres du tableau de bord et récupérable ventilé (type, taille) |
| GET/POST/DELETE | `/api/cart` | Panier : contenu, vérifications et entrées présentes ; ajout d'un groupe (`{kind: files\|folders\|included, …}`, `keep` pour imposer la copie gardée ; la réponse donne le groupe créé, la copie gardée et sa raison) ; vidage |
| DELETE | `/api/cart/{grp}` | Retire un groupe du panier |
| POST | `/api/cart/clean` | Met au panier les copies d'un dossier qui existent ailleurs (`{dir}`) |
| POST | `/api/cart/execute` | Exécute le panier (même travail que `/api/plans/{id}/execute`) |
| GET/PUT | `/api/settings` | Réglages globaux : `quarantine_days`, `keep_rules` |
| GET · PUT/DELETE | `/api/roles` · `/api/roles/{entry}` | Rôles de dossiers (`{role, peer}`) |
| GET | `/api/watch` | Alertes et suggestions de rôles |
| POST | `/api/suggestions/{entry}/dismiss` | Écarte une suggestion |
| GET/POST | `/api/recommendations` | Recommandations ; `{id}` : ajoute tout le lot au panier |
| POST | `/api/triage` | File Trier (`{which: all|folders|files|photos, min_size, limit, skip, system}`) |
| POST | `/api/triage/dismiss`, `/api/triage/undismiss` | « Pas un doublon » (`{id}` ; `*` pour tout remettre) |
| GET/PUT | `/api/settings/local` | Réglages par endroit ; `{scope, local}` les remplace et relance l'analyse (202) |
| GET | `/api/tree/:volume/:entry?depth=` | Sous-arbre agrégé pour treemap |
| GET | `/api/dirs?node=&order=size\|duplicated\|name&limit=` | Un niveau de l'arborescence globale (sous-dossiers, totaux, jumeau) |
| GET | `/api/twins?kind=&min_bytes=&page=` | Dossiers jumeaux |
| GET | `/api/twins/:id/diff` | Diff de deux arborescences |
| GET | `/api/groups?…` | Groupes de fichiers en double |
| POST | `/api/plans` · POST `/api/plans/:id/apply` · `/undo` | Plans d'actions |
| GET | `/api/events` | Flux SSE |

Par défaut le hub écoute sur `127.0.0.1:7460` : il ne répond alors qu'au compte Linux qui l'a lancé (et à root), d'après le propriétaire de chaque connexion dans `/proc/net/tcp` (`local.rs`) ; un hub lancé par un compte système (uid < 1000) ou avec `--any-user` (serveur mandataire) répond à tous les comptes de la machine, de même que sous macOS et Windows. Lié à une autre adresse, il exige une **clé d'accès** (générée dans `<data>/hub/access.key`, affichée au démarrage ; en QPKG transmise au journal système QTS) échangée contre une session (cookie HttpOnly, SameSite=Strict) ; `/api/health` reste public.

---

## 8. Sécurité

- Lecture seule par défaut partout ; actions destructrices opt-in.
- Jamais de suppression du dernier exemplaire ; vérification octet par octet avant toute action destructrice.
- mTLS entre nœuds, aucune donnée de fichier sur le réseau.
- Pas de télémétrie.

---

## 9. Feuille de route

| Jalon | Contenu |
|---|---|
| **M0** | Squelette : workspace Cargo, front Svelte, CI (build, tests, clippy), Dockerfile. |
| **M1** | Scan local + identité des volumes + index SQLite incrémental + doublons de fichiers (CLI). |
| **M2** | Empreintes de Merkle, dossiers identiques ; hub web : tableau de bord, carte de duplication, jumeaux, groupes (lecture seule). |
| **M3** ✓ | Plans d'actions : règles de sélection, quarantaine, hardlinks, journal, `undo`, purge (CLI `gemello plan …`, UI *Plans*). |
| **M4a** ✓ | Identité des nœuds, TLS épinglé, appairage par jeton, synchronisation incrémentale agent → hub, page *Nodes*. |
| **M4b** ✓ | Empreintes à distance : doublons *entre* machines (le hub demande aux agents les empreintes manquantes ; RPC `Hash`, stockées aussi côté agent). |
| **M4c** ✓ | Plans exécutés par l'agent propriétaire des fichiers (RPC `Act`, opérations élémentaires `ActRequest`). |
| **M4d** | ✓ mDNS et codes d'appairage (§16), ✓ démon superviseur pour l'agent ; reste : mises à jour des agents poussées par le hub. |
| **M4e** ✓ | Interface en 16 langues (§17), photos similaires (§15), connexion unique QTS (§18). |
| **M5** | Inclusion et similarité (MinHash/LSH), catalogue hors ligne des disques amovibles, diff côte à côte. |
| **M6** | Quasi-doublons d'images ; connecteurs SFTP/S3. |

---

## 10. Questions ouvertes

1. ~~Licence~~ → MIT OR Apache-2.0 (retenu, M0).
2. ~~Langue du dépôt~~ → code et README en anglais ; spec en français pour l'instant.
3. Un index par hub (centralisé) ou un index par agent synchronisé (proposé : chaque agent garde le sien, le hub agrège) ?
4. Windows et macOS dès M1, ou Linux d'abord ?
5. Authentification de l'UI web : mot de passe local suffisant pour commencer ?

## 11. Mesures (M1)

Machine de dev (NVMe, cache chaud), `/usr` : 943 k fichiers, 121 k dossiers, 22,4 Gio.

| Étape | Temps | Remarque |
|---|---|---|
| Premier scan | 6,4 s | ~165 k entrées/s |
| Empreintes | 40 s | 724 k candidats, 5,2 Gio lus |
| Rescan sans changement | 3,6 s + 1,8 s | aucune écriture, aucune lecture de fichier |
| Pic mémoire (M1) | 400 Mo | candidats chargés d'un bloc — corrigé, voir ci-dessous |
| Analyse des dossiers (M2) | 2,4 s, 112 Mo | 120 k dossiers ; fichiers lus en flux, seuls les dossiers restent en mémoire |
| Recherche des jumeaux (M2) | 0,7 s | 62 groupes (en-têtes de noyaux Linux identiques entre versions) |

### Réduction mémoire (après M3)

Même machine, même `/usr` (943 k fichiers), empreintes recalculées de zéro ; résultats identiques avant/après (46 590 groupes, 1,8 Gio).

| Opération | Avant | Après | Comment |
|---|---|---|---|
| Empreintes (scan complet) | 400 Mo | **150 Mo** | traitement par plages de tailles (~100 k candidats par lot) : deux tailles différentes ne se comparent jamais, le résultat est identique |
| Page de doublons (UI) | 212 Mo, 3,5 s | **76 Mo, 0,3 s** | table `dup_groups` matérialisée par l'analyse (index sur l'espace récupérable) ; seule la page demandée est construite |
| Création d'un plan | 245 Mo, 11 s | **104 Mo, 12 s** | lignes écrites au fil de l'eau ; doublons parcourus par pagination par clé ; seules les décisions sur les dossiers sont mémorisées |
| Totaux par volume | balayage complet | instantané | lus dans l'empreinte du dossier racine |

La mémoire de ces étapes ne dépend plus du nombre total de fichiers (lots bornés) ; restent proportionnels : l'analyse des dossiers (~1 Ko par dossier) et le cache SQLite (64 Mo).

### Limites connues (M2)

- Les groupes de jumeaux peuvent se chevaucher (`A ≡ B` et, dans un autre groupe, `A/x ≡ B/x ≡ C/x`) : le total « récupérable » est un majorant. Le calcul exact (union des octets réellement libérés) viendra avec les plans d'actions (M3).
- Empreinte de contenu = somme (par voies de 64 bits) des empreintes des fichiers : indépendante de l'ordre et calculable en O(1) par dossier ; la clé de regroupement inclut aussi taille totale et nombre de fichiers.

## 12. Supervision et mises à jour

```
OS (systemd / Docker / service Windows)
 └── gemello daemon     superviseur : minimal, relancé par l'OS
      └── gemello serve  travailleur : <data>/daemon/versions/<v>/gemello
```

- **Santé** : `/api/health` toutes les 10 s (3 s en période d'essai) ; 3 échecs → redémarrage. Redémarrage après plantage avec attente exponentielle (1 s → 60 s), état *dégradé* à partir de 5 échecs en 10 min. Option `--max-rss` (redémarrage quand inactif). Espace disque surveillé, `PRAGMA quick_check` quotidien.
- **Sources de mises à jour** : dossier local ou flux HTTP(S) (`--source`, `GEMELLO_UPDATE_SOURCE`), et toujours `<data>/daemon/inbox/`, où le hub dépose les versions qu'il envoie à un agent.
- **Hub → agents** (depuis 0.1.12) : Réglages › Machines montre la version de chaque agent (relevée à chaque synchronisation) ; un agent plus ancien que le hub, lancé par `gemello daemon`, a un bouton *Mettre à jour l'agent*. Le hub cherche la version la plus récente **pour la cible de l'agent** (champ `target` de `NodeInfo`) dans `GEMELLO_UPDATE_SOURCE` (séparées par des virgules) ou dans le flux officiel (`releases/latest/download/`), vérifie signature et SHA-256, puis l'envoie par l'appel `Update` (manifeste tel que signé, signature, archive ; messages jusqu'à 256 Mio). L'agent **revérifie** tout (signature par les clés embarquées, cible, version plus récente que la sienne, archive), dépose les trois fichiers dans la boîte d'arrivée de son démon (le manifeste en dernier) et écrit une demande `install` : le démon installe avec période d'essai et retour arrière, quelle que soit sa politique (le clic sur le bouton vaut accord). Refusé avec un message clair : agent antérieur à 0.1.12 (à mettre à jour une fois à la main), agent sans démon, aucune version plus récente. Testé de bout en bout : agent 0.1.11 sous démon (`--no-update`), version 0.1.12 signée envoyée par le hub, installée, période d'essai réussie ; second envoi refusé (« aucune version plus récente »).
- **Format** : `gemello-<v>-<target>.tar.gz` + manifeste `.json` (version, cible, schéma d'index, SHA-256, taille) + signature Ed25519 `.json.sig`. Clé(s) publique(s) dans `crates/gemello-supervisor/keys/release.pub`, embarquées ; clé secrète hors dépôt (`cargo xtask keygen`, ou `GEMELLO_SIGNING_KEY` en CI). Sans signature valide : refus (option cachée `--allow-unsigned` pour le développement).
- **Politique** : *notify* (défaut : annonce + bouton dans l'UI), *auto* (`--auto-update`), *off* (`--no-update`). Jamais pendant qu'un travail est en cours (`busy`).
- **Bascule** : vérification → extraction → `version --json` doit correspondre → sauvegarde de l'index (`VACUUM INTO`) si le schéma change → arrêt propre (SIGTERM) → démarrage en **période d'essai** (60 s, ≥ 3 contrôles sains) → validation, ou **retour arrière automatique** (version précédente + restauration de l'index) et mise sur liste noire de la version fautive. 3 versions conservées.
- **Communication** démon ↔ UI par fichiers dans `<data>/daemon/` : `status.json` (lu par `/api/system`), `requests/*.json` (écrits par `POST /api/system/request` : `install`, `check`, `restart`, `rollback`).
- **Docker** : l'image ne fournit que le binaire d'amorçage ; les versions sont installées dans le volume `/data`. Une image plus récente que la version installée reprend la main au démarrage.

Testé de bout en bout (M2+) : amorçage, mise à jour 0.1.0 → 0.1.1 depuis l'UI avec période d'essai, `kill -9` du travailleur (relancé en 1 s), version 0.1.2 signée mais défaillante (retour arrière automatique, liste noire), manifeste falsifié (refusé), SIGTERM (arrêt propre des deux processus).

## 13. Paquet QNAP (QPKG)

- `cargo xtask qpkg` : binaire statique musl x86_64, arborescence QDK (`deploy/qpkg/` : `qpkg.cfg`, `package_routines`, `shared/gemello.sh`, `gemello.conf.default`, icônes), puis `qbuild` (QDK officiel 2.5.4 téléchargé avec SHA-256 épinglé si absent ; `qpkg_encrypt` ajoute la somme de contrôle ; échec si `qbuild` signale une erreur).
- Depuis 0.1.31, le NAS fait tout par défaut : application complète (« Ouvrir ») **et** service aux autres machines, dans un seul processus et sur un seul index (`gemello serve --share 0.0.0.0:7461`). Le service de l'agent (`gemello_agent::share`) reçoit du hub ses dossiers, ses exclusions, ses verrous et ses réglages (trait `Host`). Seuls les fichiers de la machine sont numérotés (`seq`) et transmis (`remote_id IS NULL`) : deux machines associées dans les deux sens ne se renvoient jamais leurs propres fichiers. Les demandes d'association s'affichent sur toutes les pages (`/api/share`), avec le début du Device ID à comparer ; Réglages › Nœuds liste les machines autorisées et règle le nom. Port occupé : l'interface marche quand même et le dit.
- **Partage dans les deux sens** (0.1.32) : sur un ordinateur, Réglages › Nœuds a un interrupteur, coupé par défaut (`settings.share.on`, port 7461 ouvert seulement alors). La machine annonce ce port quand elle en appelle une autre (`share_port` de `Hello` et `AskPairing`) ; celle-ci, si elle est associée, demande d'elle-même à s'associer en retour, et l'utilisateur accepte **sur la machine dont les fichiers seront vus**. Jamais d'accord automatique dans l'autre sens : sur le réseau, n'importe qui peut s'annoncer sous le nom « nas » et s'accepter lui-même. Un refus, ou un nœud retiré, n'est pas redemandé (`one_way` dans `trust.json`). Modifier les fichiers à distance demande les actions sur les fichiers **et** l'accord « Elles peuvent aussi modifier des fichiers ici » (`settings.share.changes`).
- Une synchronisation qui n'apporte rien ne relance plus la comparaison, sauf si la précédente était incomplète (machine éteinte). Mesuré sur un i7-8700K, 500 000 fichiers reçus : 16 s la première fois, 182 Mio au plus, index de 121 Mio, puis 0,3 s sans changement. **Non mesuré** sur le TS-251D.
- Données : `data/agent` dans tous les cas (l'index, l'identité et les associations d'un agent antérieur sont repris tels quels, avec les réglages de sa page) ; un NAS qui était en `ROLE=hub` garde les siennes dans `data`. `ROLE` n'est plus lu autrement. `INTERFACE=no` : agent seul, décrit ci-dessous.
- Service : `gemello daemon`, priorité basse (`--low-priority`, réglée par le programme : QTS n'a ni `nice` ni `ionice`), réglages conservés lors des mises à jour. En agent, la ligne d'appairage est transmise au journal système QTS (`log_tool`), visible des seuls administrateurs ; un dossier de `ROOTS` absent ou un démarrage raté y est signalé aussi. En rôle agent, « Ouvrir » mène à la page de l'agent (`agent --web`, port 7460, anglais ou français), réservée aux administrateurs QTS connectés (`--qts-auth`) ; les autres voient seulement « en marche ». Elle approuve ou refuse les hubs qui demandent à s'associer (RPC `AskPairing` : 5 demandes au plus, oubliées après 2 min sans nouvelles, début du Device ID à comparer), les dissocie, choisit les dossiers et règle nom, modifications et surveillance (`<data>/agent/options.json`, qui l'emporte alors sur les options de lancement). Un dossier retiré quitte l'index. Formulaires sans script, avec un secret par processus contre les requêtes d'autres sites. Le code d'appairage n'est alors ni affiché ni accepté ; ailleurs (Docker, serveur) il reste, à usage unique. L'agent annonce l'adresse LAN réelle quand il écoute sur `0.0.0.0`.
- Mises à jour : (1) le programme via le démon (releases signées, période d'essai, retour arrière) ; (2) le paquet lui-même via un dépôt App Center tiers (`repo.xml`, format des dépôts communautaires — **à valider sur un NAS réel**).
- Signature QNAP absente : App Center doit autoriser les applications sans signature numérique (option à laisser active). Publication dans l'App Center officiel envisageable plus tard.
- Release GitHub (`.github/workflows/ci.yml` : un push sur `main` dont la version n'a pas encore d'étiquette est construit pendant les tests, publié et étiqueté quand tout est vert ; macOS est joint à part) : binaires signés (Linux musl/gnu, macOS, Windows), QPKG, `repo.xml`, `index.json` du flux de mises à jour. Secret requis : `GEMELLO_SIGNING_KEY`.
- Testé ici : construction et extraction du QPKG, script de service avec `getcfg`/`setcfg`/`log_tool` simulés (démarrage agent, santé, ligne d'appairage, arrêt). **Non testé** : installation sur QTS, `repo.xml` dans App Center, workflow GitHub.

## 14. Actions sur plusieurs machines (M4c)

- Chaque opération (quarantaine, hardlink, restauration, retour à une copie indépendante, purge, empreintes) est une `ActRequest` sérialisable, exécutée sur la machine qui possède les fichiers : localement par le hub, ou par l'agent (RPC `Act`, refusée sans `--allow-actions`, chemins obligatoirement dans les racines de l'agent et sans `..`, quarantaine confinée à la racine concernée).
- Le chemin sur l'agent est recalculé depuis l'index au moment d'agir, jamais déduit d'un chemin affiché ; il est mémorisé (`undo_json`) pour l'annulation et la purge.
- Vérification de l'exemplaire gardé : chemin sur la même machine (comparaison octet par octet) ; sinon **empreintes BLAKE3 fraîches** calculées là où il se trouve (hub ou autre agent) — jamais celles de l'index.
- Après des actions distantes, le hub demande aux agents de rescanner les dossiers touchés, synchronise, puis recompare entre machines.
- Le rafraîchissement local ne rescanne jamais un dossier « fantôme » (au-dessus d'une racine de scan) : il retire l'élément de l'index, ou scanne le dossier restauré lui-même.
- Testé de bout en bout (agent local) : retrait sur le NAS avec gardé sur le PC, jumeau sur le NAS avec gardé sur le NAS, retrait sur le PC avec gardé sur le NAS, annulations, agent en lecture seule.

## 15. Photos similaires

- Empreinte **pHash DCT 64 bits** : niveaux de gris 32×32, DCT 2-D, les 8×8 basses fréquences comparées à leur médiane (hors composante continue). Images uniformes ignorées (pas d'information).
- Décodage : JPEG **au huitième** par `jpeg8.rs` (la moyenne de chaque bloc 8×8 ; les détails sont sautés, et pas même lus dans un fichier progressif), 3,5× plus rapide que `jpeg-decoder` à la même échelle ; celui-ci reste pour les cas rares (petites images, codage arithmétique, CMJN, fichier abîmé). Mêmes empreintes à 2 bits près. Orientation EXIF appliquée (une photo tournée garde la même empreinte) ; PNG, WebP, GIF, BMP, TIFF via `image`. Fichiers de 16 Kio à 200 Mio.
- Mémoire : **budget global de 256 Mio** entre décodages concurrents, estimé depuis l'en-tête (un JPEG progressif garde tous ses coefficients : ~3 octets/pixel) ; plafond d'allocation de 512 Mio par image (bombes de décompression). Mesuré : 58 Mpx progressif = 198 Mo seul, 390 Mo à 4 threads (au lieu de 1,4 Go sans budget).
- Incrémental : table `phashes` (schéma v6) avec taille et mtime ; une image modifiée est recalculée, une supprimée disparaît (clé étrangère en cascade). Le hub calcule en tâche de fond, verrou de l'index pris seulement par lot.
- Regroupement : **multi-index** sur les 8 octets de l'empreinte (deux empreintes à ≤ 7 bits partagent au moins un octet, par le principe des tiroirs), puis union-find. Les copies exactes (même BLAKE3) sont fusionnées : elles relèvent des doublons. Meilleure version = plus haute résolution, puis plus gros fichier, puis la plus ancienne.
- Vignettes JPEG (320 px) mises en cache dans `<data>/thumbs/`, aussi utilisées par les cartes de doublons.
- CLI `gemello similar [--distance 0-7]`, API `/api/similar`, `/api/similar/scan`, `/api/thumb/{id}`, page *Photos similaires* avec curseur de tolérance.
- Testé : 12 fonds d'écran (2560×1600 à 9600×6000) et leurs variantes : réduits au tiers en qualité 55 (Δ 0-2), PNG éclairci (Δ 0), photo tournée avec orientation EXIF (Δ 0), copie exacte exclue ; aucun faux positif.
- **RAW d'appareil** (NEF, NRW, CR2, CR3, ARW, SRF, SR2, DNG, ORF, RW2, RAF, PEF, SRW, X3F, 3FR, IIQ, ERF, KDC, MRW) : lus par le **plus grand JPEG d'aperçu** qu'ils contiennent (en général pleine taille : ce que l'appareil montrait), orientation prise dans l'en-tête TIFF du fichier quand l'aperçu n'en a pas. L'aperçu est trouvé par les répertoires TIFF (`raw.rs`), le plus petit qui suffit, sans lire le reste du fichier ; à défaut, le fichier entier est parcouru. Un RAW et le JPEG tiré de la même prise se retrouvent ainsi dans le même groupe.
- **HEIC/HEIF** (iPhone) : décodés par `heifer` directement à la taille voulue, une tuile après l'autre (0,2 s et un fil pour 12 Mpx sur le PC) ; en cas d'échec, par un outil installé (`heif-dec`, `heif-convert`, `magick`) vers un JPEG temporaire. Comparé à libheif sur une centaine d'images de conformité et de téléphones. Une photo qu'un agent d'avant 0.1.45 n'a pas su lire lui est redemandée.
- **Photos des agents** : le hub demande les empreintes à l'agent qui possède les fichiers (RPC `Pictures`, par lots de 500 au plus, 1 000 côté agent ; l'agent vérifie taille et date avant de décoder), et les vignettes de même (8 au plus par appel, en cache côté hub avec la date du fichier). Un agent plus ancien que 0.1.12 ne répond pas : ses photos sont redemandées à l'analyse suivante. Trier › Photos propose les groupes situés sur un agent (l'agent agit sur ses fichiers).

## 16. Découverte sur le réseau local

- L'agent s'annonce en mDNS/DNS-SD (`_gemello._tcp.local.`, crate `mdns-sd`) : nom, Device ID, version (`addr` si `--advertise`). **Jamais le jeton.** `--no-discovery` pour s'abstenir.
- Le hub écoute en permanence et `/api/nodes` liste les agents entendus et pas encore appairés ; la page *Nœuds* propose de les associer avec le seul **code d'appairage** (`ABCD-EFGH-IJKL-MNOP`, le jeton affiché par groupes de 4, saisi sans tenir compte de la casse ni des tirets).
- La sécurité est inchangée : le code reste indispensable et le TLS vérifie le Device ID annoncé.
- QPKG : le code d'appairage figure dans le journal système QTS. Docker : le mDNS ne traverse pas le réseau *bridge* (utiliser `network_mode: host` ou la ligne `gemello://`).
- Testé : découverte en ~2 s sur la machine, mauvais code refusé, bon code accepté (majuscules, tirets), agent appairé retiré de la liste.

## 17. Interface multilingue

- 16 langues : anglais (référence), chinois simplifié, hindi, espagnol, français, arabe (droite à gauche), bengali, portugais, russe, japonais, allemand, indonésien, turc, coréen, italien, vietnamien.
- Langue choisie : préférence enregistrée, sinon première langue du navigateur disponible, sinon anglais ; sélecteur dans l'en-tête. Les langues autres que l'anglais sont chargées à la demande.
- Couche maison sans dépendance (`web/src/lib/i18n.svelte.ts`) : messages à paramètres `{nom}`, pluriels par `Intl.PluralRules` (catégories CLDR de chaque langue), balisage limité (`<code>`, `<em>`, `<strong>`, `<br>`) avec paramètres échappés. Nombres, pourcentages, durées et dates relatives par `Intl`.
- RTL : `dir="rtl"`, propriétés CSS logiques, tailles isolées (« 3,7 MiB » lisible), chemins toujours affichés de gauche à droite.
- `scripts/check-i18n.ts` (lancé par `npm run check`) vérifie chaque traduction : clés inconnues, paramètres, balisage, catégories de pluriel ; les clés manquantes retombent sur l'anglais.
- Traductions produites par IA : relecture par des locuteurs natifs bienvenue.

## 18. Connexion unique QTS

- `gemello serve --qts-auth http://127.0.0.1:8080` (activé par le QPKG en rôle hub, `QTS_SSO=yes`) : un **administrateur** connecté à QTS sur ce NAS ouvre Gemello sans la clé d'accès.
- Le navigateur envoie les cookies QTS (`NAS_SID`, ou `qtoken` + `NAS_USER`) à tous les ports du NAS ; le hub les fait valider par `authLogin.cgi` (`authPassed` et `isAdmin` = 1, comme le paquet Tailscale pour QNAP). Verdict mis en cache 60 s.
- Les cookies QTS ne sont pas `SameSite` : sous session QTS, toute requête de modification doit porter l'en-tête `x-gemello` (ajouté par l'interface ; un formulaire d'un autre site ne peut pas l'envoyer). La clé d'accès reste valable.
- Testé avec un QTS simulé : administrateur (sid ou qtoken) 200, utilisateur 401, session invalide 401, POST sans en-tête 403, cache effectif. **Non testé sur un vrai QTS** ; si QTS est servi en HTTPS seul avec des cookies `Secure`, ils ne sont pas envoyés au hub en HTTP.

## 19. Dossiers tenus à jour automatiquement

- Concurrence sur l'index (SQLite WAL) : les lectures de l'interface ne bloquent jamais ; scans et calcul des empreintes valident leurs écritures toutes les 0,5 s, y compris en attendant un disque lent, pour que les autres écritures (ajout d'un dossier, empreintes de photos) n'attendent pas ; l'ajout d'un dossier patiente jusqu'à 2 min derrière la recherche des doublons. Un scan complet qui échoue est relancé après 1 min, puis 2, 4… jusqu'à 30 min.
- Réactivité de l'interface : chaque requête de l'API a sa propre connexion à l'index (pool), et les résultats dérivés de l'analyse (dossiers jumeaux, inclusions, dossiers vides) sont gardés en mémoire jusqu'à l'analyse suivante ou un changement de disques montés (compteur `analysis` de la table `counters`). Ils sont précalculés en arrière-plan dès la fin d'une analyse, seulement si l'interface a servi dans la dernière demi-heure (et une fois au démarrage du hub). Une page n'attend jamais un résultat déjà calculé une fois : après une nouvelle analyse, le précédent est servi pendant que le nouveau se calcule en arrière-plan.
- Le hub garde la liste de ses dossiers dans l'index (table `folders`, schéma v7) : chemin canonique et volume (`fs_uuid`). Un dossier inclus dans un autre est refusé ; un parent remplace les dossiers qu'il contient. « Inclus » s'entend sur le même système de fichiers : les scans s'arrêtent aux autres disques montés à l'intérieur, donc suivre `/` ne couvre pas `/data/datax` si un disque y est monté, et ajouter `/` ne remplace pas le suivi de ce disque (`folders::covers`, partagé avec l'arborescence de la page *Dossiers*). Le retrait peut aussi effacer les fichiers de l'index.
- Page *Dossiers* :
  - **disques** (`/api/disks`) : chaque système de fichiers monté une fois (les montages liés sous leur point de montage le plus court), sans les pseudo-systèmes (proc, tmpfs, squashfs des snaps, overlay…) ni `/boot`, avec taille, espace libre, amovible ou réseau, et la part suivie (en entier, en partie, pas du tout). Un disque est indépendant : suivre `/` n'inclut pas les disques montés dessous ;
  - **arborescence à cases à cocher** par disque (`/api/fs`, chargée à l'ouverture de chaque dossier) : cocher suit un dossier, décocher le retire ; un dossier couvert par un parent suivi apparaît coché et grisé, un dossier qui en contient apparaît indéterminé ; un autre disque monté dessous porte un badge ;
  - **bandeau d'activité** : scan (fichiers, octets), mise en place de la surveillance (dossiers listés), calcul des empreintes (fichiers et octets faits sur le total), analyse.
- Moteur `gemello_core::autoscan`, partagé par le hub et l'agent :
  - au démarrage, un scan incrémental complet de chaque dossier rattrape ce qui a changé pendant l'arrêt ;
  - ensuite une surveillance (crate `notify`) note les dossiers modifiés. Sous Linux, inotify surveille un dossier à la fois et le nombre de surveillances est limité pour tout le système (`fs.inotify.max_user_watches`) : Gemello les pose lui-même, sur le seul système de fichiers du dossier (la surveillance récursive de `notify` descend dans les autres disques montés dessous, ce qui épuisait la limite sur `/`), dans un budget de la moitié de la limite système, en lots, et suit les dossiers créés, déplacés ou supprimés. Ailleurs (FSEvents, ReadDirectoryChangesW), une surveillance récursive ;
  - une fois l'activité calmée (10 s sans événement, au plus 2 min), seuls ces dossiers sont relus : un scan *superficiel* (`ScanOptions::shallow`) ne descend que dans les sous-dossiers nouveaux ; au-delà de 1000 dossiers modifiés, scan complet ;
  - puis hachage des nouveaux candidats et analyse, limitée en fréquence (au moins 60 s, et dix fois sa propre durée, au plus 30 min, entre deux) ; tout de suite après le premier scan d'un dossier ajouté.
- Pas de surveillance, scan périodique à la place (60 fois la durée du dernier scan, entre 10 min et 1 h pour le hub, `--rescan-hours` au plus pour l'agent : un `/` scanné en 16 s l'est toutes les 16 min), et la raison affichée, si :
  - le système de fichiers est réseau (NFS, SMB… : les modifications faites ailleurs ne sont pas signalées) ;
  - le dossier a plus de sous-dossiers que le budget de surveillance restant ;
  - la limite de surveillance est atteinte ;
  - l'option « Surveiller les dossiers » est désactivée (page Système ; au prochain démarrage).
- Les dossiers surveillés sont aussi rescannés une fois par jour, par sécurité (les événements perdus sur débordement déclenchent un scan complet).
- Disque amovible : si le volume du dossier n'est pas monté, le dossier est « hors ligne » (vérifié toutes les 30 s) puis scanné dès son retour. Un autre volume monté au même endroit n'est pas confondu avec lui (`fs_uuid`).
- Les événements dans le dossier de données de Gemello et dans les noms exclus par défaut (`@eaDir`, `.gemello-quarantine`…) sont ignorés. Les scans, l'analyse, la synchronisation des nœuds et le retrait d'un dossier passent par un même verrou ; pendant ce temps, le hub est « occupé » et le superviseur ne le redémarre pas.
- Exclusions (table `exclusions`, schéma v8) : un sous-dossier d'un dossier suivi peut être exclu, en le décochant dans l'arborescence de la page Dossiers ou depuis une suggestion. Les scans le sautent (`ScanOptions.skip`), la surveillance retire ses watches et ignore ses événements ; ses entrées quittent l'index en arrière-plan, par lots de 5000 (enfants avant parents), sous le même verrou, puis une analyse est relancée. Réinclure un dossier déclenche un scan complet du dossier suivi. Exclure un dossier déjà dans une exclusion ne fait rien ; une exclusion englobante remplace celles qu'elle contient ; retirer un dossier suivi supprime ses exclusions. Suggestions (`/api/exclusions/suggestions`, ≥ 50 Mio) : dossiers nommés `timeshift`, `.snapshots` (instantanés), `.cache`, `.npm`, `.pnpm-store`, `.gradle`, `.m2`, `__pycache__` (caches), `Trash`, `.Trash` (corbeilles), `node_modules`, `.cargo`, `.rustup`, `.venv`, `venv` (dépendances), le plus haut de chaque branche, triés par octets en double.
- Paquet `.deb` : `postinst` redémarre aussi les services utilisateur (`systemctl --user --machine=<user>@ try-restart`), pour que la nouvelle version soit prise dès la mise à jour.
- Testé : ajout de fichiers en profondeur, nouveau dossier avec contenu, suppression, noms exclus, dossier hors ligne (test unitaire) ; dans le hub, doublons visibles 2 s après une copie.
