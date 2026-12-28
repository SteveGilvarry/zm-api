# Upgrading an existing ZoneMinder

zm-api needs the database of ZoneMinder 1.39.41 or newer. Until it has one it
answers every API call with 503, says why in the journal, and leaves
ZoneMinder's tables and daemons alone.

## What an older 1.39 does without

zm-api follows ZoneMinder 1.39.63. It works with 1.39.41 and newer, in passive
mode only before 1.39.62, and never adds anything to ZoneMinder's tables. What your version doesn't have
yet reads as ZoneMinder's default, and setting it to anything else is refused
with a 400 that names the version it needs:

| Needs | Setting |
| --- | --- |
| 1.39.42 | Monitor actions that run on a schedule |
| 1.39.43 | Scheduled tasks. `/api/v3/cron-jobs` answers 503 |
| 1.39.45 | `go2rtc_disable_back_channel` on monitors |
| 1.39.54 | `object_coords` on zones |
| 1.39.55 | `auto_tag` and `auto_tag_id` on filters |
| 1.39.57 | `onvif_event_tags` on monitors, `aliases` on AI object classes |
| 1.39.62 | `cpu_affinity` on monitors, and [takeover](../guide/takeover.md) |
| 1.39.63 | A `width` and `height` of 0 on an `Ffmpeg` monitor, which takes the size from the camera |

After you upgrade ZoneMinder, restart zm-api so that it sees the new columns.

## Upgrade ZoneMinder, not just its database

Back up first:

```bash
mysqldump --single-transaction --routines --triggers zm > zm-backup.sql
```

Then upgrade ZoneMinder itself to 1.39.41 or newer, 1.39.63 for everything. That is a development
build for now: Debian and Ubuntu packages are at
[zmrepo](https://zmrepo.zoneminder.com). ZoneMinder upgrades its own database.
Restart zm-api afterwards, and it adopts the database as it is:

```bash
sudo systemctl restart zm-api
```

There is no migration command to run.

## When to use `zm-api-db bridge`

`bridge` upgrades a ZoneMinder database (1.26.0 or later) to the version zm-api
needs without ZoneMinder's help. It is for a database that no older ZoneMinder
uses any more, such as a restored backup that a new ZoneMinder will take over.

> **Don't run it under a ZoneMinder 1.38 or 1.36 you still use.** It removes
> columns those releases read and write, `Monitors.FrameSkip` among them, and
> there is no undo. The way back is your backup.

```bash
sudo systemctl stop zm-api
zm-api-db bridge -u mysql://zmuser:zmpass@localhost/zm
zm-api-db status -u mysql://zmuser:zmpass@localhost/zm   # confirm
sudo systemctl start zm-api
```

It walks the embedded `zm_update` chain, converges triggers, stamps the
baseline migration as already applied, then runs everything after it. The
connection URL can also come from `DATABASE_URL` instead of `-u`.

`zm-api-db up` is for a fresh, empty database. It assumes it is *creating* the
schema, so **never run it on a database that has ZoneMinder tables and hasn't
been bridged or adopted**.

## Checking it worked

```bash
zm-api-db status -u mysql://zmuser:zmpass@localhost/zm
journalctl -u zm-api -n 50 | grep -i migrat
```

`status` lists every migration and whether it has been applied. Nothing should
be pending, except the `zm_1_39_…` updates your ZoneMinder doesn't have yet. Those
are ZoneMinder's to make: don't run `zm-api-db up` for them.

## Other subcommands

The underlying SeaORM CLI also accepts `down`, `fresh`, `refresh`, and `reset`.
Those exist for development and **will drop data**. None is part of a supported
upgrade.

Full details: `man 8 zm-api-db`.
