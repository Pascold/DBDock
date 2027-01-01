# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Changed

- Updated dependencies: serde 1.0.230, thiserror 2.0.24, tray-icon 0.29,
  ureq 3.6.1 and zip 9.10.1.

## [0.4.5] - 2026-12-23

### Added

- Starting a database whose port another program uses asks what to do and
  offers the next free port (**Use 3308 and start**) instead of failing
  with an error from Docker. With several databases, the others start
  right away.
- **Logs** have a text filter and an **Errors only** switch. **Copy** copies
  the lines shown.
- **Licenses** at the bottom of the window shows the licenses of DBDock and of
  the libraries and fonts in it. Every download contains them, and each release
  has them as a file of their own.

### Changed

- SQL Server starts only after you accept Microsoft's license terms, which a
  window links to. DBDock asks once, also if you used SQL Server in DBDock
  before. Until then an exported compose file does not accept them either.
- The setting that lets other computers in the network connect to InterBase
  says that the license of the Developer Edition does not allow it.
- The documentation says what connects to the internet, see
  [PRIVACY.md](https://github.com/Pascold/DBDock/blob/main/PRIVACY.md). It wrongly said that nothing but the update check
  leaves the computer.

### Fixed

- New and duplicated databases skip ports that other programs use, not
  only those of other databases in DBDock.
- **Load file…** and **Apply and move data** of Firebird leave the database
  to its user again. It belonged to SYSDBA afterwards, so the user could not
  create tables. A backup that cannot be read no longer deletes the database.
- Restoring a damaged snapshot no longer deletes the current data first.
- One value out of range in `config.toml` (a port of 70000) no longer drops
  the whole database from the list; only that value goes back to its default.
- A broken `config.toml` no longer replaces an earlier `config.toml.broken`,
  and a file that cannot be read is not overwritten with the defaults.
- **Reset data** of SQLite works when the file was never created, deletes the
  old file when its name changes too, and keeps it if the reset cannot start.
- MongoDB passwords that start with `-` work in the console, scripts and dumps.
- Data folders with `$` or a comma in their path work. With `$`, SQLite files
  went to another folder.
- DBDock no longer waits for good when Docker stops answering, and text that is
  not UTF-8 in the output of a script or dump no longer cuts it off.
- **Console** and the InterBase commands pass every character of a password on,
  such as `%NAME%` on Windows and `#` on Linux and macOS.
- SQLite file names may start with `-`; names Windows reserves (`nul`,
  `con.db`) are rejected.

### Security

- On Linux and macOS only the user can read `config.toml` and
  `docker-compose.yml`, which hold the passwords.
- Updated serde_json (RUSTSEC-2026-0649, RUSTSEC-2026-0650, RUSTSEC-2026-0659).

## [0.4.4] - 2026-12-17

### Added

- When a database's port is taken by another database or program,
  Settings offer **Use 5434** (the next free port) next to the field.

### Changed

- **Export compose…** asks where to save the file (the Downloads folder by
  default) instead of always writing it there.
- Updated dependencies: egui and eframe 0.38, tray-icon 0.28, ureq 3.6,
  auto-launch 0.6.1 and ksni 0.3.9.

## [0.4.3] - 2026-12-05

### Fixed

- Settings no longer offer **Apply and move data** from PostGIS, pgvector
  or TimescaleDB to an image without that extension (PostGIS 17 to the
  official PostgreSQL 18, for example). The dump creates the extension, so
  loading it failed after the old data had been deleted, leaving an empty
  database. Settings now say why, and warn too when only the image changes:
  the database starts, but the extension's functions do not work.
- **Import** of a PostgreSQL dump that creates the PostGIS, pgvector or
  TimescaleDB extension into a database without that image is blocked,
  with a hint to pick the image in Settings first. Loading stopped at
  `CREATE EXTENSION`, and with "empty the database first" the data was
  already gone. Plain `.sql` and custom-format dumps are both checked.
- A failed **Apply and move data** says where the data is instead of only
  the error: if it failed before the dump was written, that the old data
  is still there; otherwise the path of the dump and either the snapshot
  saved before (with how to go back to it) or how to load the dump.

## [0.4.2] - 2026-12-04

### Fixed

- Snapshots remember the image they were saved with. One of PostGIS,
  pgvector or TimescaleDB restored into another image is marked
  "Saved with PostGIS" and the restore asks with a warning: the database
  starts, but the extension's functions do not work without its image.
  Snapshots saved before keep working as they did.
- Picking an image that has no tag of the current PostgreSQL version
  (TimescaleDB with PostgreSQL 19) says so in Settings, with the tag set
  instead, rather than only warning that the version changes.
- The daily check for a new release also runs while DBDock is hidden in
  the tray, not only while its window is open.

## [0.4.1] - 2026-12-03

### Fixed

- Switching PostgreSQL to a variant of the same major version (`17` to
  PostGIS `17-3.7` or pgvector `pg17`) no longer warns that the data may not
  start or offers to move the data: the data fits as it is.
- Snapshots of PostgreSQL fit every tag of the same major version, so a
  snapshot saved with `17` restores into `17-3.7` and back.
- **Import setup** also moves a database off a port another program
  listens on (a PostgreSQL installed on the computer, for example), not only
  off ports of other DBDock databases.

## [0.4.0] - 2026-12-03

### Added

- **Other images** in a database's Settings: PostgreSQL with PostGIS
  (`postgis/postgis`), pgvector (`pgvector/pgvector`) or TimescaleDB
  (`timescale/timescaledb`), Percona Server (`percona/percona-server`)
  instead of MySQL, or any repository typed in (for every engine but SQLite
  and InterBase). Picking one switches to a tag of the same major version;
  the data folder of PostgreSQL follows the version in tags like `pg18`.
  The variant's extension (`postgis`, `vector`, `timescaledb`) is created
  when the data is created.
  The Images window counts these images too.
- **Server settings** in a collapsible section of Settings: time zone
  (PostgreSQL, MySQL, MariaDB, SQL Server, Firebird), collation the data is
  created with (ICU locales such as `pl-PL` for PostgreSQL 15+, MySQL and
  MariaDB collations with their character set, `MSSQL_COLLATION` for SQL
  Server) and server parameters, one `name=value` per line (PostgreSQL,
  MySQL, MariaDB, MongoDB, Redis). A new collation asks for a data reset,
  like new credentials.
- **Snapshot descriptions**: type one before saving ("before migration 42")
  or add it later with **Describe**. It is shown above the time and travels
  with exported snapshots.
- **Export setup / Import setup** in the ⋮ menu: the databases (or the group
  shown) with their settings and scripts in one `.toml` file. Importing
  lists them first and adds the ticked ones as new databases with free ids;
  a port another database uses moves to the next free one, and the window
  shows the port each one gets. Data stays out of the file.
- **Tray icon on Linux** through the StatusNotifierItem D-Bus protocol, with
  no GTK needed (KDE, Xfce, Cinnamon, GNOME with the AppIndicator
  extension). Without a tray host the window closes as before; on Wayland it
  is minimized instead of hidden. Started with the system, DBDock goes to
  the tray once the icon shows.
- **macOS app**: releases have `dbdock-vX.Y.Z-macos-universal.dmg` with a
  universal `DBDock.app` (Apple Silicon and Intel, ad-hoc signed, with its
  icon), next to the two `.tar.gz` files.

### Changed

- PostgreSQL 19 is suggested (also `19-3.7` for PostGIS and `pg19` for
  pgvector).
- Both macOS builds run on one GitHub runner, so a release no longer waits
  for a second macOS machine.
- The settings window scrolls when it is taller than the DBDock window.

### Fixed

- Commands picked in the tray menu (start, stop, start all) while the
  window was hidden ran only once the window was shown again; they now run
  at once.

## [0.3.0] - 2026-11-30

### Added

- **Load a file into a database**: drop it on the window or use **Load
  file** in a card's menu. PostgreSQL reads `.sql` and custom dumps
  (`pg_restore`), MySQL and MariaDB `.sql`, SQL Server `.sql` and `.bak`
  (restored with the files moved and the user mapped again), Firebird `.sql`
  and `.fbk` (`gbak`), SQLite `.sql`, MongoDB `.js` and `mongodump`
  archives; collections of a MongoDB archive land in the card's database
  whatever database they were dumped from. The database can be emptied
  first; a stopped one is started. The window says why InterBase and Redis
  are not offered.
- **Dump to file** in a card's menu: `pg_dump`, `mysqldump` /
  `mariadb-dump`, `BACKUP DATABASE`, `gbak`, `sqlite3 .dump` or `mongodump`
  into a file you pick.
- **Apply and move data** in Settings after a version change: a snapshot of
  the old data (with "Snapshot before reset"), a dump by the old version,
  fresh data for the new one and the dump loaded into it. The dump stays in
  `dumps/<id>` in the data folder (**Open dumps folder** in the card's menu;
  removed with the database when its data is deleted too).
- **Tray icon** on Windows and macOS: closing the window hides DBDock in
  the tray; its menu shows the window, starts or stops each database, all
  of them, or quits. **Start DBDock with the system** in the top bar menu
  starts it hidden in the tray.
- Live **CPU and memory** of running databases on their cards and in the
  list, read with `docker stats` every five seconds.
- **Groups**: a group per database in Settings or when adding it (the group
  shown above the cards is suggested); buttons above the cards show one
  group and start or stop it.

### Changed

- Engine badges are drawn with a gradient in the engine colour, a soft
  shadow and a small database cylinder next to the letters.

## [0.2.0] - 2026-11-30

### Added

- **Several databases per engine.** **Add database** in the top bar creates
  another one of any engine, with a version and a name; it gets a free id
  (`postgres-2`), the next free port and its own container, data volume,
  scripts, init folder and snapshots. The name can be changed in Settings.
  **Remove** on a card takes a database away, keeping its data, scripts and
  snapshots unless "Also delete its data, scripts and snapshots" is ticked.
  Ids of removed databases are never used again, so a new database cannot
  pick up old data. InterBase runs once, as it has one license.
- **MongoDB and Redis.** MongoDB (`mongo:8.0`, also 9.0, 7.0 and 6.0) gets the
  sample data as collections and a view and runs your own `.js` mongosh
  scripts, at creation or with **Run now**. Redis (`redis:8.2`, also 8.4,
  7.4, 7.2 and 6.2) runs with a password and the append-only file, so no
  write is lost on a stop. Both support snapshots. An older configuration
  gets them switched off, so **Start all** does not pull new images.
- Snapshots move between databases of the same engine: archives are named
  after the engine, and **Import** adds a snapshot to the open database.
- **Start with DBDock**, per database in Settings: when DBDock opens and
  Docker runs, the marked databases that are not running yet start. The card
  says "starts with DBDock".
- **Filter and list view.** A field above the databases filters them by
  name, engine, version or port (Esc clears it). **Cards / List** switches
  to a compact list with one row per database: status, start or stop,
  connection, console and the rest in the ⋮ menu. The choice is saved.
- **Console** on every card: opens the database's command-line client
  (psql, mysql, mariadb, sqlcmd, isql, sqlite3, mongosh, redis-cli) inside
  its container in a new terminal, logged in to the database.
- **Duplicate** adds a database with the same settings (its own id and a
  free port) right after the original and copies the data into it through
  a snapshot, which stays in the copy's snapshots.
- Databases can be moved earlier or later (arrows on the card, ⋮ menu);
  the order is saved.
- **Stop databases on exit**, in the ⋮ menu of the top bar: closing DBDock
  stops all its databases.
- **Memory limit** per database in Settings (`mem_limit`), at least 256 MB
  and 2048 MB for SQL Server; empty means no limit.
- Redis loads sample data on a new volume: customers and orders as hashes,
  order lists, a set of cities and a sorted set of order totals. It can be
  switched off in Settings.

### Changed

- **A calmer layout.** A card shows its name, status and three buttons:
  the main action in the engine's colour (Start, Stop, Create file, Set up
  license or Enable), Connection and Console. Everything else (settings,
  restart, logs, copying the connection string, scripts, snapshots,
  duplicate, enabled, order, reset, remove) is in the card's ⋮ menu, with
  arrows next to it to move the card. The top
  bar keeps **Add database**, **Start all enabled** and **Stop all**; the
  data folder, images, export and stopping on exit moved to its ⋮ menu,
  and a sun or moon next to EN / PL switches the theme. A disabled
  database is dimmed and says "off".

- `config.toml` lists databases under `[[databases]]` (schema version 2).
  An older file is migrated on start and copied to `config.toml.v1.bak`
  first. Each engine of 0.1 becomes one database with the engine as its id,
  so its services, volumes (`dbdock_postgres-data`, ...) and folders keep
  their names and the data stays where it is.
- Port conflicts and messages name the database ("Shop"), not the engine.
- **Restore defaults** in Settings keeps the port.

## [0.1.7] - 2026-11-29

See how far the download of a database image is, remove image versions
DBDock no longer uses, and verify where the release files come from.

### Added

- Every release file gets a signed build provenance attestation, so anyone
  can check that it was built from this repository:
  `gh attestation verify <file> --repo Pascold/DBDock`.
- While a database starts for the first time, its card shows the download of
  the image: percent, bytes and a progress bar, then "Unpacking image…".
  DBDock reads the progress with `docker compose --progress json`; the
  output window shows the same steps as readable lines.
- **Images** in the top bar lists the Docker images of the database engines
  with their size and whether DBDock uses them. Unused versions are ticked
  and can be removed after a confirmation; images that are configured or
  used by a container cannot be selected. Alpine is not listed.

## [0.1.6] - 2026-11-28

Export and import snapshots as one file, see the disk space every database
takes, and get a snapshot before every reset.

### Added

- **Export** a snapshot as one `.zip` file and **Import** it again, also on
  another computer; an imported snapshot goes to the database it was saved
  from.
- **Reset data** saves a snapshot first, so a reset can be undone. The
  option is in the reset dialog and on by default; such snapshots are
  marked "Before reset". If the data did not fit the configured version, the
  snapshot is marked "Unknown version" and can be restored with any version.
- Each card shows the disk space of its data and snapshots, read again every
  minute. The snapshots window shows the size of every snapshot and the
  total, warns above 5 GB and offers **Delete old** (keeps the 3 newest).

### Changed

- The Polish interface calls snapshots "kopie" instead of "migawki".
- A snapshot records the version of the existing data (the image of its
  container), not the version currently in the settings.

## [0.1.5] - 2026-11-27

Run your scripts on an existing database, save and restore snapshots of the
data, and optionally open a database to other computers in the network.

### Added

- **Scripts → Run now** runs your scripts on the existing database right
  away, with the client inside the container (`psql`, `mysql`, `mariadb`,
  `isql`, `sqlcmd`, `sqlite3`). The output window shows each script; the
  first error stops the run.
- **Snapshots**: save the data of a database and restore it later. A
  throwaway Alpine container copies the data volume (or the SQLite file)
  into `snapshots/<engine>/<time>` in the data directory; a running
  database is stopped for the copy and started again. A snapshot can only
  be restored with the version it was saved with (any for SQLite), and
  restoring asks first.
- **Network access** in a database's Settings publishes its port on
  `0.0.0.0` so other computers can connect, with a warning; the card shows
  "open to the network". Off by default.

### Changed

- The **Scripts** button is a menu: open the folder or run the scripts now.
- The Windows executable names its company, internal and original file name
  in its properties, next to the product name, description and version.

## [0.1.4] - 2026-11-26

Cards explain why a database does not start, your own SQL scripts run when
a database is created, and the update check repeats once a day.

### Added

- When a database does not start, its card shows why: the output of the
  failing healthcheck (once it has failed for a while or is unhealthy) or
  the error line of the log of a container that stopped with an error. If
  the data belongs to another version (PostgreSQL major, Firebird on-disk
  structure, MySQL or MariaDB downgrade), the card says so and offers
  **Reset data**.
- Your own scripts: every database except InterBase has a **Scripts**
  button that opens its folder (`scripts/<engine>` in the data directory).
  `.sql` files there run in name order, after the sample data, when the
  data is created. SQLite builds the file under a temporary name, so a
  failing script leaves no half-made database behind.

### Changed

- The update check also runs once a day while DBDock stays open, not only
  on start. A failed later check keeps a notice already shown.
- PostgreSQL, MySQL, MariaDB and Firebird mount a generated `init/<engine>`
  folder (sample data and copies of your scripts) at
  `/docker-entrypoint-initdb.d` instead of the single seed file.

## [0.1.3] - 2026-11-26

English sample data, a Firebird alias for the database name, EOL marks for
old versions, and clearer InterBase license handling.

### Added

- Firebird registers the database name as an alias: clients can connect to
  `testdb` (`localhost/3050:testdb`) instead of the full file path
  `/var/lib/firebird/data/testdb.fdb`, which still works.
- Version suggestions that no longer get updates from the vendor are marked
  **EOL** (PostgreSQL 13 and 14, MySQL 8.0, MariaDB 10.6); hovering the mark
  explains what end of life means. They stay available for testing older
  applications.
- FAQ entry for a database that does not start after a version change.

### Changed

- The sample data is in English: tables `customers` and `orders` and the
  view `v_customer_summary` replace `klienci`, `zamowienia` and
  `v_podsumowanie`. Names and cities still contain accented letters (Zoë,
  Zürich, José, Łukasz, Chloé) to catch encoding bugs. Existing databases
  keep their tables; use **Reset data** to get the new ones.
- InterBase without a registered license no longer looks like a running
  server that refuses every connection: the container stops at once and the
  card shows "License required" with **Set up license…** again.
- InterBase has a healthcheck and shows "Healthy" once the server accepts
  connections, instead of "Running".
- The license wizard says to choose [2] Direct register, then [4] Save and
  [5] Quit; without Save the license was silently lost.
- Changing the version in **Settings** warns that existing data may not
  start with another version (always so for another PostgreSQL major or a
  downgrade) and offers **Apply and reset data**.
- InterBase is marked as experimental in the README and the license wizard:
  running it with a license has not been tested yet, and the license has to
  be for InterBase 2020, the only version the Docker image exists for.

## [0.1.2] - 2026-11-26

**Hotfix** for 0.1.1 — please update.

### Fixed

- Links did nothing when clicked: the footer (GitHub, Releases, Report a
  bug, Discussions), the "Outdated" badge, the InterBase Developer Edition
  link and the Docker download links now open in the browser.
- The Copy buttons in the logs and command output windows now copy to the
  clipboard.

## [0.1.1] - 2026-11-26

### Added

- Footer with the version and links to the repository, releases, bug
  reports and discussions.
- Update notice: a red "Outdated" badge links to the newest release when
  one is available. DBDock asks the public GitHub API once on start; the
  check can be turned off in the footer (`check_updates` in `config.toml`).
- The window size and position are remembered between starts
  (`window.ron` in the data folder).

### Changed

- Updated the GitHub Actions used by CI and the release workflow.

## [0.1.0] - 2026-11-26

### Added

- One-click start, stop, restart and reset of test database servers in Docker:
  PostgreSQL, MariaDB, MySQL, MS SQL Server, Firebird, InterBase and SQLite.
- Generated `docker-compose.yml` (project `dbdock`) with healthchecks, named
  volumes and ports published on `127.0.0.1` only; export for use without the
  app.
- Optional sample data (`klienci`, `zamowienia`, `v_podsumowanie`) with Polish
  characters for encoding tests.
- Per-database settings with live validation: port conflicts, ports taken by
  other programs, the SQL Server password policy and malformed values.
- Connection window with ready-to-copy connection strings (URL, JDBC, ADO.NET,
  Firebird, sqlcmd) and a logs window with the last 500 lines.
- InterBase first-run wizard for the free Developer Edition license.
- English and Polish user interface, light and dark theme.
- Clear guidance when Docker or the Compose plugin is missing.
- Release builds for Windows x86_64, Linux x86_64 and macOS (x86_64, aarch64)
  with SHA-256 checksums.

[Unreleased]: https://github.com/Pascold/DBDock/compare/v0.4.5...HEAD
[0.4.5]: https://github.com/Pascold/DBDock/compare/v0.4.4...v0.4.5
[0.4.4]: https://github.com/Pascold/DBDock/compare/v0.4.3...v0.4.4
[0.4.3]: https://github.com/Pascold/DBDock/compare/v0.4.2...v0.4.3
[0.4.2]: https://github.com/Pascold/DBDock/compare/v0.4.1...v0.4.2
[0.4.1]: https://github.com/Pascold/DBDock/compare/v0.4.0...v0.4.1
[0.4.0]: https://github.com/Pascold/DBDock/compare/v0.3.0...v0.4.0
[0.3.0]: https://github.com/Pascold/DBDock/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/Pascold/DBDock/compare/v0.1.7...v0.2.0
[0.1.7]: https://github.com/Pascold/DBDock/compare/v0.1.6...v0.1.7
[0.1.6]: https://github.com/Pascold/DBDock/compare/v0.1.5...v0.1.6
[0.1.5]: https://github.com/Pascold/DBDock/compare/v0.1.4...v0.1.5
[0.1.4]: https://github.com/Pascold/DBDock/compare/v0.1.3...v0.1.4
[0.1.3]: https://github.com/Pascold/DBDock/compare/v0.1.2...v0.1.3
[0.1.2]: https://github.com/Pascold/DBDock/compare/v0.1.1...v0.1.2
[0.1.1]: https://github.com/Pascold/DBDock/compare/v0.1.0...v0.1.1
[0.1.0]: https://github.com/Pascold/DBDock/releases/tag/v0.1.0
