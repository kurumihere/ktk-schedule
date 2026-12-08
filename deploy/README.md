# Deploy ktk-schedule

Run these commands from the repository root with Podman and SSH available.

```sh
./deploy.sh build
./deploy.sh test
./deploy.sh prod
```

All three commands build the local `HEAD` in a Debian 13 container. Commit changes locally to include them in the release. A push to GitHub is optional. Use `CONTAINER_ENGINE=docker` to build with Docker.

The `test` and `prod` commands send the result to the corresponding systemd instance over the `vps` SSH alias. Set `DEPLOY_HOST` to use another SSH alias with root access and the same systemd layout. Deploy to `test` before `prod`.

The installer rehearses database migrations on a copy, takes a pre-deploy SQLite backup, and starts the new release. If startup fails, it restores the prior binary and database. Logs are available with `ssh vps journalctl -u ktk-schedule@prod.service -n 50`.
