# Hylla

En filhanterare för skrivbordet COSMIC, skriven i Rust med libcosmic. Den
följer skrivbordets färger, hörn och ljusa eller mörka läge, och talar svenska
eller engelska efter systemets språk.

![Översikten med landskapet, mapparna och de senaste filerna](docs/oversikt.png)

Mappar och ikoner är ritade för Hylla och tar sin färg från skrivbordets
accentfärg. Landskapet på översikten gör det också, och solen står där den ska
vid den tid på dygnet det är. Bilder i en mapp sticker upp ur den.

![Fyra accentfärger, mörkt och ljust](docs/farger.png)

![Rutnät med förhandsvisning](docs/rutnat.png)

På **hyllan** längst ner lägger du filer från olika mappar medan du letar.
Sedan kopierar eller flyttar du alla på en gång. Dra filer dit, eller tryck
Ctrl+S.

![Hyllan med filer från två mappar](docs/hyllan.png)

| Kolumner | Diskanvändning |
|---|---|
| ![Kolumner](docs/kolumner.png) | ![Karta över vad som tar plats](docs/karta.png) |
| **Delad vy, ljust läge** | **Ctrl+K** |
| ![Två mappar bredvid varandra](docs/delad.png) | ![Paletten](docs/palett.png) |

## Vad som är lånat, och från vem

| Funktion | Förebild | Tangent |
|---|---|---|
| Delad vy; kopiera och flytta mellan panelerna | Dolphin, Midnight Commander, Krusader | F3, F5, F6 |
| Kolumner (Miller) | Finder, Yazi | Ctrl+3 |
| Snabbtitt på bilder, kod, pdf, film och musik | Finder, GNOME Sushi | Mellanslag |
| Karta över vad som tar plats | Filelight, Baobab | Ctrl+4 |
| Byt namn på många filer, med förhandsvisning | Thunar | F2 |
| Ångra och gör om, även efter papperskorgen | Nautilus | Ctrl+Z |
| Gå till mapp, fil eller kommando med några bokstäver | Yazi (zoxide), kodredigerare | Ctrl+K |
| Skriv för att filtrera; sök i undermappar och i innehåll | Dolphin, Nautilus | Ctrl+F |
| Färgade etiketter, som sparas i filen (`user.xdg.tags`) | Finder, Dolphin | högerklick |
| Git: gren och ändrade filer | Dolphin | |
| Egna val i högerklicksmenyn | Thunar, Nemo | |
| Flikar, terminal i mappen, arkiv, usb-minnen och LUKS | de flesta | Ctrl+T, F4, Ctrl+E |

Alla kortkommandon visas med F1.

## Så är den byggd för att inte tappa bort något

- Det som ersätts hamnar i papperskorgen, och ångra lägger tillbaka det.
- En kopia skrivs under ett tillfälligt namn och får sitt riktiga först när den
  är hel. En flytt mellan diskar raderar originalet först därefter.
- På btrfs och xfs kopieras filer med reflink: det går på ett ögonblick och tar
  ingen plats förrän något ändras.
- Bara *Radera för alltid* och *Töm papperskorgen* går inte att ångra. De frågar
  först.

## Bygga

```sh
sudo apt install libxkbcommon-dev libwayland-dev   # eller motsvarande
cargo build --release --locked
install -Dm755 target/release/hylla ~/.local/bin/hylla
```

I LFS-bygget: `lpkg install hylla`.

Den här raden gör Hylla till standardprogram för mappar:

```sh
xdg-mime default se.hylla.Hylla.desktop inode/directory
```

`cargo build --no-default-features` ger en version som ritar med processorn i
stället för grafikkortet.

De här programmen behövs inte, men används när de finns:

| Program | Till |
|---|---|
| `ffmpeg` | miniatyrer av film och omslag på musik |
| `pdftoppm` (poppler) | miniatyrer av pdf-filer |
| `git` | gren och ändrade filer |
| `bsdtar` (libarchive) | arkiv utöver zip och tar, till exempel 7z |
| UDisks2 | usb-minnen, externa och krypterade diskar |

## Egna menyval

*Egna menyval…* i menyn öppnar `~/.config/hylla/actions.toml`:

```toml
[[action]]
name = "Gör om till WebP"
command = "sh -c 'ffmpeg -n -i \"$1\" \"${1%.*}.webp\"' _ %f"
extensions = ["png", "jpg", "jpeg"]
```

`%F` är alla markerade filer och `%f` en i taget.

## Koden

`crates/core` är motorn: listning, filoperationer, ångra, sökning, arkiv,
etiketter, miniatyrer. Den vet inget om fönster och har de flesta testerna.
`src` är fönstret.

```sh
cargo test --workspace --no-default-features
```

Licens: GPL-3.0-or-later.
