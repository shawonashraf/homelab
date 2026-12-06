# Upgrading from morgoth

morgoth was this project's former name. On a machine that runs it:

```sh
# 1. stop the old stack, then copy its LiteLLM database into the new pinned volume name
cd ~/Projects/morgoth && docker compose down
docker volume create homelab-pgdata
docker run --rm -v morgoth_pgdata:/from -v homelab-pgdata:/to alpine cp -a /from/. /to/

# 2. free port 9119: hermes used to be a host-started gateway; it is now a compose
#    container publishing 127.0.0.1:9119. Stop whatever served that port before
#    installing (`ss -ltnp | grep 9119` finds it) and disable its autostart.

# 3. rename the checkout (the admin unit's paths assume it)
systemctl --user disable --now morgoth-admin.service
mv ~/Projects/morgoth ~/Projects/homelab

# 4. install here
cd ~/Projects/homelab
#    .env keeps every secret; additionally:
#      - rename STRATA_SERVER_MORGOTH_KEY → STRATA_API_KEY
#      - add HERMES_DASHBOARD_BASIC_AUTH_USERNAME and _PASSWORD (required;
#        install.sh refuses missing values, the dashboard refuses to start without them)
#      - optionally LLM_MODEL_NAME and EXA_API_KEY
./install.sh
./install-strata.sh    # only if you used the strata control page; replaces morgoth-admin.service
```

The session cookie was renamed (`morgoth_session` → `homelab_session`), so every browser signs
in once. Keep `morgoth_pgdata` until the new stack is verified; volumes are pinned by explicit
name now, so future renames cannot orphan them.
