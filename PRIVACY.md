# Privacy

English | [Polski](PRIVACY.pl.md)

DBDock has no accounts, no analytics, no ads and no server of its own. Its
author receives no data from the app.

## What stays on your computer

DBDock keeps its files in the data folder
([where is it?](README.md#where-are-my-files)):

- `config.toml` with your settings, including the names, ports, users and
  **passwords of the databases in plain text**, and whether you accepted the
  license terms of SQL Server;
- the generated `docker-compose.yml`, which has the same passwords;
- your scripts, snapshots, dumps made while moving to a new version, SQLite
  files, and the size and position of the window.

The data of the other databases is in Docker volumes. Snapshots, dumps and
exported files contain whatever you put into the database. To remove
everything, use **Remove** with the data for each database, then delete the
data folder.

## What connects to the internet

**The update check.** On start and once a day while it stays open, DBDock asks
the GitHub API for the newest release. The request contains the version of
DBDock (`User-Agent: DBDock/<version>`) and, like every connection, shows
GitHub your IP address. It contains nothing about you or your databases. Turn
it off with **Check for updates** at the bottom of the window. GitHub's
[privacy statement](https://docs.github.com/en/site-policy/privacy-policies/github-general-privacy-statement)
applies.

**Docker.** To start a database, DBDock runs `docker compose`, and Docker
downloads the image from its registry: Docker Hub, Microsoft's registry for SQL
Server, or the one you typed in. The SQLite container also installs `sqlite`
from the Alpine Linux package servers. Docker Desktop has settings and a
[privacy policy](https://www.docker.com/legal/docker-privacy-policy/) of its
own.

**The programs in the images.** They are made by others and may connect to
their makers. Known to do so by default:

- SQL Server Developer sends usage and diagnostic data to Microsoft, and this
  cannot be turned off in this edition
  ([details](https://learn.microsoft.com/en-us/sql/linux/sql-server-linux-customer-feedback));
- `mongosh`, which **Console** opens for MongoDB, sends usage data to MongoDB
  ([how to turn it off](https://www.mongodb.com/docs/mongodb-shell/telemetry/));
- TimescaleDB
  ([details](https://www.tigerdata.com/docs/deploy/self-hosted/configuration/telemetry)) and Percona
  Server
  ([details](https://docs.percona.com/percona-server/8.4/telemetry.html)) send
  usage data to their makers.

**Links** open in your browser only when you click them.
