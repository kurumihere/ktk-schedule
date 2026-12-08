# Deploy ktk-schedule

Run these commands from the local repository root.

```sh
./deploy.sh build
./deploy.sh test
./deploy.sh prod
```

All three commands send the local `HEAD` to the `server` SSH alias and build it there as `kurumi` with Docker and a Debian 13 build image. Set `BUILD_HOST` to use another SSH build host with Docker access. Commit changes locally to include them in the release. A push to GitHub is optional.

The `test` and `prod` commands stream the release from the builder into the corresponding systemd instance over the `vps` SSH alias. Both SSH connections use the credentials on the machine that runs the deploy command. Set `DEPLOY_HOST` to use another SSH alias with root access and the same systemd layout. Deploy to `test` before `prod`.

The installer rehearses database migrations on a copy, takes a pre-deploy SQLite backup, and starts the new release. If startup fails, it restores the prior binary and database. Logs are available with `ssh vps journalctl -u ktk-schedule@prod.service -n 50`.
