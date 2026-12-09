# LuciaCNF

Fork personnel de [larpcity/larp](https://github.com/larpcity/larp), branche `fsr-fg-v1.2.4`.

## Contenu

- Base : le tag officiel **`v1.2.4`** (`00af3db`), jugé plus stable que les versions suivantes sur cette machine.
- En plus : le correctif de la frame generation FSR 3.1 écrit par c0ldpiston
  (PR larpcity/larp 2306 et 2307, fermées en amont pour leur taille), cinq commits :
  1. `vendor` : sources FidelityFX SDK v2.4.0 des passes d'interpolation ;
  2. **bords de l'écran** : fondu vers l'image réelle près des bords (bande floue quand la caméra bouge) ;
  3. **voiture et ombre** : la voiture du joueur est repérée à chaque image et donnée à une passe de
     désocclusion corrigée, ce qui supprime la traînée de la voiture sur la route et le double bord de l'ombre ;
  4. et 5. libération des tables par fence, et tests unitaires.

Le correctif ne concerne que la frame generation **FSR 3.1** (frame generator `fsr` sur une carte
sans FSR 4, par exemple une RTX 30). Il a besoin de la DLL livrée
`bin\fsr\amd_fidelityfx_framegeneration_dx12.dll` **4.0.2.4555**. Sinon, larp garde les passes d'AMD.
`play.log` dit quelles passes ont été remplacées.

## Avec Americas Launcher

Custom Runner : `https://github.com/Gibewevi/LuciaCNF`, puis Update Source, Build, Launch Game.

Le launcher compile tout le workspace et lance `target\release\victory.exe run "<exe du jeu>" --execute`
(les options en plus, comme `--console series-s`, sont transmises à larp).
`victory.exe` (`apps/victory`) lance le `larp.exe` compilé à côté de lui comme le fait
`bin\launch.ps1` du paquet (Xbox Series X), et prend le reste dans le paquet **CNF Community
v1.2.4 FULL** installé par le launcher (`%LOCALAPPDATA%\CNF-Larp-Community`, ou `LUCIA_CNF_HOME`) :
`bin\dlss`, `bin\fsr`, `bin\D3D12` et les DLL Visual C++ (copiés à côté de `larp.exe`),
`options.ini`, `cache\`, `data\` (sauvegardes et réglages F10, partagés avec le runner CNF) et
`logs\`. Le log de larp est `logs\luciacnf-play.log`.

## Comparer avec et sans le correctif

Les trois corrections sont actives par défaut. Pour les couper une par une, définir ces
variables pour l'utilisateur Windows, puis redémarrer le launcher (`victory.exe` les garde ;
`series-x.cmd` du paquet, lui, efface toutes les variables `LARP_*`) :

```powershell
[Environment]::SetEnvironmentVariable('LARP_FG_CAR_FIX', '0', 'User')     # traînée de la voiture
[Environment]::SetEnvironmentVariable('LARP_FG_CAR_SHADOW', '0', 'User')  # double bord de l'ombre
[Environment]::SetEnvironmentVariable('LARP_FG_EDGE_FIX', '0', 'User')    # bande sur les bords de l'écran
```

Pour les remettre : la même commande avec `$null` à la place de `'0'`. Au lancement,
`victory.exe` affiche celles qui sont définies.

## Variables de mesure : `luciacnf.ini`

`victory.exe` ajoute au lancement les variables `LARP_*` (et `TRACY_PORT`) listées dans
`luciacnf.ini`, à côté d'`options.ini` dans le paquet CNF Community : une `NOM = valeur` par ligne,
`;` commente. Par exemple `LARP_CARD_TIMES = 1` : larp écrit toutes les 5 secondes dans
`logs\luciacnf-play.log` le temps de la carte graphique par type de travail, les attentes des
soumissions et le temps passé dans larp à chaque image. Le runner CNF ne lit pas ce fichier.

Pour comparer, garder la même sauvegarde, la même route et les mêmes réglages F10.

Le correctif ne remplace pas un nombre d'images suffisant : la frame generation interpole entre
deux images réelles, et en dessous de 30 images par seconde du jeu (60 conseillées) les
traînées restent visibles. Voir le panneau F9 (le premier chiffre vient du jeu, celui entre
parenthèses inclut les images générées).

## Performances

Portés de l'amont sur la v1.2.4, chacun derrière une variable de `luciacnf.ini` pour les A/B :

| Variable | Défaut | Ce que ça fait | Origine |
|---|---|---|---|
| `LARP_DEFER_LISTS` | 0 | listes de commandes traduites par des threads de larp | #3863 |
| `LARP_DEFER_THREADS` | CPU − 2 | nombre de ces threads (1 à 32) | LuciaCNF |
| `LARP_FEED_DIRECT` | 0 | heap feed écrit directement en VRAM (Resizable BAR, `GPU_UPLOAD`) | #1931 |
| `LARP_ASYNC_SUBMIT` | 0 | envoi des commandes à la carte par un thread dédié | #1959 |
| `LARP_EARLY_COPY_FLUSH` | 0 | file de copie lancée et signalée dès l'envoi | #1959 |
| `LARP_DIRTY_SPANS` | 0 | seules les parties modifiées des buffers remontent | #3900 |

Phase 2 (branche `perf-phase2`) :

| Variable | Défaut | Ce que ça fait | Origine |
|---|---|---|---|
| `LARP_HOST_FLOAT` | 0 | formes de calcul flottant plus légères pour NVIDIA | #484 |
| `LARP_SHADER_NATIVE16` | 0 | demi-précision native au lieu d'un arrondi en ~50 opérations | #3670 |
| `LARP_ROOT_SRVS` | 1 | vues de constantes lues à offset fixe passées en SRV racine | #3458 |
| `LARP_THREAD_PRIORITY` | 0 | priorité haute pour les threads d'envoi (pas pour le décodage) | #2733 |

Phase 3 (branche `perf-phase3`, propre au fork, ne touche pas au cache des shaders) :

| Variable | Défaut | Ce que ça fait |
|---|---|---|
| `LARP_LIST_PRIORITY` | 0 | traducteurs de listes en priorité haute, thread de rendu du titre au-dessus de la normale |
| `LARP_ASYNC_TRANSLATE` | 0 | `ExecuteCommandLists` rend la main sans attendre la fin des traductions ; le thread `larp-queue` attend à sa place (demande `LARP_ASYNC_SUBMIT=1` et `LARP_DEFER_LISTS=1`) |

Phase 4 (branche `perf-phase4-codex`, écrite par Codex et relue) :

| Variable | Défaut | Ce que ça fait |
|---|---|---|
| `LARP_FAST_BIND` | 0 | cache des tables de descripteurs stables : saute le parcours d'une table déjà bâtie sans travail dû (compteurs sous `LARP_CARD_TIMES`) |

Toujours actif en phase 2 : le décodage BCPack en AVX2 (#1881). Les changements du traducteur
vident le cache des shaders traduits : le premier lancement retraduit tout (plusieurs minutes).

Toujours actifs : le heap feed par shards (#3859), et les gains de v1.2.5/v1.2.6
(#1448, #1557, #1230, #2226, #2338 ; #1230 se coupe avec `LARP_OPT_SKIP_UNTOUCHED_LISTS = 0`).

## Compiler

Prérequis : Rust 1.98.1 (`rust-toolchain.toml`), Visual Studio 2022 Build Tools (C++),
SDK Windows (`dxc.exe`).

```powershell
cargo build --release -p larp
```

Le résultat est `target\release\larp.exe` (ou `$env:CARGO_TARGET_DIR\release\larp.exe`), avec ses
shaders de remplacement dans `target\shader-replace\` à la racine du dépôt. Copier les deux dans le
dossier `bin\` d'un paquet FULL (en gardant une sauvegarde de l'original).

## Suivre l'amont

```powershell
git fetch upstream --tags
git switch -c fsr-fg-<nouveau-tag> fsr-fg-v1.2.4
git rebase --onto <nouveau-tag> v1.2.4   # rejouer les commits du fork sur une version plus récente
```
