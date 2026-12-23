<div align="center">

<img src="assets/icon/dbdock-512.png" alt="Logo DBDock" width="128">

# DBDock

**Testowe serwery baz danych w Dockerze, uruchamiane jednym kliknięciem.**

[English](README.md) | Polski

[![CI](https://github.com/Pascold/DBDock/actions/workflows/ci.yml/badge.svg)](https://github.com/Pascold/DBDock/actions/workflows/ci.yml)
[![Najnowsze wydanie](https://img.shields.io/github/v/release/Pascold/DBDock?sort=semver)](https://github.com/Pascold/DBDock/releases/latest)
[![Pobrania](https://img.shields.io/github/downloads/Pascold/DBDock/total)](https://github.com/Pascold/DBDock/releases)
[![Licencja: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue)](#licencja)
[![Rust 1.95+](https://img.shields.io/badge/rust-1.95%2B-orange?logo=rust)](https://www.rust-lang.org)
[![Platformy](https://img.shields.io/badge/platform-Windows%20%7C%20macOS%20%7C%20Linux-lightgrey)](#instalacja)
[![PR mile widziane](https://img.shields.io/badge/PRs-welcome-brightgreen)](CONTRIBUTING.md)

<img src="docs/screenshot.png" alt="Główne okno DBDock" width="820">

</div>

DBDock to mała, jednoplikowa aplikacja desktopowa dla programistów, którzy
testują swoje programy — klienty SQL, ORM-y, migracje, sterowniki — na wielu
silnikach baz danych. Generuje plik `docker-compose.yml` i steruje
`docker compose` za Ciebie, więc nie musisz znać Dockera. Wystarczy, że
masz go zainstalowanego.

## Funkcje

- **Dziewięć silników**: PostgreSQL, MariaDB, MySQL, MS SQL Server, Firebird,
  InterBase, SQLite, MongoDB i Redis, każdy w osobnym kontenerze.
- **Kilka baz jednego silnika**: **Dodaj bazę** tworzy kolejną, na przykład
  PostgreSQL 13 obok PostgreSQL 17 albo osobny MySQL dla każdego projektu,
  każda z własną nazwą, portem, danymi, skryptami i kopiami. **Usuń**
  zabiera bazę, z danymi albo bez. (InterBase działa raz: ma jedną licencję.)
- **Jedno kliknięcie**, żeby uruchomić, zatrzymać, zrestartować albo
  zresetować bazę, lub uruchomić od razu wszystkie włączone. Status na żywo
  (Gotowa, Uruchamianie, Zatrzymana, ...) z healthchecków kontenerów.
- **Uruchamianie z DBDock**: zaznacz je w **Ustawieniach** bazy, a ta baza
  wystartuje przy każdym otwarciu DBDock. **Zatrzymuj bazy przy zamykaniu**
  w menu ⋮ na górnym pasku zatrzymuje je, gdy zamykasz DBDock.
- **Konsola**: otwiera w terminalu klienta danej bazy (psql, mysql, mariadb,
  sqlcmd, isql, sqlite3, mongosh, redis-cli), od razu zalogowanego. Nie
  trzeba niczego instalować na komputerze.
- **Duplikuj**: nowa baza z tymi samymi ustawieniami i kopią danych, na
  przykład żeby mieć „przed migracją” obok „po migracji”.
- **Zrzuty**: przeciągnij na okno plik `.sql`, `.dump`, `.bak`, `.fbk` albo
  plik MongoDB, żeby wczytać go do bazy, albo zapisz zrzut bazy do pliku
  (`pg_dump`, `mysqldump`, `BACKUP DATABASE`, `gbak`, `sqlite3 .dump`,
  `mongodump`) przez **Zrzut do pliku**. W przeciwieństwie do kopii zrzuty
  działają między wersjami i da się je komuś wysłać.
- **Przeniesienie danych na nową wersję**: po zmianie wersji
  w **Ustawieniach** przycisk **Zastosuj i przenieś dane** robi zrzut starą
  wersją i wczytuje go do nowej, na przykład PostgreSQL 13 → 17.
- **Ikona w zasobniku** (Windows, macOS i Linux): zamknięcie okna chowa
  DBDock do zasobnika, a z menu ikony uruchomisz i zatrzymasz bazy. DBDock
  może też startować razem z systemem. Na Linuksie ikona wymaga pulpitu,
  który pokazuje ikony w zasobniku (KDE, Xfce, Cinnamon, GNOME z
  rozszerzeniem AppIndicator); gdzie indziej okno zamyka się jak dotąd. (Na
  macOS i Linuksie nie było to jeszcze sprawdzone na prawdziwym pulpicie;
  daj znać, jak działa.)
- **Zużycie CPU i pamięci** każdej działającej bazy na jej karcie.
- **Grupy**: przypisz bazy do grup, np. „Sklep” albo „Klient X” (także od
  razu przy dodawaniu), pokaż jedną grupę i uruchom albo zatrzymaj ją naraz.
- **Limit pamięci** dla każdej bazy w jej **Ustawieniach** (SQL Server
  potrzebuje co najmniej 2048 MB).
- **Filtr i widok listy**: przy wielu bazach filtruj je po nazwie, silniku,
  wersji albo porcie, przełącz karty na kompaktową listę i ustaw bazy
  w wybranej kolejności.
- **Dane połączenia gotowe do skopiowania**: host, port, użytkownik, hasło
  i connection stringi (URL, JDBC, ADO.NET, Firebird, sqlcmd, MongoDB URI,
  StackExchange.Redis).
- **Dane testowe** ze znakami diakrytycznymi (ü, é, ł, ß, €…), które
  wyłapują błędy kodowania: tabele `customers` i `orders` oraz widok
  `v_customer_summary` (kolekcje i widok w MongoDB; hashe, listy, zbiór
  i zbiór sortowany w Redisie).
- **Własne skrypty**: wrzuć pliki `.sql` (skrypty mongosh `.js` dla MongoDB)
  do folderu **Skrypty** danej bazy, a
  wykonają się w kolejności nazw, po danych testowych, przy tworzeniu jej
  danych albo na istniejącej bazie przez **Skrypty → Uruchom teraz**
  (wszystkie bazy oprócz InterBase i Redis).
- **Kopie**: zapisz dane bazy i przywróć je później, na przykład przed
  każdym testem, z opisem w rodzaju „przed migracją 42”. Kopia pasuje do
  wersji, z którą ją zapisano. Kopię można
  wyeksportować jako jeden plik `.zip` i zaimportować na innym komputerze.
  **Resetuj dane** najpierw zapisuje kopię (można to wyłączyć), a każda
  karta pokazuje, ile miejsca zajmują dane i ich kopie.
- **Ustawienia każdej bazy**: wersja obrazu, port, nazwa bazy, użytkownik
  i hasła, z walidacją na żywo (konflikty portów, zajęte porty, polityka
  haseł SQL Server).
- **Inne obrazy**: PostgreSQL z PostGIS, pgvector albo TimescaleDB, Percona
  Server zamiast MySQL albo dowolny własny obraz, który przyjmuje te same
  ustawienia co oficjalny.
- **Ustawienia serwera**: strefa czasowa, collation (locale ICU w
  PostgreSQL, np. `pl-PL`, collation MySQL, MariaDB i SQL Server) i parametry
  serwera, np. `max_connections=200`, po jednym w linii.
- **Udostępnianie zestawu**: **Eksportuj zestaw** w menu ⋮ zapisuje bazy
  (albo pokazaną grupę) z ustawieniami i skryptami do jednego pliku
  `.toml`; **Importuj zestaw** dodaje je na innym komputerze jako nowe bazy,
  przesuwając zajęte porty.
- **Logi** każdej bazy (z filtrem tekstu i widokiem samych błędów), pełne wyjście każdego polecenia Dockera i czytelne
  komunikaty błędów. Gdy baza nie startuje, karta pokazuje dlaczego
  (nieudany healthcheck albo błąd z logu) i proponuje reset, gdy dane
  pochodzą z innej wersji.
- **Bezpieczne ustawienia domyślne**: porty są wystawiane tylko na
  `127.0.0.1`, a wszystko działa w osobnym projekcie compose `dbdock`.
- **Eksport** wygenerowanego `docker-compose.yml`, żeby używać go bez DBDock.
- **Postęp pobierania obrazu**: pierwsze uruchomienie bazy pokazuje, ile
  obrazu już pobrano, zamiast długiego „Uruchamianie…”.
- **Obrazy**: zobacz obrazy Dockera baz razem z rozmiarem i usuń wersje,
  których DBDock już nie używa.
- **Informacja o aktualizacji**: czerwony znacznik „Nieaktualna wersja” na
  dolnym pasku prowadzi do najnowszego wydania. DBDock pyta w tym celu
  publiczne API GitHuba przy starcie i raz na dobę, gdy jest otwarty (można to
  wyłączyć polem „Sprawdzaj aktualizacje” na dolnym pasku). Sam DBDock nie
  wysyła nic więcej; Docker i bazy mają własne połączenia, zobacz
  [PRIVACY.pl.md](PRIVACY.pl.md).
- Interfejs po polsku i angielsku, jasny i ciemny motyw, bez instalatora.

## Obsługiwane bazy

| Silnik | Domyślny obraz | Port hosta → kontenera | Baza | Użytkownik / hasło | Administrator |
|---|---|---|---|---|---|
| PostgreSQL | `postgres:17` | 5432 → 5432 | `testdb` | `tester` / `tester123` | — (użytkownik jest superuserem) |
| MariaDB | `mariadb:11.4` | 3306 → 3306 | `testdb` | `tester` / `tester123` | `root` / `root123` |
| MySQL | `mysql:8.4` | 3307 → 3306 | `testdb` | `tester` / `tester123` | `root` / `root123` |
| MS SQL Server | `mcr.microsoft.com/mssql/server:2022-latest` | 1433 → 1433 | `testdb` | `tester` / `tester123` | `sa` / `Test_Passw0rd!` |
| Firebird | `firebirdsql/firebird:5` | 3050 → 3050 | `testdb` (alias pliku `/var/lib/firebird/data/testdb.fdb`) | `tester` / `tester123` | `SYSDBA` / `masterkey` |
| InterBase (eksperymentalnie) | `radstudio/interbase:2020.4` | 3051 → 3050 | tworzysz sam (patrz niżej) | — | `SYSDBA` / `masterkey` |
| SQLite | `alpine:3` + `sqlite` | — | `test.db` w folderze danych | — | — |
| MongoDB | `mongo:8.0` | 27017 → 27017 | `testdb` | `tester` / `tester123` (tworzony w `admin`) | — (użytkownik jest rootem) |
| Redis | `redis:8.2` | 6379 → 6379 | `0` | hasło `tester123` (użytkownik `default`) | — |

Każdą wartość można zmienić w **Ustawieniach** bazy. PostgreSQL 18 i nowsze
trzymają dane w innym katalogu; DBDock dobiera ścieżkę wolumenu do wersji
automatycznie.

## Wymagania

- [Docker Desktop](https://www.docker.com/products/docker-desktop/) na
  Windows i macOS albo [Docker Engine](https://docs.docker.com/engine/install/)
  z wtyczką Compose (`docker compose`) na Linuksie. Docker Desktop ma własną
  [licencję](https://docs.docker.com/subscription-billing/desktop-license/): jest
  darmowy do użytku osobistego, edukacji, niekomercyjnych projektów open source
  i dla firm, które mają mniej niż 250 pracowników i mniej niż 10 mln USD
  rocznych przychodów; pozostali potrzebują płatnej subskrypcji.
- Miejsce na dysku na obrazy (sam SQL Server to około 1,5 GB).

DBDock sprawdza Dockera przy starcie i wyjaśnia, czego brakuje.

## Instalacja

Pobierz plik dla swojego systemu z
[najnowszego wydania](https://github.com/Pascold/DBDock/releases/latest):

| System | Plik |
|---|---|
| Windows x86_64 | `dbdock-vX.Y.Z-windows-x86_64.exe` |
| Linux x86_64 | `dbdock-vX.Y.Z-linux-x86_64.tar.gz` |
| macOS, Apple Silicon i Intel (eksperymentalnie) | `dbdock-vX.Y.Z-macos-universal.dmg` |
| macOS, sam plik wykonywalny | `dbdock-vX.Y.Z-macos-aarch64.tar.gz`, `dbdock-vX.Y.Z-macos-x86_64.tar.gz` |

Nie ma instalatora: umieść plik wykonywalny w dowolnym miejscu i uruchom go.
Sumy kontrolne są w `SHA256SUMS.txt`. Każdy plik wydania ma też podpisane
poświadczenie pochodzenia (build provenance attestation), które dowodzi, że
zbudował go workflow wydań tego repozytorium. Pobrany plik sprawdzisz za
pomocą [GitHub CLI](https://cli.github.com/):

```sh
gh attestation verify dbdock-vX.Y.Z-windows-x86_64.exe --repo Pascold/DBDock
```

- **Windows**: plik nie jest jeszcze podpisany, więc SmartScreen może
  ostrzec przy pierwszym uruchomieniu (*Więcej informacji → Uruchom mimo to*).
- **macOS**: otwórz plik `.dmg` i przeciągnij DBDock do Programów. Aplikacja
  nie jest jeszcze notaryzowana, więc jednorazowo usuń flagę kwarantanny:
  `xattr -dr com.apple.quarantine /Applications/DBDock.app` (albo zezwól na
  nią w Ustawieniach systemowych → Prywatność i ochrona po pierwszej
  próbie). Dla pliku z `.tar.gz`: `xattr -d com.apple.quarantine ./dbdock`.
- **Linux**: `tar xzf dbdock-*.tar.gz && ./dbdock-*/dbdock`.

> **Obsługa macOS jest eksperymentalna.** Wersje na macOS kompilują się i
> przechodzą wszystkie testy automatyczne na maszynach macOS w GitHub Actions,
> ale nie były jeszcze uruchamiane na prawdziwym Macu. Jeśli masz Maca,
> wypróbuj DBDock i daj znać, jak poszło, w
> [Dyskusjach](https://github.com/Pascold/DBDock/discussions) albo w
> [zgłoszeniu](https://github.com/Pascold/DBDock/issues/new/choose) — każda
> informacja zwrotna jest mile widziana.

## Użycie

1. Uruchom Dockera, potem DBDock. Zielona kontrolka **Docker** oznacza
   gotowość.
2. Kliknij **Uruchom** na karcie (albo **Uruchom włączone**). Pierwszy start
   pobiera obraz; kliknij spinner, żeby zobaczyć postęp.
3. Gdy karta pokazuje **Gotowa**, otwórz **Połączenie** albo wybierz
   **Kopiuj connection string** w menu ⋮ karty.
4. **Zatrzymaj** zachowuje dane, **Resetuj dane** je usuwa (po
   potwierdzeniu), **Logi** pokazują wyjście bazy.
5. **Włączona** w menu ⋮ karty włącza lub wyłącza bazę dla **Uruchom
   włączone** i dla eksportowanego pliku compose.

Zmiana ustawień istniejącej bazy: **Zastosuj i zrestartuj** tworzy kontener
od nowa. Nazwa bazy, użytkownik i hasła są używane tylko przy tworzeniu
danych, więc po ich zmianie wybierz **Zastosuj i zresetuj dane**.

### Gdzie są moje pliki?

| System | Folder danych |
|---|---|
| Windows | `%APPDATA%\DBDock\config` |
| macOS | `~/Library/Application Support/DBDock` |
| Linux | `~/.config/dbdock` |

Zawiera `config.toml`, `window.ron` (rozmiar i pozycja okna), wygenerowany
`docker-compose.yml` i foldery: `seed` (dane testowe), `init` (to, co wykonuje
się przy tworzeniu danych), `scripts`, `snapshots` (kopie), `dumps` (z
przenoszenia danych na nową wersję) i `sqlite`. Otwiera go **Otwórz folder danych** w menu ⋮ na górnym pasku.
Zmienna środowiskowa `DBDOCK_HOME` pozwala użyć innego folderu. Kontenery
i wolumeny z danymi są te same: każdy folder używa projektu Dockera `dbdock`.

> **Hasła są zapisywane jawnym tekstem** w `config.toml` i
> `docker-compose.yml`. DBDock służy do lokalnych baz testowych; nigdy nie
> używaj w nim danych logowania z produkcji.

### Plik compose bez DBDock

**Eksportuj compose** zapisuje `dbdock-docker-compose.yml` tam, gdzie wskażesz
(domyślnie w folderze Pobrane). Plik odwołuje się do skryptów seed
w folderze danych, więc zostaw folder danych DBDock na miejscu i uruchom:

```sh
docker compose -f dbdock-docker-compose.yml up -d
```

InterBase jest w osobnym profilu i startuje tylko z `--profile interbase`.

Jeśli w pliku jest SQL Server, `ACCEPT_EULA` mówi, czy
[warunki licencji Microsoftu](https://aka.ms/useterms) zostały zaakceptowane
w DBDock. Gdy nie ma tam wartości, SQL Server wystartuje tylko ze zmienną
środowiskową `ACCEPT_EULA` równą `Y`. Każdy, komu dasz ten plik, musi sam
zaakceptować warunki.

## Połączenie z aplikacji

Dla ustawień domyślnych:

| Silnik | Connection string |
|---|---|
| PostgreSQL | `postgres://tester:tester123@localhost:5432/testdb` |
| PostgreSQL (JDBC) | `jdbc:postgresql://localhost:5432/testdb` |
| MariaDB | `mariadb://tester:tester123@localhost:3306/testdb` |
| MySQL | `mysql://tester:tester123@localhost:3307/testdb` |
| MySQL (ADO.NET) | `Server=localhost;Port=3307;Database=testdb;Uid=tester;Pwd=tester123` |
| MS SQL Server (ADO.NET) | `Server=localhost,1433;Database=testdb;User Id=tester;Password=tester123;TrustServerCertificate=True` |
| MS SQL Server (JDBC) | `jdbc:sqlserver://localhost:1433;databaseName=testdb;encrypt=true;trustServerCertificate=true` |
| Firebird | `localhost/3050:/var/lib/firebird/data/testdb.fdb` |
| Firebird (alias) | `localhost/3050:testdb` |
| Firebird (JDBC) | `jdbc:firebird://localhost:3050//var/lib/firebird/data/testdb.fdb` |
| InterBase | `localhost/3051:/opt/interbase/testdb.ib` |
| SQLite | plik `sqlite/test.db` w folderze danych |
| MongoDB | `mongodb://tester:tester123@localhost:27017/testdb?authSource=admin` |
| Redis | `redis://:tester123@localhost:6379/0` |

Okno **Połączenie** pokazuje te wartości dla bieżących ustawień, a znaki
specjalne w hasłach są tam, gdzie trzeba, zakodowane w URL.

## Warunki licencji SQL Server

SQL Server należy do Microsoftu i jest pobierany z jego rejestru na warunkach
licencji Microsoftu. Przed pierwszym startem DBDock pokazuje okno z linkami do
nich i żaden SQL Server nie wystartuje, dopóki ich nie zaakceptujesz. DBDock
uruchamia **edycję Developer**: jest darmowa, ale tylko do programowania
i testów, a nie do użytku produkcyjnego, i wysyła do Microsoftu dane o użyciu
i dane diagnostyczne.

## Licencja InterBase

> **Obsługa InterBase jest eksperymentalna.** Bez licencji DBDock działa tak,
> jak opisano niżej, ale uruchomienie serwera z zarejestrowaną licencją nie
> było jeszcze testowane. Obraz Dockera istnieje tylko dla **InterBase 2020**,
> więc numer seryjny musi być na InterBase 2020; licencja na nowszą wersję
> (np. InterBase 15 Trial) z nim nie zadziała. Jeśli masz licencję i
> spróbujesz, daj znać w
> [Discussions](https://github.com/Pascold/DBDock/discussions) albo otwórz
> [zgłoszenie](https://github.com/Pascold/DBDock/issues/new/choose).

InterBase to komercyjne oprogramowanie firmy Embarcadero. Oficjalny obraz
`radstudio/interbase` wymaga licencji; do testów wystarczy darmowa
**Developer Edition**. Pozwala ona na programy klienckie tylko na tym samym
komputerze co serwer, więc nie włączaj dla InterBase **Dostępu z sieci**.
InterBase jest domyślnie wyłączony, a jego
karta oferuje **Skonfiguruj licencję…** — krótki kreator, który:

1. prowadzi do [rejestracji Developer Edition](https://www.embarcadero.com/products/interbase/start-for-free)
   (numer seryjny przychodzi e-mailem);
2. pokazuje polecenie uruchamiające interaktywnie menedżer licencji (skopiuj
   je albo pozwól DBDock otworzyć terminal). Wybierz **[2] Direct register**,
   potem **[4] Save** i **[5] Quit**: bez Save nic się nie zapisze. Licencja
   trafia do wolumenu `dbdock_interbase-license` i przetrwa **Resetuj dane**;
3. uruchamia InterBase normalnie po potwierdzeniu rejestracji;
4. pokazuje, jak utworzyć bazę w `isql`, np.
   `CREATE DATABASE '/opt/interbase/testdb.ib';`.

Jeśli InterBase wystartuje bez zarejestrowanej licencji, kontener od razu się
zatrzyma, a karta pokaże **Brak licencji** i znów przycisk
**Skonfiguruj licencję…**. Gdy serwer przyjmuje połączenia, karta pokazuje
**Gotowa**.

Obraz istnieje tylko dla x86-64.

## FAQ / Rozwiązywanie problemów

**„Inny program nasłuchuje na tym porcie”** — port zajmuje coś innego
(często lokalnie zainstalowana baza). Zatrzymaj to albo pozwól DBDock przejść na
najbliższy wolny port: proponuje go przy starcie bazy i w **Ustawieniach**.
Pokazywane connection stringi zmienią się same.

**SQL Server na Apple Silicon (ARM)** — Microsoft publikuje tylko obrazy
x86-64. DBDock uruchamia je z `platform: linux/amd64`; włącz w ustawieniach
Docker Desktop *Use Rosetta for x86_64/amd64 emulation*. Start jest
wolniejszy, a niektóre wersje SQL Server mogą w ogóle nie działać w
emulacji. To samo dotyczy InterBase.

**„The certificate chain was issued by an authority that is not trusted”**
— SQL Server używa certyfikatu z podpisem własnym. Dodaj
`TrustServerCertificate=True` (ADO.NET), `trustServerCertificate=true`
(JDBC) albo `-C` (sqlcmd).

**SQL Server wisi na „Uruchamianie”** — serwer wymaga silnego hasła SA
(8+ znaków, trzy z kategorii: wielkie litery, małe litery, cyfry, symbole);
DBDock to sprawdza, ale zajrzyj do **Logów**, jeśli edytowałeś plik compose
ręcznie. Pierwszy start może potrwać minutę.

**Zmieniłem hasło, a działa stare** — oficjalne obrazy tworzą użytkowników
tylko wtedy, gdy wolumen z danymi jest pusty. Użyj **Zastosuj i zresetuj
dane** (albo **Resetuj dane**), żeby zacząć od zera.

**Baza nie startuje po zmianie wersji** — wolumen nadal ma pliki poprzedniej
wersji, a nowy serwer ich nie przyjmuje: `database files are incompatible with
server` (PostgreSQL), błąd o `pg_ctlcluster` i danych w `/var/lib/postgresql`
(PostgreSQL 18) albo `unsupported on-disk structure` (Firebird). PostgreSQL
nigdy nie otworzy danych z innej wersji głównej, a żadna baza nie obsługuje
powrotu do starszej wersji. Użyj **Zastosuj i zresetuj dane** w
**Ustawieniach** albo **Resetuj dane** na karcie.

**Jak zresetować bazę?** — **Resetuj dane** na karcie usuwa kontener i jego
wolumen; następny start inicjalizuje bazę od nowa razem z danymi testowymi.
Dla SQLite usuwany jest plik.

**Docker nie jest wykrywany** — upewnij się, że Docker Desktop działa (na
Linuksie usługa `docker`, a Twój użytkownik jest w grupie `docker`), i kliknij
**Sprawdź ponownie**. Na macOS DBDock szuka też w `/usr/local/bin`,
`/opt/homebrew/bin` i `~/.docker/bin`.

**Czy inne komputery mogą się połączyć?** — Domyślnie nie: porty są przypięte
do `127.0.0.1`. Włącz **Dostęp z sieci** w **Ustawieniach** bazy, żeby wystawić
jej port na wszystkich interfejsach; wtedy każdy w Twojej sieci, kto zna
użytkownika i hasło, może się połączyć, więc używaj tego tylko w zaufanej
sieci. Łącz się przez adres IP tego komputera zamiast `localhost`.

## Budowanie ze źródeł

```sh
git clone https://github.com/Pascold/DBDock.git
cd DBDock
cargo build --release
```

Plik wynikowy to `target/release/dbdock` (`dbdock.exe` na Windows). Na
Linuksie najpierw zainstaluj `libxcb-render0-dev libxcb-shape0-dev
libxcb-xfixes0-dev libxkbcommon-dev`. Wymagany jest Rust 1.95 lub nowszy.

Testy: `cargo test`; z dostępnym Dockerem także `cargo test -- --ignored`,
który sprawdza wygenerowane pliki przez `docker compose config`.

## Plany

- Kolejne silniki: Oracle Database Free, IBM Db2, ClickHouse.
- Podpisane i notaryzowane wydania.

Pomysły i pull requesty są mile widziane.

## Współtworzenie

Zobacz [CONTRIBUTING.md](CONTRIBUTING.md) i
[Kodeks postępowania](CODE_OF_CONDUCT.md). Problemy bezpieczeństwa:
[SECURITY.md](SECURITY.md).

## Licencja

Do wyboru jedna z licencji:

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- licencja MIT ([LICENSE-MIT](LICENSE-MIT))

Program zawiera też biblioteki i czcionki na ich własnych licencjach, zobacz
[THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt) albo **Licencje** na dole
okna.

Bazy danych nie są częścią DBDock. Docker pobiera ich obrazy od wydawców,
a każda ma własną licencję. SQL Server Developer i InterBase Developer Edition
są darmowe wyłącznie do programowania i testów.

## Znaki towarowe

DBDock jest niezależnym projektem. Nie jest powiązany z firmą Docker, Inc. ani
z producentami baz danych, nie jest też przez nich wspierany ani sponsorowany.
Ich nazwy mówią tylko o tym, z czym DBDock współpracuje. Docker i logo Docker
są znakami towarowymi lub zastrzeżonymi znakami towarowymi Docker, Inc.
w Stanach Zjednoczonych i/lub innych krajach. Redis jest zastrzeżonym znakiem
towarowym Redis Ltd. Wszelkie prawa do niego należą do Redis Ltd. Pozostałe
znaki towarowe należą do ich właścicieli.
