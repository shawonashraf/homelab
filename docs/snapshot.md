# Volume snapshots

`homelab-snapshot` is a host-side command-line tool that backs up and restores the
Docker volumes which hold the homelab's container data. With no volume arguments it
covers the four pinned volumes from `compose.yaml`: `homelab-pgdata` (the LiteLLM
database), `homelab-caddy-data`, `homelab-hermes-data`, and `homelab-honcho-pgdata`
(the Honcho memory database).
The host bind mounts under `./data/` are ordinary files
on disk, so this tool does not cover them; back those up with your usual file-level
tooling if you want them included.

The tool lives in `services/snapshot` and has no dependencies beyond the Rust
standard library. It shells out to `docker`, so Docker must be running and the user
must be able to reach the daemon.

## Building the CLI

Build the release binary with:

```sh
cargo build --release -p homelab-snapshot
```

The binary is then at `target/release/homelab-snapshot`.

## Taking snapshots

Point the tool at a folder it may write to, and it archives each volume into a
timestamped parent folder `homelab_bk_<YYYYMMDD-HHMMSS>/`, compresses that
folder into a single bundle `homelab_bk_<YYYYMMDD-HHMMSS>.tar.gz`, and removes
the uncompressed folder:

```sh
homelab-snapshot snapshot --dest /path/to/backup-folder
```

Inside `homelab_bk_<YYYYMMDD-HHMMSS>.tar.gz` (timestamps in UTC), each volume
is stored as `homelab_bk_<YYYYMMDD-HHMMSS>/<volume>-<YYYYMMDD-HHMMSS>.tar.gz`.
The destination folder can also come from the `SNAPSHOT_DIR` environment
variable, and the tool creates the folder if it does not exist. To snapshot
only some volumes, name them after the subcommand:

```sh
homelab-snapshot snapshot --dest /path/to/backup-folder homelab-pgdata homelab-hermes-data
```

Snapshots are taken live. If a container is using a volume while it is being
snapshotted, the tool prints a warning and continues, which means an archive taken
while postgres is mid-write may not restore cleanly. If you need a guaranteed
consistent backup, stop the services first, take the snapshot, and start them again:

```sh
docker compose stop postgres litellm hermes
homelab-snapshot snapshot --dest /path/to/backup-folder
docker compose up -d
```

## Restoring from a snapshot

Restoring replaces the entire contents of a volume with the contents of an
archive. You can pass either a bundled snapshot (`homelab_bk_<timestamp>.tar.gz`,
from which the matching volume archive is extracted automatically) or an
individual volume archive (`<volume>-<timestamp>.tar.gz`):

```sh
homelab-snapshot restore --dest /path/to/backup-folder homelab_bk_20261207-101347.tar.gz homelab-pgdata
```

The archive may be given as a full path, a path relative to the current directory,
or just its filename inside the destination folder. The tool empties the volume
first (keeping `lost+found`, which Docker creates) so files deleted since the
snapshot do not linger, and it asks for confirmation before overwriting anything
unless you pass `--yes`. File ownership is preserved because tar stores numeric
user and group IDs, so the postgres volume keeps the ownership its entrypoint
expects. After a restore, restart the services that use the volume so they pick the
data back up:

```sh
docker compose up -d
```

Stop the relevant services before restoring over a volume they are actively using;
the tool warns when it detects running containers but does not stop them for you.

## Restoring on a fresh machine

The same two commands work on a new machine. Install the stack first with
`install.sh` so the pinned volumes exist, stop the services, restore the archives,
and start the stack again. Remember that `LITELLM_SALT_KEY` in `.env` must match
the value that was in place when the `homelab-pgdata` snapshot was taken,
otherwise LiteLLM cannot decrypt the credentials stored in the restored database.