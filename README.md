<div align="center">

<img src="assets/icon/dbdock-512.png" alt="DBDock logo" width="128">

# DBDock

**One click to start and stop test database servers in Docker.**

English | [Polski](README.pl.md)

[![CI](https://github.com/Pascold/DBDock/actions/workflows/ci.yml/badge.svg)](https://github.com/Pascold/DBDock/actions/workflows/ci.yml)
[![Latest release](https://img.shields.io/github/v/release/Pascold/DBDock?sort=semver)](https://github.com/Pascold/DBDock/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/Pascold/DBDock/total)](https://github.com/Pascold/DBDock/releases)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue)](#license)
[![Rust 1.95+](https://img.shields.io/badge/rust-1.95%2B-orange?logo=rust)](https://www.rust-lang.org)
[![Platforms](https://img.shields.io/badge/platform-Windows%20%7C%20macOS%20%7C%20Linux-lightgrey)](#installation)
[![PRs welcome](https://img.shields.io/badge/PRs-welcome-brightgreen)](CONTRIBUTING.md)

<img src="docs/screenshot.png" alt="DBDock main window" width="820">

</div>

DBDock is a small, single-file desktop app for developers who test their
software — SQL clients, ORMs, migrations, drivers — against many database
engines. It generates a `docker-compose.yml` and drives `docker compose` for
you, so you don't need to know Docker. You only need to have it installed.

## Features

- **Nine engines**: PostgreSQL, MariaDB, MySQL, MS SQL Server, Firebird,
  InterBase, SQLite, MongoDB and Redis, each in its own container.
- **Several databases per engine**: **Add database** creates another one,
  for example PostgreSQL 13 next to PostgreSQL 17 or one MySQL per project,
  each with its own name, port, data, scripts and snapshots. **Remove**
  takes one away, with or without its data. (InterBase runs once: it has one
  license.)
- **One click** to start, stop, restart or reset a database, or to start all
  enabled ones at once. Live status (Healthy, Starting, Stopped, ...) from
  the containers' healthchecks.
- **Start with DBDock**: tick it in a database's **Settings** and that
  database starts whenever DBDock opens. **Stop databases on exit** in the
  ⋮ menu of the top bar stops them again when DBDock closes.
- **Console**: opens the database's own client (psql, mysql, mariadb,
  sqlcmd, isql, sqlite3, mongosh, redis-cli) in a terminal, already logged
  in. Nothing to install on your computer.
- **Duplicate**: a new database with the same settings and a copy of the
  data, for example to keep "before the migration" next to "after".
- **Dumps**: drop a `.sql`, `.dump`, `.bak`, `.fbk` or MongoDB file on the
  window to load it into a database, or write a dump of a database to a file
  (`pg_dump`, `mysqldump`, `BACKUP DATABASE`, `gbak`, `sqlite3 .dump`,
  `mongodump`) with **Dump to file**. Unlike snapshots, dumps work across
  versions and can be sent to someone else.
- **Move data to a new version**: after changing the version in
  **Settings**, **Apply and move data** dumps the data with the old version
  and loads it into the new one, for example PostgreSQL 13 to 17.
- **Tray icon** (Windows, macOS and Linux): closing the window hides DBDock
  in the tray, whose menu starts and stops databases. DBDock can also start
  with the system. On Linux the icon needs a desktop that shows tray icons
  (KDE, Xfce, Cinnamon, GNOME with the AppIndicator extension); elsewhere the
  window closes as before. (On macOS and Linux this has not been tried on a
  real desktop yet; please report what you see.)
- **Live CPU and memory** of each running database on its card.
- **Groups**: put databases into groups such as "Shop" or "Client X" (also
  right when adding them), show one group and start or stop it at once.
- **Memory limit** per database in its **Settings** (SQL Server needs at
  least 2048 MB).
- **Filter and list view**: with many databases, filter them by name,
  engine, version or port, switch the cards to a compact list and move
  them into the order you like.
- **Ready-to-copy connection details**: host, port, user, password and
  connection strings (URL, JDBC, ADO.NET, Firebird, sqlcmd, MongoDB URI,
  StackExchange.Redis).
- **Sample data** with accented letters (ü, é, ł, ß, €…) to catch encoding
  bugs: tables `customers` and `orders` and the view `v_customer_summary`
  (collections and a view in MongoDB; hashes, lists, a set and a sorted set
  in Redis).
- **Your own scripts**: put `.sql` files (`.js` mongosh scripts for MongoDB)
  in a database's **Scripts** folder and
  they run in name order, after the sample data, when its data is created,
  or on the existing database with **Scripts → Run now** (all databases
  except InterBase and Redis).
- **Snapshots**: save the data of a database and restore it later, for
  example before every test run, with a description such as "before
  migration 42". A snapshot fits the version it was saved with. Export a snapshot as one `.zip` file and import it on another
  computer. **Reset data** saves a snapshot first (can be switched off), and
  each card shows the disk space of the data and its snapshots.
- **Settings per database**: image version, port, database name, user and
  passwords, with live validation (port conflicts, busy ports, SQL Server
  password policy).
- **Other images**: PostgreSQL with PostGIS, pgvector or TimescaleDB,
  Percona Server instead of MySQL, or any image of your own that takes the
  same settings as the official one.
- **Server settings**: time zone, collation (PostgreSQL ICU locales such as
  `pl-PL`, MySQL and MariaDB collations, SQL Server collations) and server
  parameters such as `max_connections=200`, one per line.
- **Share a setup**: **Export setup** in the ⋮ menu saves the databases (or
  the group shown) with their settings and scripts into one `.toml` file;
  **Import setup** adds them on another computer as new databases, moving
  ports that are taken.
- **Logs** of each database (with a text filter and an errors-only view), the full output of every Docker command and
  clear error messages. When a database does not start, its card shows why
  (the failing check or the error from its log) and offers a reset when the
  data belongs to another version.
- **Safe defaults**: ports are published on `127.0.0.1` only and everything
  runs in a separate compose project called `dbdock`.
- **Export** the generated `docker-compose.yml` to use it without DBDock.
- **Image download progress**: the first start of a database shows how much
  of its image is downloaded, instead of a long "Starting…".
- **Images**: see the Docker images of the databases with their size and
  remove the versions DBDock no longer uses.
- **Update notice**: a red "Outdated" badge in the status bar links to the
  newest release. DBDock asks the public GitHub
  API on start and once a day while it stays open (switch it off with
  "Check for updates" in the status bar). DBDock itself sends nothing else;
  Docker and the databases have connections of their own, see
  [PRIVACY.md](PRIVACY.md).
- English and Polish UI, light and dark theme, no installer.

## Supported databases

| Engine | Default image | Host port → container | Database | User / password | Admin |
|---|---|---|---|---|---|
| PostgreSQL | `postgres:17` | 5432 → 5432 | `testdb` | `tester` / `tester123` | — (the user is a superuser) |
| MariaDB | `mariadb:11.4` | 3306 → 3306 | `testdb` | `tester` / `tester123` | `root` / `root123` |
| MySQL | `mysql:8.4` | 3307 → 3306 | `testdb` | `tester` / `tester123` | `root` / `root123` |
| MS SQL Server | `mcr.microsoft.com/mssql/server:2022-latest` | 1433 → 1433 | `testdb` | `tester` / `tester123` | `sa` / `Test_Passw0rd!` |
| Firebird | `firebirdsql/firebird:5` | 3050 → 3050 | `testdb` (alias of `/var/lib/firebird/data/testdb.fdb`) | `tester` / `tester123` | `SYSDBA` / `masterkey` |
| InterBase (experimental) | `radstudio/interbase:2020.4` | 3051 → 3050 | created by you (see below) | — | `SYSDBA` / `masterkey` |
| SQLite | `alpine:3` + `sqlite` | — | `test.db` in the data folder | — | — |
| MongoDB | `mongo:8.0` | 27017 → 27017 | `testdb` | `tester` / `tester123` (created in `admin`) | — (the user is root) |
| Redis | `redis:8.2` | 6379 → 6379 | `0` | password `tester123` (user `default`) | — |

Every value can be changed in the database's **Settings**. PostgreSQL 18 and
newer store their data in a different folder; DBDock picks the right volume
path from the version automatically.

## Requirements

- [Docker Desktop](https://www.docker.com/products/docker-desktop/) on Windows
  and macOS, or [Docker Engine](https://docs.docker.com/engine/install/) with
  the Compose plugin (`docker compose`) on Linux. Docker Desktop has its own
  [license](https://docs.docker.com/subscription-billing/desktop-license/): it is
  free for personal use, education, non-commercial open source and companies
  with fewer than 250 employees and less than $10 million in annual revenue;
  others need a paid subscription.
- Disk space for the images (SQL Server alone is about 1.5 GB).

DBDock checks for Docker on start and explains what is missing.

## Installation

Download the file for your system from the
[latest release](https://github.com/Pascold/DBDock/releases/latest):

| System | File |
|---|---|
| Windows x86_64 | `dbdock-vX.Y.Z-windows-x86_64.exe` |
| Linux x86_64 | `dbdock-vX.Y.Z-linux-x86_64.tar.gz` |
| macOS, Apple Silicon and Intel (experimental) | `dbdock-vX.Y.Z-macos-universal.dmg` |
| macOS, binary only | `dbdock-vX.Y.Z-macos-aarch64.tar.gz`, `dbdock-vX.Y.Z-macos-x86_64.tar.gz` |

There is no installer: put the executable anywhere and run it. Checksums are
in `SHA256SUMS.txt`. Every release file also has a signed build provenance
attestation, which proves it was built by this repository's release workflow.
To check a download with the [GitHub CLI](https://cli.github.com/):

```sh
gh attestation verify dbdock-vX.Y.Z-windows-x86_64.exe --repo Pascold/DBDock
```

- **Windows**: the binary is not code-signed yet, so SmartScreen may warn on
  the first start (*More info → Run anyway*).
- **macOS**: open the `.dmg` and drag DBDock into Applications. The app is
  not notarized yet, so remove the quarantine flag once:
  `xattr -dr com.apple.quarantine /Applications/DBDock.app` (or allow it in
  System Settings → Privacy & Security after the first try). For the
  binary from a `.tar.gz`: `xattr -d com.apple.quarantine ./dbdock`.
- **Linux**: `tar xzf dbdock-*.tar.gz && ./dbdock-*/dbdock`.

> **macOS support is experimental.** The macOS builds compile and pass all
> automated tests on GitHub's macOS runners, but have not been tried on a real
> Mac yet. If you use a Mac, please give DBDock a try and tell us how it went in
> [Discussions](https://github.com/Pascold/DBDock/discussions) or open an
> [issue](https://github.com/Pascold/DBDock/issues/new/choose) — feedback is
> very welcome.

## Usage

1. Start Docker, then DBDock. The green **Docker** light shows it is ready.
2. Click **Start** on a card (or **Start all enabled**). The first start
   downloads the image; click the spinner to watch the progress.
3. When the card says **Healthy**, open **Connection**, or pick **Copy the
   connection string** in the card's ⋮ menu.
4. **Stop** keeps the data, **Reset data** deletes it (after a confirmation),
   **Logs** shows the database output.
5. **Enabled** in a card's ⋮ menu includes or leaves out a database for
   **Start all enabled** and for the exported compose file.

Changing settings of an existing database: **Apply and restart** recreates
the container. Database name, user and passwords are used only when the data
is created, so after changing them choose **Apply and reset data**.

### Where are my files?

| System | Data folder |
|---|---|
| Windows | `%APPDATA%\DBDock\config` |
| macOS | `~/Library/Application Support/DBDock` |
| Linux | `~/.config/dbdock` |

It contains `config.toml`, `window.ron` (window size and position), the
generated `docker-compose.yml` and these folders: `seed` (sample data), `init`
(what runs when data is created), `scripts`, `snapshots`, `dumps` (from moving
data to a new version) and `sqlite`. **Open data folder** in the ⋮ menu of the top bar opens it.
Set the environment variable `DBDOCK_HOME` to use another folder. The
containers and data volumes stay the same: every folder uses the Docker
project `dbdock`.

> **Passwords are stored in plain text** in `config.toml` and
> `docker-compose.yml`. DBDock is meant for local test databases; never use
> production credentials.

### Using the compose file without DBDock

**Export compose** saves `dbdock-docker-compose.yml` where you choose (the
Downloads folder by default). It refers to the seed scripts in the data
folder, so keep DBDock's data folder in place, then run:

```sh
docker compose -f dbdock-docker-compose.yml up -d
```

InterBase is in a separate profile and only starts with
`--profile interbase`.

If the file has SQL Server, `ACCEPT_EULA` in it says whether you accepted
[Microsoft's license terms](https://aka.ms/useterms) in DBDock. Without a value
there, SQL Server starts only when the environment variable `ACCEPT_EULA` is
`Y`. Anyone you give the file to has to accept the terms themselves.

## Connecting from your app

With the default settings:

| Engine | Connection string |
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
| SQLite | the file `sqlite/test.db` in the data folder |
| MongoDB | `mongodb://tester:tester123@localhost:27017/testdb?authSource=admin` |
| Redis | `redis://:tester123@localhost:6379/0` |

The **Connection** window shows these strings for your current settings,
with special characters in passwords already URL-encoded where needed.

## SQL Server license terms

SQL Server belongs to Microsoft and comes from Microsoft's registry under
Microsoft's license terms. Before the first start DBDock shows a window with
links to them, and no SQL Server starts until you accept. DBDock runs the
**Developer edition**, which is free but only for development and testing, not
for production, and which sends usage and diagnostic data to Microsoft.

## InterBase licensing

> **InterBase support is experimental.** Without a license DBDock behaves as
> described below, but running the server with a registered license has not
> been tested yet. The Docker image exists only for **InterBase 2020**, so the
> serial number has to be for InterBase 2020; a license for a newer InterBase
> (for example an InterBase 15 trial) does not work with it. If you have a
> license and try it, please tell us how it went in
> [Discussions](https://github.com/Pascold/DBDock/discussions) or open an
> [issue](https://github.com/Pascold/DBDock/issues/new/choose).

InterBase is commercial software from Embarcadero. The official image
`radstudio/interbase` requires a license; the free **Developer Edition** is
enough for testing. It allows client programs only on the same computer as the
server, so leave **Network access** of InterBase off. InterBase is therefore disabled by default, and its card
offers **Set up license…**, a short wizard that:

1. links to the [Developer Edition registration](https://www.embarcadero.com/products/interbase/start-for-free)
   (the serial number arrives by e-mail);
2. shows the command that runs the license manager interactively (copy it, or
   let DBDock open a terminal with it). Choose **[2] Direct register**, then
   **[4] Save** and **[5] Quit**: without Save nothing is stored. The license
   is stored in the volume `dbdock_interbase-license` and survives
   **Reset data**;
3. starts InterBase normally once you confirm the registration;
4. shows how to create a database with `isql`, for example
   `CREATE DATABASE '/opt/interbase/testdb.ib';`.

If InterBase starts without a registered license, the container stops at once
and the card shows **License required** with **Set up license…** again. Once
the server accepts connections the card shows **Healthy**.

The image exists for x86-64 only.

## FAQ / Troubleshooting

**"Another program listens on this port"** — something else (often a locally
installed database) uses the port. Stop it, or let DBDock switch to the next
free port: it offers one when you start the database and in **Settings**.
The connection strings it shows follow automatically.

**SQL Server on Apple Silicon (ARM)** — Microsoft publishes x86-64 images
only. DBDock runs them with `platform: linux/amd64`; enable *Use Rosetta for
x86_64/amd64 emulation* in Docker Desktop's settings. Starts are slower, and
some SQL Server versions may not run under emulation at all. The same applies
to InterBase.

**"The certificate chain was issued by an authority that is not trusted"**
— SQL Server uses a self-signed certificate. Add
`TrustServerCertificate=True` (ADO.NET), `trustServerCertificate=true`
(JDBC) or `-C` (sqlcmd).

**SQL Server stays in "Starting"** — the server needs a strong SA password
(8+ characters, three of: upper case, lower case, digits, symbols); DBDock
validates it, but check **Logs** if you edited the compose file by hand. The
first start can take a minute.

**I changed the password but the old one still works** — the official images
create users only when the data volume is empty. Use **Apply and reset data**
(or **Reset data**) to start from scratch.

**The database does not start after changing the version** — the data volume
still holds files of the previous version, and the new server refuses them:
`database files are incompatible with server` (PostgreSQL), an error about
`pg_ctlcluster` and data in `/var/lib/postgresql` (PostgreSQL 18), or
`unsupported on-disk structure` (Firebird). PostgreSQL never opens data of
another major version, and no database supports going back to an older one.
Use **Apply and reset data** in **Settings**, or **Reset data** on the card.

**How do I reset a database?** — **Reset data** on its card removes the
container and its volume; the next start initialises it again, including the
sample data. For SQLite the file is deleted.

**Docker is not detected** — make sure Docker Desktop is running (or the
`docker` service on Linux, and your user is in the `docker` group), then
click **Check again**. On macOS, DBDock also looks in `/usr/local/bin`,
`/opt/homebrew/bin` and `~/.docker/bin`.

**Can other computers connect?** — Not by default: ports are bound to
`127.0.0.1`. Turn on **Network access** in a database's **Settings** to publish
its port on all interfaces; then anyone in your network who knows the user and
password can connect, so use it only in a trusted network. Connect with this
computer's IP address instead of `localhost`.

## Building from source

```sh
git clone https://github.com/Pascold/DBDock.git
cd DBDock
cargo build --release
```

The binary is `target/release/dbdock` (`dbdock.exe` on Windows). On Linux,
install `libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev
libxkbcommon-dev` first. Rust 1.95 or newer is required.

Tests: `cargo test`; with Docker available also `cargo test -- --ignored`,
which validates generated files with `docker compose config`.

## Roadmap

- More engines: Oracle Database Free, IBM Db2, ClickHouse.
- Signed and notarized releases.

Ideas and pull requests are welcome.

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md) and the
[Code of Conduct](CODE_OF_CONDUCT.md). Security issues: [SECURITY.md](SECURITY.md).

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT license ([LICENSE-MIT](LICENSE-MIT))

at your option.

The programs also contain libraries and fonts under licenses of their own, see
[THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt) or **Licenses** at the bottom
of the window.

The databases are not part of DBDock. Docker downloads their images from their
publishers, and each has its own license. SQL Server Developer and InterBase
Developer Edition are free for development and testing only.

## Trademarks

DBDock is an independent project. It is not affiliated with, endorsed by or
sponsored by Docker, Inc. or the makers of the databases. Their names are used
only to say what DBDock works with. Docker and the Docker logo are trademarks
or registered trademarks of Docker, Inc. in the United States and/or other
countries. Redis is a registered trademark of Redis Ltd. Any rights therein are
reserved to Redis Ltd. All other trademarks belong to their owners.
