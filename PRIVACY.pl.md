# Prywatność

[English](PRIVACY.md) | Polski

DBDock nie ma kont, analityki, reklam ani własnego serwera. Autor nie
otrzymuje z aplikacji żadnych danych.

## Co zostaje na Twoim komputerze

DBDock trzyma swoje pliki w folderze danych
([gdzie on jest?](README.pl.md#gdzie-są-moje-pliki)):

- `config.toml` z ustawieniami, w tym z nazwami, portami, użytkownikami
  i **hasłami baz zapisanymi jawnym tekstem**, oraz z informacją, czy
  warunki licencji SQL Server zostały zaakceptowane;
- wygenerowany `docker-compose.yml`, w którym są te same hasła;
- Twoje skrypty, kopie, zrzuty z przenoszenia danych na nową wersję, pliki
  SQLite oraz rozmiar i pozycję okna.

Dane pozostałych baz są w wolumenach Dockera. Kopie, zrzuty i eksportowane
pliki zawierają to, co jest w bazie. Żeby usunąć wszystko, użyj **Usuń** razem
z danymi dla każdej bazy, a potem skasuj folder danych.

## Co łączy się z internetem

**Sprawdzanie aktualizacji.** Przy starcie i raz na dobę, gdy jest otwarty,
DBDock pyta API GitHuba o najnowsze wydanie. Zapytanie zawiera wersję DBDock
(`User-Agent: DBDock/<wersja>`) i, jak każde połączenie, ujawnia GitHubowi
Twój adres IP. Nie zawiera niczego o Tobie ani o Twoich bazach. Wyłączysz je
polem **Sprawdzaj aktualizacje** na dole okna. Obowiązuje
[polityka prywatności GitHuba](https://docs.github.com/en/site-policy/privacy-policies/github-general-privacy-statement).

**Docker.** Żeby uruchomić bazę, DBDock wywołuje `docker compose`, a Docker
pobiera obraz z rejestru: z Docker Hub, z rejestru Microsoftu dla SQL Server
albo z tego, który wpiszesz. Kontener SQLite instaluje też `sqlite` z serwerów
pakietów Alpine Linux. Docker Desktop ma własne ustawienia i własną
[politykę prywatności](https://www.docker.com/legal/docker-privacy-policy/).

**Programy w obrazach.** Tworzą je inni i mogą łączyć się ze swoimi
producentami. Wiadomo, że domyślnie robią to:

- SQL Server Developer, który wysyła do Microsoftu dane o użyciu i dane
  diagnostyczne, czego w tej edycji nie da się wyłączyć
  ([szczegóły](https://learn.microsoft.com/en-us/sql/linux/sql-server-linux-customer-feedback));
- `mongosh`, otwierany przez **Konsolę** dla MongoDB, który wysyła dane
  o użyciu do MongoDB
  ([jak to wyłączyć](https://www.mongodb.com/docs/mongodb-shell/telemetry/));
- TimescaleDB
  ([szczegóły](https://www.tigerdata.com/docs/deploy/self-hosted/configuration/telemetry)) i Percona
  Server
  ([szczegóły](https://docs.percona.com/percona-server/8.4/telemetry.html)),
  które wysyłają dane o użyciu do swoich producentów.

**Linki** otwierają się w przeglądarce dopiero po kliknięciu.
