# Stowfold

En filhanterare för skrivbordet COSMIC, skriven i Rust med libcosmic. Den
följer skrivbordets färger, hörn och ljusa eller mörka läge, och talar svenska
eller engelska efter systemets språk.

*Stow* är att stuva undan, och *fold* finns i *folder*. Före 0.4.0 hette
programmet Hylla.

![Översikten med landskapet, mapparna och de senaste filerna](docs/oversikt.png)

Mappar och ikoner är ritade för Stowfold och tar sin färg från skrivbordets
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
| Tidigare versioner av en fil eller mapp, med vad som skiljer | Tidsmaskinen i macOS, Windows, Dolphin och Snapper | Ctrl+Shift+H |
| Gå till mapp, fil eller kommando med några bokstäver | Yazi (zoxide), kodredigerare | Ctrl+K |
| Skriv för att filtrera; sök i undermappar och i innehåll | Dolphin, Nautilus | Ctrl+F |
| Fråga AI-agenten om det du ser, och få förslag att godkänna | | Ctrl+J |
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

## Tidigare versioner

![En packlista som den var tidigare idag, med raderna som är borta och de som är nya](docs/tidigare.png)

Högerklicka på en fil eller mapp och välj *Tidigare versioner…*, eller tryck
Ctrl+Shift+H.

- **En fil** visas en gång för varje gång den ändrats. För text syns vad som
  skiljer från idag, och bilder visas då och nu bredvid varandra.
- **En mapp** visas som den var, med det som är borttaget och ändrat överst.
  Gå vidare in i mappar och filer därifrån, även sådana som inte finns längre.
- **Återställ** lägger tillbaka filen. Den som finns idag hamnar i
  papperskorgen, och Ctrl+Z ångrar. *Spara bredvid* rör den inte alls utan
  lägger en kopia intill med datumet i namnet.

Det här behöver ögonblicksbilder av hemmappen och en liten hjälpare som visar
dem. [LFS-bygget](https://github.com/felixarvid2/LFS) har båda. På andra
datorer syns ingenting av det. Hur hjälparen svarar står i
[`crates/core/src/past.rs`](crates/core/src/past.rs).

## Agenten

![Agenten föreslår en ordning i mappen](docs/agenten.png)

På en dator med AI-agenten från [LFS-bygget](https://github.com/felixarvid2/LFS)
öppnar Ctrl+J en panel där du frågar om det du ser: *Föreslå en ordning i
mappen*, *Sammanfatta den här*, *Döp om efter innehållet*, *Hitta filmer större
än 1 GB*. Finns ingen `/etc/ai/agent.toml` syns ingenting av det här.

- **Agenten läser inga filer själv.** Den får det som står under fältet, och
  bara när du frågar: namn, typ, storlek och datum på det som syns, och texten
  i de filer du har markerat (högst 12). Båda går att klicka bort. Vid varje
  fråga står vad som skickades.
- **Överst står vem som svarar:** en tjänst på nätet eller den här datorn. Har
  det ändrats sedan sist skickas ingenting förrän du frågar igen.
- **Det hemliga stannar.** Reglerna i `[privacy]` i `agent.toml` gäller här
  också: lösenord och nycklar byts mot `[REDACTED]`, och det som står i
  `never_read` skickas inte ens med namn.
- **Den ändrar inget.** Ett förslag visas rad för rad, och du väljer vad som
  ska göras. Den kan bara röra filer den har fått se, skriver aldrig över något
  och raderar aldrig: det som slängs hamnar i papperskorgen. Ctrl+Z ångrar hela
  förslaget på en gång.
- Vill agenten använda ett av sina egna verktyg kan du tillåta det en gång.
  *Alltid* finns inte här, eftersom texten i en fil kan försöka lura den.

Sökningen förstår samma ord som agenten använder, och du kan skriva dem själv
i Ctrl+F: `typ:pdf`, `typ:bild,heic`, `efter:2026-06`, `före:2026`,
`större:5MB`, `mindre:1GB`.

## Installera

På Pop!_OS 24.04, Ubuntu 24.04, Debian 13 och nyare: hämta deb-paketet under
[Releases](https://github.com/felixarvid2/Linux-file-manager/releases) och
installera det.

```sh
sudo apt install ./stowfold_*_amd64.deb
```

I LFS-bygget: `sudo lpkg install stowfold`.

## Bygga

```sh
sudo apt install libxkbcommon-dev libwayland-dev   # eller motsvarande
cargo build --release --locked
install -Dm755 target/release/stowfold ~/.local/bin/stowfold
```

`tools/deb.sh` bygger deb-paketet.

En ny release: höj `version` i `Cargo.toml`, lägg till den i metainfo-filen och
skriv vad som är nytt i `data/releases/<version>.md`. Pusha sedan taggen
`v<version>`, eller starta flödet *release* under Actions. Det kör testerna,
bygger deb-paketet, provinstallerar det och publicerar releasen.

Den här raden gör Stowfold till standardprogram för mappar:

```sh
xdg-mime default io.github.felixarvid2.Stowfold.desktop inode/directory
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

*Egna menyval…* i menyn öppnar `~/.config/stowfold/actions.toml`:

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
